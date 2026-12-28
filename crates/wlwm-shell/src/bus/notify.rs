//! Servidor de notificaciones, `org.freedesktop.Notifications`.
//!
//! Acá se habla con los programas; qué se muestra y qué se guarda lo decide la barra.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use tracing::{info, warn};
use wlwm_ui::{Image, image::from_pixels};
use zbus::{
    Connection, OwnedVariant, Variant,
    fdo::{RequestNameFlags, RequestNameReply},
    interface,
    object_server::SignalEmitter,
};
use zruntime::mpmc::Receiver;

use super::{Update, Updates, bytes, fields, flag, number, short, text, tray::Icon};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// Lado en píxeles de la imagen que se guarda. Alcanza para una escala de 2.
pub const PICTURE: u32 = 96;
const MAX_ACTIONS: usize = 6;
/// De acá para arriba son los avisos propios.
pub const OWN: u32 = u32::MAX - 1000;

/// Una notificación de un programa.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub id: u32,
    /// Nombre del programa, como lo da él.
    pub app: String,
    /// Su `.desktop`, sin la extensión.
    pub entry: Option<String>,
    pub title: String,
    pub body: String,
    pub icon: Icon,
    /// Por ejemplo, la foto de quien escribe.
    pub picture: Icon,
    pub urgency: Urgency,
    /// Botones: clave y texto.
    pub actions: Vec<(String, String)>,
    /// Tocarla avisa al programa.
    pub clickable: bool,
    /// Sigue después de usar un botón.
    pub resident: bool,
    /// No se guarda.
    pub transient: bool,
    /// Cuánto pidió estar a la vista. Cero: hasta que se la cierre.
    pub timeout: Option<Duration>,
    /// Archivo que abre wlwm al tocarla.
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Acción de tocar la notificación misma.
pub const DEFAULT: &str = "default";

