//! Servicios de D-Bus. Un hilo los atiende a todos, con el único ejecutor asíncrono del proceso.
//!
//! Cada servicio lee su estado, lo cuenta si cambió y espera el próximo aviso: en reposo no hay
//! nada que hacer. Si no está, o se va, se cuenta que no hay nada y se espera a que aparezca.

pub mod battery;
pub mod bluetooth;
pub mod brightness;
pub mod dbusmenu;
pub mod network;
pub mod notify;
pub mod power;
pub mod tray;

#[cfg(test)]
mod tests;

use std::{collections::HashMap, num::NonZeroUsize, thread, time::Duration};

use futures_util::StreamExt;
use smithay_client_toolkit::reexports::calloop::channel;
use tracing::{error, warn};
use zbus::{
    Connection, DynamicType, MatchRule, MessageStream, OwnedVariant, Variant, message::Type,
    wire::DynamicDeserialize,
};
use zruntime::{
    SharedRuntime,
    mpmc::{self, Receiver},
};

/// Lo que se le pide a un servicio.
#[derive(Debug)]
pub enum Request {
    Power(power::Power),
    Tray(tray::Request),
    Notify(notify::Request),
    Network(network::Request),
    Bluetooth(bluetooth::Request),
    Brightness(brightness::Request),
}

/// Lo que cambió.
#[derive(Debug)]
pub enum Update {
    Power(Vec<power::Power>),
    Tray(Vec<tray::Item>),
    /// Menú de un ícono, por su clave. Vacío si no tiene.
    TrayMenu(String, Vec<dbusmenu::Entry>),
    Notify(notify::Event),
    Network(Option<network::Network>),
    /// No se pudo conectar a una red.
    NetworkFailed(network::Failure),
    Bluetooth(Option<bluetooth::Bluetooth>),
    Battery(Option<battery::Battery>),
    /// De 0 a 100.
    Brightness(Option<u8>),
}

/// Hacia el hilo que dibuja.
pub type Updates = channel::Sender<Update>;
/// Propiedades de un objeto.
pub type Properties = HashMap<String, OwnedVariant>;

pub struct Bus(mpmc::Sender<Request>);

impl Bus {
    pub fn ask(&self, request: Request) {
        if self.0.try_send(request).is_err() {
            error!("el hilo de D-Bus terminó");
        }
    }
}

pub fn start(updates: Updates) -> Bus {
    let (sender, receiver) = mpmc::unbounded();
    thread::spawn(move || zbus::block_on(serve(receiver, updates)));
    Bus(sender)
}

/// Reparte los pedidos entre los servicios que arrancaron.
async fn serve(requests: Receiver<Request>, updates: Updates) {
    let system = Connection::system()
        .await
        .inspect_err(
            |error| warn!(%error, "sin red, batería, Bluetooth ni energía: falta el bus del sistema"),
        )
        .ok();
    let session = Connection::session()
        .await
        .inspect_err(|error| warn!(%error, "sin íconos de sistema ni notificaciones: falta el bus de sesión"))
        .ok();
    let (tray, tray_requests) = mpmc::unbounded();
    let (notify, notify_requests) = mpmc::unbounded();
    let (backlight, backlight_requests) = mpmc::unbounded();
    if let Some(session) = &session {
        zruntime::spawn(tray::run(session.clone(), tray_requests, updates.clone())).detach();
        zruntime::spawn(notify::run(session.clone(), notify_requests, updates.clone())).detach();
    }
    if let Some(system) = &system {
        zruntime::spawn(network::run(system.clone(), updates.clone())).detach();
        zruntime::spawn(bluetooth::run(system.clone(), updates.clone())).detach();
        zruntime::spawn(battery::run(system.clone(), updates.clone())).detach();
        zruntime::spawn(brightness::run(
            system.clone(),
            backlight_requests,
            updates.clone(),
        ))
        .detach();
        let (system, updates) = (system.clone(), updates.clone());
        zruntime::spawn(async move {
            let available = power::available(&system).await;
            let _ = updates.send(Update::Power(available));
        })
        .detach();
    }
    while let Ok(request) = requests.recv().await {
        // Un servicio que no arrancó no recibe nada: no hay a quién avisarle.
        match (request, &system) {
            (Request::Tray(request), _) => drop(tray.try_send(request)),
            (Request::Notify(request), _) => drop(notify.try_send(request)),
            (Request::Brightness(request), _) => drop(backlight.try_send(request)),
            // Estos pueden tardar, por ejemplo mientras se escribe una contraseña.
            (Request::Power(power), Some(system)) => {
                let system = system.clone();
                zruntime::spawn(async move { power::run(&system, power).await }).detach();
            }
            (Request::Network(request), Some(system)) => {
                zruntime::spawn(network::act(system.clone(), request, updates.clone())).detach();
            }
            (Request::Bluetooth(request), Some(system)) => {
                zruntime::spawn(bluetooth::act(system.clone(), request)).detach();
            }
            (_, None) => {}
        }
    }
}

