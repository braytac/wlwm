//! Servicios del sistema que usan la barra y el panel de control. No dibuja ni depende de Wayland.
//!
//! El sonido va por el protocolo de PulseAudio y lo demás por D-Bus.

pub mod account;
pub mod audio;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
pub mod clock;
pub mod network;
pub mod power;

use std::{collections::HashMap, num::NonZeroUsize, time::Duration};

use futures_util::StreamExt;
use tracing::warn;
use zbus::{
    Connection, DynamicType, MatchRule, MessageStream, OwnedVariant, Variant, message::Type,
    wire::DynamicDeserialize,
};
use zruntime::{
    SharedRuntime,
    mpmc::{self, Receiver},
};

/// Propiedades de un objeto.
pub type Properties = HashMap<String, OwnedVariant>;

/// Espera sin gastar CPU.
pub async fn sleep(time: Duration) {
    match SharedRuntime::current() {
        Ok(runtime) => runtime.sleep(time).await,
        Err(error) => warn!(%error, "no se pudo esperar"),
    }
}

/// Aviso de que algo cambió. Muchos seguidos cuentan como uno.
#[derive(Clone)]
pub struct Changes {
    sender: mpmc::Sender<()>,
    receiver: Receiver<()>,
}

impl Default for Changes {
    fn default() -> Self {
        let (sender, receiver) = mpmc::bounded(NonZeroUsize::MIN);
        Self { sender, receiver }
    }
}

impl Changes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn notice(&self) {
        // Si está lleno, ya había uno sin atender.
        let _ = self.sender.try_send(());
    }

    /// Avisa con cada señal que cumple `rule`, hasta que se suelta la tarea.
    pub async fn watch(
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
    pub async fn watch_owner(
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
    pub async fn wait(&self) -> bool {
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
pub fn signals(service: &'static str, path: &'static str) -> zbus::Result<MatchRule<'static>> {
    MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(service)
        .path_namespace(path)
        .build()
}

/// Cuenta lo que da `read` cada vez que `service` avisa algo, si es distinto de lo anterior.
/// Termina cuando `changed` devuelve falso.
pub async fn follow<T, F>(
    connection: Connection,
    service: &'static str,
    path: &'static str,
    read: impl Fn(Connection) -> F,
    changed: impl Fn(Option<T>) -> bool,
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
        Err(error) => {
            warn!(%error, service, "no se va a mostrar su estado");
            changed(None);
            return;
        }
    };
    // Nada todavía: que el servicio falte también se avisa.
    let mut last: Option<Option<T>> = None;
    loop {
        // Falla si el servicio no está.
        let state = read(connection.clone()).await.unwrap_or_default();
        if last.as_ref() != Some(&state) {
            if !changed(state.clone()) {
                return;
            }
            last = Some(state);
        }
        if !changes.wait().await {
            return;
        }
    }
}

/// Llama a un método y lee su respuesta.
pub async fn call<R>(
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

pub async fn properties(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<Properties> {
    let place = (service, path, "org.freedesktop.DBus.Properties");
    call(connection, place, "GetAll", &(interface,)).await
}

pub async fn set_property(
    connection: &Connection,
    (service, path, interface): (&str, &str, &str),
    name: &str,
    value: Variant<'_>,
) -> zbus::Result<()> {
    let place = (service, path, "org.freedesktop.DBus.Properties");
    call(connection, place, "Set", &(interface, name, value)).await
}

/// Todos los objetos de un servicio: ruta, interfaz y propiedades.
pub type Objects = HashMap<String, HashMap<String, Properties>>;

pub async fn objects(connection: &Connection, service: &str, path: &str) -> zbus::Result<Objects> {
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
pub trait Read {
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
pub fn unwrap<'v, 'a>(mut value: &'v Variant<'a>) -> &'v Variant<'a> {
    while let Variant::Variant(inner) = value {
        value = inner;
    }
    value
}

/// Cadena o ruta.
pub fn text(value: &Variant) -> Option<String> {
    match unwrap(value) {
        Variant::Str(text) => Some(text.as_str().to_owned()),
        Variant::ObjectPath(path) => Some(path.as_str().to_owned()),
        _ => None,
    }
}

pub fn number(value: &Variant) -> Option<i64> {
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

pub fn flag(value: &Variant) -> bool {
    matches!(unwrap(value), Variant::Bool(true))
}

/// Contenido de un arreglo.
pub fn list<'v, 'a>(value: &'v Variant<'a>) -> &'v [Variant<'a>] {
    match unwrap(value) {
        Variant::Array(array) => array.inner(),
        _ => &[],
    }
}

/// Campos de una estructura.
pub fn fields<'v, 'a>(value: &'v Variant<'a>) -> &'v [Variant<'a>] {
    match unwrap(value) {
        Variant::Structure(structure) => structure.fields(),
        _ => &[],
    }
}

/// Bytes de un arreglo, hasta `most`.
pub fn bytes(value: &Variant, most: usize) -> Option<Vec<u8>> {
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
pub fn short(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}