#[derive(Debug)]
pub enum Event {
    /// Nueva, o en lugar de la que tiene el mismo número.
    Show(Box<Notice>),
    Close(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Se eligió un botón, con el permiso para pasar al frente.
    Action {
        id: u32,
        key: String,
        token: Option<String>,
    },
    /// Ya no existen.
    Closed(Vec<u32>, Reason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Expired = 1,
    Dismissed = 2,
}

struct Server {
    /// Último número dado.
    last: Mutex<u32>,
    updates: Sender<Update>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)] // Los pide el protocolo.
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
    ) -> u32 {
        let id = {
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if (1..=*last).contains(&replaces_id) {
                replaces_id
            } else {
                *last = if *last + 1 >= OWN { 1 } else { *last + 1 };
                *last
            }
        };
        let mut notice = Notice {
            id,
            app: short(app_name.trim(), 100),
            entry: None,
            title: short(summary.trim(), 200),
            body: short(&plain(body), 1000),
            icon: named(app_icon),
            picture: Icon::None,
            urgency: Urgency::Normal,
            actions: Vec::new(),
            clickable: false,
            resident: false,
            transient: false,
            timeout: u64::try_from(expire_timeout).ok().map(Duration::from_millis),
            file: None,
        };
        read_hints(&mut notice, &hints);
        for pair in actions.as_chunks::<2>().0 {
            let [key, label] = pair;
            if key == DEFAULT {
                notice.clickable = true;
            } else if notice.actions.len() < MAX_ACTIONS && !label.trim().is_empty() {
                notice.actions.push((key.clone(), short(label.trim(), 60)));
            }
        }
        let _ = self.updates.send(Update::Notify(Event::Show(Box::new(notice))));
        id
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        const CLOSED_BY_THE_PROGRAM: u32 = 3;
        if id < OWN {
            let _ = self.updates.send(Update::Notify(Event::Close(id)));
            let _ = Self::notification_closed(&emitter, id, CLOSED_BY_THE_PROGRAM).await;
        }
    }

    fn get_capabilities(&self) -> Vec<&str> {
        // Sin `body-markup`: el texto va sin formato.
        vec!["actions", "body", "icon-static", "persistence"]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("wlwm", "wlwm", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action_key: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;
}

pub async fn run(connection: Connection, requests: Receiver<Request>, updates: Updates) {
    let server = Server {
        last: Mutex::default(),
        updates,
    };
    let serving = async {
        connection.object_server().at(PATH, server).await?;
        // Sin sacárselo a otro: wlwm puede estar en una ventana de otro escritorio.
        let reply = connection
            .request_name_with_flags(NAME, RequestNameFlags::empty())
            .await?;
        if reply != RequestNameReply::PrimaryOwner {
            info!("otro programa muestra las notificaciones; se espera a que termine");
        }
        zbus::Result::Ok(SignalEmitter::new(&connection, PATH)?.into_owned())
    };
    let emitter = match serving.await {
        Ok(emitter) => emitter,
        Err(error) => return warn!(%error, "sin notificaciones"),
    };
    while let Ok(request) = requests.recv().await {
        let sent = match request {
            Request::Action { id, key, token } => {
                if let Some(token) = token {
                    let _ = Server::activation_token(&emitter, id, &token).await;
                }
                Server::action_invoked(&emitter, id, &key).await
            }
            Request::Closed(ids, reason) => {
                let mut sent = Ok(());
                for id in ids {
                    sent = Server::notification_closed(&emitter, id, reason as u32).await;
                }
                sent
            }
        };
        if let Err(error) = sent {
            warn!(%error, "no se pudo avisar a un programa");
        }
    }
}

/// Un nombre del tema, una ruta o una dirección `file://`.
fn named(name: &str) -> Icon {
    let name = name.strip_prefix("file://").unwrap_or(name).trim();
    if name.is_empty() {
        return Icon::None;
    }
    Icon::Name {
        name: short(name, 4096),
        folder: None,
    }
}

fn read_hints(notice: &mut Notice, hints: &HashMap<String, OwnedVariant>) {
    let hint = |name: &str| hints.get(name).map(|value| &**value);
    let set = |name: &str| hint(name).is_some_and(|value| flag(value) || number(value) == Some(1));
    notice.urgency = match hint("urgency").and_then(number) {
        Some(0) => Urgency::Low,
        Some(2) => Urgency::Critical,
        _ => Urgency::Normal,
    };
    notice.entry = hint("desktop-entry")
        .and_then(text)
        .map(|entry| short(&entry, 200));
    notice.resident = set("resident");
    notice.transient = set("transient");
    // Los nombres con guion bajo son de versiones anteriores de la norma.
    let data = ["image-data", "image_data"].into_iter().find_map(hint);
    let path = ["image-path", "image_path"].into_iter().find_map(hint);
    notice.picture = match (data.and_then(picture), path.and_then(text)) {
        (Some(image), _) => Icon::Pixels(image),
        (None, Some(path)) => named(&path),
        (None, None) => hint("icon_data")
            .and_then(picture)
            .map_or(Icon::None, Icon::Pixels),
    };
}

/// Imagen sin comprimir: ancho, alto, bytes por fila, si tiene opacidad, bits, canales y datos.
fn picture(value: &Variant) -> Option<Image> {
    const MAX_SIDE: usize = 4096;
    let [width, height, stride, _, bits, channels, data] = fields(value) else {
        return None;
    };
    let size = |value| usize::try_from(number(value)?).ok();
    let (width, height, stride) = (size(width)?, size(height)?, size(stride)?);
    let channels = size(channels)?;
    let valid = (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && number(bits) == Some(8)
        && (3..=4).contains(&channels)
        && (width * channels..=MAX_SIDE * 8).contains(&stride);
    if !valid {
        return None;
    }
    let data = bytes(data, stride * height)?;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in data.chunks(stride) {
        for pixel in row.get(..width * channels)?.chunks_exact(channels) {
            pixels.extend_from_slice(&pixel[..3]);
            pixels.push(pixel.get(3).copied().unwrap_or(255));
        }
    }
    from_pixels(pixels, width as u32, height as u32, PICTURE)
}

/// Quita el formato que permite la norma. Lo que no es una etiqueta conocida queda como está.
pub fn plain(text: &str) -> String {
    const TAGS: [&str; 6] = ["b", "i", "u", "a", "img", "br"];
    const ENTITIES: [(&str, char); 6] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
        ("&#39;", '\''),
    ];
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let inside = rest[1..end].trim_matches('/');
            let name = inside
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_lowercase();
            if TAGS.contains(&name.as_str()) {
                if name == "br" {
                    clean.push('\n');
                }
                rest = &rest[end + 1..];
                continue;
            }
        }
        if let Some((entity, meaning)) = ENTITIES.iter().find(|(entity, _)| rest.starts_with(entity)) {
            clean.push(*meaning);
            rest = &rest[entity.len()..];
            continue;
        }
        clean.push(c);
        rest = &rest[c.len_utf8()..];
    }
    clean.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::reexports::calloop::channel::channel;
    use zbus::Structure;

    use super::*;

    #[test]
    fn markup_is_removed() {
        assert_eq!(
            plain("<b>Hola</b> <a href=\"x\">vos</a> &amp; 1 < 2 > 0<br/>fin"),
            "Hola vos & 1 < 2 > 0\nfin"
        );
        assert_eq!(plain("a <script>b"), "a <script>b");
        assert_eq!(plain("&amp;lt; <"), "&lt; <");
        assert_eq!(plain("ñ<i"), "ñ<i");
    }

    fn raw(width: i32, height: i32, stride: i32, channels: i32, data: Vec<u8>) -> Variant<'static> {
        Variant::from(Structure::from((
            width,
            height,
            stride,
            channels == 4,
            8_i32,
            channels,
            data,
        )))
    }

    #[test]
    fn raw_pictures() {
        // La última fila puede venir sin relleno.
        let data = vec![10, 20, 30, 0, 40, 50, 60];
        let image = picture(&raw(1, 2, 4, 3, data)).unwrap();
        assert_eq!(image.size(), (1, 2));
        assert_eq!(image.data(), [30, 20, 10, 255, 60, 50, 40, 255]);
        let big = picture(&raw(400, 200, 1600, 4, vec![255; 320_000])).unwrap();
        assert_eq!(big.size(), (PICTURE, PICTURE / 2));
        for wrong in [
            raw(2, 2, 6, 3, vec![0; 5]),
            raw(-1, 2, 6, 3, vec![0; 5]),
            raw(i32::MAX, i32::MAX, i32::MAX, 4, vec![0; 5]),
            raw(4, 4, 1, 4, vec![0; 64]),
            Variant::from("nada"),
        ] {
            assert!(picture(&wrong).is_none());
        }
    }

    #[test]
    fn numbers_and_actions() {
        let (updates, received) = channel();
        let server = Server {
            last: Mutex::default(),
            updates,
        };
        let notify = |replaces, actions: &[&str]| {
            let actions = actions.iter().map(|text| (*text).to_owned()).collect();
            let hints = HashMap::from([("urgency".to_owned(), OwnedVariant::from(2_u8))]);
            server.notify("app", replaces, "", "Hola", "", actions, hints, -1)
        };
        assert_eq!(notify(0, &[]), 1);
        assert_eq!(notify(50, &["default", "", "ver", "Ver", "suelto"]), 2);
        assert_eq!(notify(1, &[]), 1);
        let Ok(Update::Notify(Event::Show(_))) = received.try_recv() else {
            panic!();
        };
        let Ok(Update::Notify(Event::Show(second))) = received.try_recv() else {
            panic!();
        };
        assert!(second.clickable);
        assert_eq!(second.actions, [("ver".into(), "Ver".into())]);
        assert_eq!((second.urgency, second.timeout), (Urgency::Critical, None));
        *server.last.lock().unwrap() = OWN - 1;
        assert_eq!(notify(0, &[]), 1);
    }
}