/// Espera sin gastar CPU.
async fn sleep(time: Duration) {
    match SharedRuntime::current() {
        Ok(runtime) => runtime.sleep(time).await,
        Err(error) => warn!(%error, "no se pudo esperar"),
    }
}

/// Aviso de que algo cambió. Muchos seguidos cuentan como uno.
#[derive(Clone)]
struct Changes {
    sender: mpmc::Sender<()>,
    receiver: Receiver<()>,
}

impl Changes {
    fn new() -> Self {
        let (sender, receiver) = mpmc::bounded(NonZeroUsize::MIN);
        Self { sender, receiver }
    }

    fn notice(&self) {
        // Si está lleno, ya había uno sin atender.
        let _ = self.sender.try_send(());
    }

    /// Avisa con cada señal que cumple `rule`, hasta que se suelta la tarea.
    async fn watch(
        &self,
        connection: &Connection,
        rule: MatchRule<'static>,
    ) -> zbus::Result<zruntime::Task<(), zruntime::Shared>> {
        let mut stream = MessageStream::for_match_rule(rule, connection, None).await?;
        let changes = self.clone();
        Ok(zruntime::spawn(async move {
            while stream.next().await.is_some() {
                changes.notice();
            }
        }))
    }

    /// Avisa también cuando el servicio `name` aparece o se va.
    async fn watch_owner(
        &self,
        connection: &Connection,
        name: &str,
    ) -> zbus::Result<zruntime::Task<(), zruntime::Shared>> {
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")
            .interface("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .add_arg(name.to_owned())
            .build()?;
        self.watch(connection, rule).await
    }

    /// Espera un aviso, y a que pasen los que vienen juntos. Falso si no puede haber más.
    async fn wait(&self) -> bool {
        const QUIET: Duration = Duration::from_millis(80);
        if self.receiver.recv().await.is_err() {
            return false;
        }
        sleep(QUIET).await;
        let _ = self.receiver.try_recv();
        true
    }
}

/// Señales de todo lo que publica `service` bajo `path`.
fn signals(service: &'static str, path: &'static str) -> zbus::Result<MatchRule<'static>> {
    MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(service)
        .path_namespace(path)
        .build()
}

/// Cuenta lo que da `read` cada vez que `service` avisa algo, si es distinto de lo anterior.
async fn follow<T, F>(
    connection: Connection,
    service: &'static str,
    path: &'static str,
    updates: Updates,
    read: impl Fn(Connection) -> F,
    update: fn(Option<T>) -> Update,
) where
    T: PartialEq + Clone,
    F: Future<Output = zbus::Result<Option<T>>>,
{
    let changes = Changes::new();
    let watching = async {
        let signals = changes.watch(&connection, signals(service, path)?).await?;
        zbus::Result::Ok((signals, changes.watch_owner(&connection, service).await?))
    };
    let _watching = match watching.await {
        Ok(tasks) => tasks,
        Err(error) => return warn!(%error, service, "no se va a mostrar su estado"),
    };
    let mut last = None;
    loop {
        // Falla si el servicio no está.
        let state = read(connection.clone()).await.unwrap_or_default();
        if state != last {
            if updates.send(update(state.clone())).is_err() {
                return;
            }
            last = state;
        }
        if !changes.wait().await {
            return;
        }
    }
}

/// Llama a un método y lee su respuesta.
async fn call<R>(
    connection: &Connection,
    (service, path, interface): (&str, &str, &str),
    method: &str,
    body: &(impl serde::Serialize + DynamicType),
) -> zbus::Result<R>
where
    R: for<'d> DynamicDeserialize<'d>,
{
    let reply = connection
        .call_method(Some(service), path, Some(interface), method, body)
        .await?;
    reply.body().deserialize()
}

