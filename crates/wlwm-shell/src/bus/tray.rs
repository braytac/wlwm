//! Íconos que ponen otros programas junto al reloj, con `StatusNotifierItem`.
//!
//! wlwm es a la vez el registro (`StatusNotifierWatcher`) y quien los muestra. Los íconos viejos
//! por XEmbed no se pueden soportar: ese protocolo es de X11.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::{info, warn};
use wlwm_ui::{Image, image::from_pixels};
use zbus::{
    Connection, MatchRule, Variant,
    fdo::{self, RequestNameFlags, RequestNameReply},
    interface,
    message::{Header, Type},
    object_server::SignalEmitter,
};
use zruntime::{
    Shared, Task,
    mpmc::{self, Receiver},
};

use super::{
    Changes, Properties, Read, Update, Updates, call,
    dbusmenu::{self, Entry},
    fields, list, number, properties, short,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const ITEM_PATH: &str = "/StatusNotifierItem";
/// Lo que ponen los programas que no tienen menú.
const NO_MENU: &str = "/NO_DBUSMENU";
const MAX_ITEMS: usize = 64;
/// Lado de imagen a partir del que no hace falta una más grande.
const ENOUGH: u32 = 48;
const MAX_SIDE: u32 = 1024;
/// Lado de la imagen que se guarda.
const MAX_SIZE: u32 = 96;

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Distingue a dos íconos del mismo programa. Cambia en cada arranque.
    pub key: String,
    /// Nombre que elige el programa. No cambia, y sirve para recordar dónde va.
    pub id: String,
    pub title: String,
    pub status: Status,
    pub icon: Icon,
    pub tip: String,
    /// El clic izquierdo también abre el menú.
    pub is_menu: bool,
    pub menu: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// No tiene nada que contar.
    Passive,
    Active,
    NeedsAttention,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Icon {
    #[default]
    None,
    /// Del tema, o de una carpeta del programa.
    Name {
        name: String,
        folder: Option<String>,
    },
    Pixels(Image),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Clic izquierdo o central, con el lugar en la pantalla y el permiso para pasar al frente.
    Click {
        key: String,
        main: bool,
        at: (i32, i32),
        token: Option<String>,
    },
    /// Pasos de la rueda.
    Scroll {
        key: String,
        steps: i32,
        vertical: bool,
    },
    /// Leer el menú. Si no tiene, que el programa muestre el suyo.
    OpenMenu {
        key: String,
        at: (i32, i32),
    },
    /// Se está por mostrar un submenú.
    OpenSubmenu {
        key: String,
        id: i32,
    },
    ClickMenu {
        key: String,
        id: i32,
        time: u32,
    },
    CloseMenu,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Solo queda envenenado si otra tarea entró en pánico; la lista sigue siendo válida.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Dirección de un ícono en el bus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Address {
    service: String,
    path: String,
}

impl Address {
    fn key(&self) -> String {
        format!("{}{}", self.service, self.path)
    }

    /// Algunos programas mandan su nombre en el bus y otros una ruta.
    fn new(argument: &str, sender: &str) -> Self {
        let (service, path) = if argument.starts_with('/') {
            (sender, argument)
        } else {
            match argument.find('/') {
                Some(slash) => argument.split_at(slash),
                None => (argument, ITEM_PATH),
            }
        };
        Self {
            service: service.to_owned(),
            path: path.to_owned(),
        }
    }
}

type Registered = Arc<Mutex<Vec<Address>>>;

struct Watcher {
    registered: Registered,
    added: mpmc::Sender<Address>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let sender = header.sender().map(|name| name.as_str()).unwrap_or_default();
        let address = Address::new(service, sender);
        {
            let mut registered = lock(&self.registered);
            if registered.contains(&address) {
                return Ok(());
            }
            if registered.len() >= MAX_ITEMS {
                return Err(fdo::Error::LimitsExceeded("demasiados íconos".into()));
            }
            registered.push(address.clone());
        }
        let key = address.key();
        let _ = self.added.try_send(address);
        Self::status_notifier_item_registered(&emitter, &key).await?;
        Ok(())
    }

    /// wlwm ya los muestra: otro programa que también lo haga no cambia nada.
    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        lock(&self.registered).iter().map(Address::key).collect()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Íconos que se están mostrando.
#[derive(Clone)]
struct Host {
    connection: Connection,
    registered: Registered,
    items: Arc<Mutex<Vec<(Address, Item)>>>,
    updates: Updates,
}

pub async fn run(connection: Connection, requests: Receiver<Request>, updates: Updates) {
    let registered = Registered::default();
    let (added, to_add) = mpmc::unbounded();
    let watcher = Watcher {
        registered: registered.clone(),
        added,
    };
    let serving = async {
        connection.object_server().at(WATCHER_PATH, watcher).await?;
        // Sin sacárselo a otro: wlwm puede estar en una ventana de otro escritorio.
        let reply = connection
            .request_name_with_flags(WATCHER, RequestNameFlags::empty())
            .await?;
        if reply != RequestNameReply::PrimaryOwner {
            info!("otro programa muestra los íconos de sistema; se espera a que termine");
        }
        zbus::Result::Ok(SignalEmitter::new(&connection, WATCHER_PATH)?.into_owned())
    };
    match serving.await {
        Ok(emitter) => {
            // Avisa a los que ya estaban abiertos.
            let _ = Watcher::status_notifier_host_registered(&emitter).await;
        }
        Err(error) => return warn!(%error, "sin íconos de sistema"),
    }
    let host = Host {
        connection,
        registered,
        items: Arc::default(),
        updates,
    };
    let adding = host.clone();
    zruntime::spawn(async move {
        while let Ok(address) = to_add.recv().await {
            let host = adding.clone();
            zruntime::spawn(async move { host.follow(address).await }).detach();
        }
    })
    .detach();

    let mut open: Option<OpenMenu> = None;
    while let Ok(request) = requests.recv().await {
        host.handle(request, &mut open).await;
    }
}

/// Menú a la vista, que se vuelve a leer si el programa lo cambia.
struct OpenMenu {
    address: Address,
    menu: String,
    _watching: Task<(), Shared>,
}

impl Host {
    fn publish(&self) {
        let items = lock(&self.items).iter().map(|(_, item)| item.clone()).collect();
        let _ = self.updates.send(Update::Tray(items));
    }

    /// Mantiene un ícono al día hasta que su programa se va.
    async fn follow(&self, address: Address) {
        let changes = Changes::new();
        let watching = async {
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(address.service.clone())
                .path(address.path.clone())
                .build()?;
            let signals = changes.watch(&self.connection, rule).await?;
            zbus::Result::Ok((
                signals,
                changes.watch_owner(&self.connection, &address.service).await?,
            ))
        };
        let _watching = watching.await;
        if let Err(error) = &_watching {
            warn!(%error, service = address.service, "un ícono de sistema tiene un nombre inválido");
        }
        while _watching.is_ok() {
            let values = properties(&self.connection, &address.service, &address.path, ITEM).await;
            let values = match values {
                Ok(values) => values,
                Err(error) => {
                    info!(%error, service = address.service, "se fue un ícono de sistema");
                    break;
                }
            };
            let item = item(address.key(), &values);
            let changed = {
                let mut items = lock(&self.items);
                match items.iter_mut().find(|(other, _)| *other == address) {
                    Some((_, old)) if *old == item => false,
                    Some((_, old)) => {
                        *old = item;
                        true
                    }
                    None => {
                        items.push((address.clone(), item));
                        true
                    }
                }
            };
            if changed {
                self.publish();
            }
            if !changes.wait().await {
                break;
            }
        }
        lock(&self.registered).retain(|other| *other != address);
        lock(&self.items).retain(|(other, _)| *other != address);
        self.publish();
        if let Ok(emitter) = SignalEmitter::new(&self.connection, WATCHER_PATH) {
            let _ = Watcher::status_notifier_item_unregistered(&emitter, &address.key()).await;
        }
    }

    fn find(&self, key: &str) -> Option<(Address, Item)> {
        lock(&self.items)
            .iter()
            .find(|(_, item)| item.key == key)
            .cloned()
    }

    async fn handle(&self, request: Request, open: &mut Option<OpenMenu>) {
        match request {
            Request::Click { key, main, at, token } => {
                let Some((address, item)) = self.find(&key) else {
                    return;
                };
                let host = self.clone();
                // El programa puede tardar en contestar.
                let click = async move {
                    let place = (address.service.as_str(), address.path.as_str(), ITEM);
                    if let Some(token) = token {
                        // Es una extensión de KDE: muchos no la tienen.
                        let _: zbus::Result<()> =
                            call(&host.connection, place, "ProvideXdgActivationToken", &(token,)).await;
                    }
                    let method = if main { "Activate" } else { "SecondaryActivate" };
                    let done: zbus::Result<()> = call(&host.connection, place, method, &at).await;
                    if let Err(error) = done {
                        info!(%error, id = item.id, "el ícono no acepta el clic");
                        // Los de AppIndicator solo tienen menú.
                        if main && item.menu.is_some() {
                            let _ = host.updates.send(Update::TrayMenu(key, Vec::new()));
                        }
                    }
                };
                zruntime::spawn(click).detach();
            }
            Request::Scroll { key, steps, vertical } => {
                if let Some((address, _)) = self.find(&key) {
                    let direction = if vertical { "vertical" } else { "horizontal" };
                    let place = (address.service.as_str(), address.path.as_str(), ITEM);
                    let _: zbus::Result<()> =
                        call(&self.connection, place, "Scroll", &(steps, direction)).await;
                }
            }
            Request::OpenMenu { key, at } => {
                let Some((address, item)) = self.find(&key) else {
                    return;
                };
                let Some(menu) = item.menu else {
                    let place = (address.service.as_str(), address.path.as_str(), ITEM);
                    let done: zbus::Result<()> = call(&self.connection, place, "ContextMenu", &at).await;
                    if let Err(error) = done {
                        info!(%error, id = item.id, "el ícono no tiene menú");
                    }
                    return;
                };
                *open = self.open_menu(key, address, menu).await;
            }
            Request::OpenSubmenu { key, id } => {
                if let Some(open) = open {
                    self.send_menu(&key, &open.address, &open.menu, id).await;
                    self.event(open, id, "opened", 0).await;
                }
            }
            Request::ClickMenu { key, id, time } => {
                if let Some(open) = open
                    && open.address.key() == key
                {
                    self.event(open, id, "clicked", time).await;
                }
            }
            Request::CloseMenu => {
                if let Some(open) = open.take() {
                    self.event(&open, 0, "closed", 0).await;
                }
            }
        }
    }

    async fn event(&self, open: &OpenMenu, id: i32, event: &str, time: u32) {
        let place = (open.address.service.as_str(), open.menu.as_str());
        dbusmenu::event(&self.connection, place, id, event, time).await;
    }

    async fn send_menu(&self, key: &str, address: &Address, menu: &str, id: i32) {
        let entries: Vec<Entry> = dbusmenu::read(&self.connection, (&address.service, menu), id).await;
        if !entries.is_empty() {
            let _ = self.updates.send(Update::TrayMenu(key.to_owned(), entries));
        }
    }

    async fn open_menu(&self, key: String, address: Address, menu: String) -> Option<OpenMenu> {
        self.send_menu(&key, &address, &menu, 0).await;
        let changes = Changes::new();
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(address.service.clone())
            .path(menu.clone())
            .interface("com.canonical.dbusmenu")
            .build();
        let host = self.clone();
        let (service, path) = (address.clone(), menu.clone());
        let watching = zruntime::spawn(async move {
            let Ok(rule) = rule else { return };
            let _signals = match changes.watch(&host.connection, rule).await {
                Ok(task) => task,
                Err(error) => return warn!(%error, "el menú no se va a actualizar"),
            };
            while changes.wait().await {
                host.send_menu(&key, &service, &path, 0).await;
            }
        });
        let open = OpenMenu {
            address,
            menu,
            _watching: watching,
        };
        self.event(&open, 0, "opened", 0).await;
        Some(open)
    }
}

fn item(key: String, values: &Properties) -> Item {
    let text = |name: &str| values.text(name).filter(|text| !text.is_empty());
    let status = match text("Status").as_deref() {
        Some("Passive") => Status::Passive,
        Some("NeedsAttention") => Status::NeedsAttention,
        _ => Status::Active,
    };
    let folder = text("IconThemePath");
    let icon = |name: &str, pixels: &str| {
        // La imagen propia tiene prioridad si el nombre no está en ningún tema; eso se sabe
        // recién al buscarlo, así que con los dos gana el nombre solo si trae su carpeta.
        let image = values.get(pixels).and_then(|pixels| pixmap(pixels));
        match (text(name), image) {
            (Some(name), None) => Icon::Name {
                name: short(&name, 4096),
                folder: folder.clone(),
            },
            (_, Some(image)) => Icon::Pixels(image),
            (None, None) => Icon::None,
        }
    };
    let mut shown = icon("IconName", "IconPixmap");
    if status == Status::NeedsAttention {
        match icon("AttentionIconName", "AttentionIconPixmap") {
            Icon::None => {}
            attention => shown = attention,
        }
    }
    let title = short(&text("Title").or_else(|| text("Id")).unwrap_or_default(), 200);
    // Nombre de ícono, imágenes, título y texto.
    let tip = match values.get("ToolTip").map(|tip| fields(tip)) {
        Some([_, _, head, body]) => {
            let parts = [head, body].map(|part| super::text(part).unwrap_or_default());
            let parts: Vec<&str> = parts
                .iter()
                .map(|part| part.trim())
                .filter(|part| !part.is_empty())
                .collect();
            short(&super::notify::plain(&parts.join("\n")), 500)
        }
        _ => String::new(),
    };
    Item {
        key,
        id: short(&text("Id").unwrap_or_default(), 200),
        tip: if tip.is_empty() { title.clone() } else { tip },
        title,
        status,
        icon: shown,
        is_menu: values.flag("ItemIsMenu"),
        menu: text("Menu").filter(|path| path != "/" && path != NO_MENU),
    }
}

/// La mejor de varias imágenes: ancho, alto y píxeles ARGB en orden de red.
fn pixmap(value: &Variant) -> Option<Image> {
    let mut best: Option<(u32, u32, &Variant)> = None;
    for image in list(value) {
        let [width, height, data] = fields(image) else {
            continue;
        };
        let side = |value| {
            u32::try_from(number(value)?)
                .ok()
                .filter(|side| (1..=MAX_SIDE).contains(side))
        };
        let (Some(width), Some(height)) = (side(width), side(height)) else {
            continue;
        };
        let better = best.is_none_or(|(old, _, _)| {
            if old < ENOUGH {
                width > old
            } else {
                (ENOUGH..old).contains(&width)
            }
        });
        if better {
            best = Some((width, height, data));
        }
    }
    let (width, height, data) = best?;
    let length = width as usize * height as usize * 4;
    let data = super::bytes(data, length).filter(|data| data.len() == length)?;
    // De opacidad primero a opacidad al final.
    let pixels = data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[a, r, g, b]| [*r, *g, *b, *a]);
    from_pixels(pixels.collect(), width, height, MAX_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_register_in_different_ways() {
        let address = |argument| {
            let address = Address::new(argument, ":1.5");
            (address.service, address.path)
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(address("/org/ayatana/x"), pair(":1.5", "/org/ayatana/x"));
        assert_eq!(address("org.kde.x-1-1"), pair("org.kde.x-1-1", ITEM_PATH));
        assert_eq!(address(":1.9/Otro"), pair(":1.9", "/Otro"));
    }

    fn picture(side: i32, pixel: [u8; 4]) -> (i32, i32, Vec<u8>) {
        (side, side, pixel.repeat((side * side) as usize))
    }

    fn values(items: Vec<(&str, Variant)>) -> Properties {
        items
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.try_into_owned().unwrap()))
            .collect()
    }

    #[test]
    fn the_best_picture_is_converted() {
        let pictures = vec![
            picture(16, [255, 1, 1, 1]),
            picture(64, [128, 255, 0, 10]),
            picture(256, [255, 2, 2, 2]),
        ];
        let image = pixmap(&Variant::from(pictures)).unwrap();
        assert_eq!(image.size(), (64, 64));
        // Azul, verde, rojo y opacidad.
        assert_eq!(image.data()[..4], [5, 0, 128, 128]);
        let wrong = (9999, 9999, vec![0_u8; 4]);
        assert!(pixmap(&Variant::from(vec![wrong])).is_none());
        let short = (16, 16, vec![0_u8; 4]);
        assert!(pixmap(&Variant::from(vec![short])).is_none());
    }

    #[test]
    fn attention_changes_the_icon() {
        let mut items = vec![
            ("Id", "chat".into()),
            ("IconName", "chat".into()),
            ("IconThemePath", "/opt/chat".into()),
            ("AttentionIconName", "chat-nuevo".into()),
            ("Menu", "/NO_DBUSMENU".into()),
        ];
        let name = |item: &Item| match &item.icon {
            Icon::Name { name, folder } => (name.clone(), folder.clone()),
            other => panic!("{other:?}"),
        };
        let folder = Some("/opt/chat".to_owned());
        let calm = item("x".into(), &values(items.clone_all()));
        assert_eq!(name(&calm), ("chat".into(), folder.clone()));
        assert_eq!((calm.tip.as_str(), calm.menu), ("chat", None));
        items.push(("Status", "NeedsAttention".into()));
        let urgent = item("x".into(), &values(items));
        assert_eq!(urgent.status, Status::NeedsAttention);
        assert_eq!(name(&urgent), ("chat-nuevo".into(), folder));
    }

    trait CloneAll {
        fn clone_all(&self) -> Self;
    }

    impl CloneAll for Vec<(&str, Variant<'_>)> {
        fn clone_all(&self) -> Self {
            self.iter()
                .map(|(name, value)| (*name, value.try_clone().unwrap()))
                .collect()
        }
    }
}