async fn properties(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<Properties> {
    let place = (service, path, "org.freedesktop.DBus.Properties");
    call(connection, place, "GetAll", &(interface,)).await
}

async fn set_property(
    connection: &Connection,
    (service, path, interface): (&str, &str, &str),
    name: &str,
    value: Variant<'_>,
) -> zbus::Result<()> {
    let place = (service, path, "org.freedesktop.DBus.Properties");
    call(connection, place, "Set", &(interface, name, value)).await
}

/// Todos los objetos de un servicio: ruta, interfaz y propiedades.
type Objects = HashMap<String, HashMap<String, Properties>>;

async fn objects(connection: &Connection, service: &str, path: &str) -> zbus::Result<Objects> {
    let place = (service, path, "org.freedesktop.DBus.ObjectManager");
    let found: zbus::fdo::ManagedObjects = call(connection, place, "GetManagedObjects", &()).await?;
    let named = |interfaces: HashMap<zbus::names::OwnedInterfaceName, Properties>| {
        interfaces
            .into_iter()
            .map(|(name, values)| (name.to_string(), values))
            .collect()
    };
    Ok(found
        .into_iter()
        .map(|(path, interfaces)| (path.to_string(), named(interfaces)))
        .collect())
}

/// Lee una propiedad si está y es del tipo esperado.
trait Read {
    fn text(&self, name: &str) -> Option<String>;
    fn number(&self, name: &str) -> Option<i64>;
    fn float(&self, name: &str) -> Option<f64>;
    fn flag(&self, name: &str) -> bool;
}

impl Read for Properties {
    fn text(&self, name: &str) -> Option<String> {
        self.get(name).and_then(|value| text(value))
    }

    fn number(&self, name: &str) -> Option<i64> {
        number(self.get(name)?)
    }

    fn float(&self, name: &str) -> Option<f64> {
        match unwrap(self.get(name)?) {
            Variant::F64(value) => Some(*value),
            _ => None,
        }
    }

    fn flag(&self, name: &str) -> bool {
        self.get(name).is_some_and(|value| flag(value))
    }
}

/// Algunos programas mandan una variante dentro de otra.
fn unwrap<'v, 'a>(mut value: &'v Variant<'a>) -> &'v Variant<'a> {
    while let Variant::Variant(inner) = value {
        value = inner;
    }
    value
}

/// Cadena o ruta.
fn text(value: &Variant) -> Option<String> {
    match unwrap(value) {
        Variant::Str(text) => Some(text.as_str().to_owned()),
        Variant::ObjectPath(path) => Some(path.as_str().to_owned()),
        _ => None,
    }
}

fn number(value: &Variant) -> Option<i64> {
    match unwrap(value) {
        Variant::U8(value) => Some((*value).into()),
        Variant::I16(value) => Some((*value).into()),
        Variant::U16(value) => Some((*value).into()),
        Variant::I32(value) => Some((*value).into()),
        Variant::U32(value) => Some((*value).into()),
        Variant::I64(value) => Some(*value),
        Variant::U64(value) => i64::try_from(*value).ok(),
        _ => None,
    }
}

fn flag(value: &Variant) -> bool {
    matches!(unwrap(value), Variant::Bool(true))
}

/// Contenido de un arreglo.
fn list<'v, 'a>(value: &'v Variant<'a>) -> &'v [Variant<'a>] {
    match unwrap(value) {
        Variant::Array(array) => array.inner(),
        _ => &[],
    }
}

/// Campos de una estructura.
fn fields<'v, 'a>(value: &'v Variant<'a>) -> &'v [Variant<'a>] {
    match unwrap(value) {
        Variant::Structure(structure) => structure.fields(),
        _ => &[],
    }
}

/// Bytes de un arreglo, hasta `most`.
fn bytes(value: &Variant, most: usize) -> Option<Vec<u8>> {
    let items = list(value);
    if items.is_empty() || items.len() > most {
        return None;
    }
    let byte = |item: &Variant| match item {
        Variant::U8(byte) => Some(*byte),
        _ => None,
    };
    items.iter().map(byte).collect()
}

/// Corta un texto que llega de otro programa.
fn short(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}
