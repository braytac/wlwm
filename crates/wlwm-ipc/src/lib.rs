//! Mensajes entre el compositor y sus programas: un objeto JSON por línea en un socket Unix.
//!
//! Lo que ya resuelve un protocolo de Wayland no pasa por acá.

use std::{
    ffi::OsStr,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Cambia cuando un mensaje deja de ser compatible.
pub const VERSION: u32 = 1;
/// Una línea más larga corta la conexión.
pub const MAX_LINE: usize = 64 * 1024;
/// Variable de entorno que reciben los programas si wlwm corre en una ventana de otro escritorio.
pub const NESTED: &str = "WLWM_NESTED";
/// Anidada, los programas usan ajustes de GTK propios: cambiarlos no toca los del escritorio de afuera.
pub const OWN_SETTINGS: &str = "WLWM_OWN_SETTINGS";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("mensaje inválido: {0}")]
    Invalid(#[from] serde_json::Error),
    #[error("versión {0} del mensaje; se espera la {VERSION}")]
    Version(u32),
    #[error("mensaje de más de {MAX_LINE} bytes")]
    TooLong,
}

/// Pedido de un programa al compositor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    /// Recibir los eventos a partir de ahora.
    Subscribe,
    /// Minimizar todo, o deshacerlo.
    ShowDesktop,
    /// Abrir o cerrar la vista de tareas.
    TaskView,
    /// Cambiar a la distribución de teclado `n`, desde 0.
    KeyboardLayout(usize),
    /// Contarle a la barra que no se pudo abrir algo, para que lo avise.
    NotOpened(String),
    /// Contarle a la barra que un archivo no se pudo copiar, mover o renombrar.
    FileFailed(String),
    /// Contarle a la barra que se guardó una captura de pantalla.
    Captured(PathBuf),
    /// Los monitores conectados. Se contesta con [`Event::Outputs`].
    Outputs,
    /// Probar otros ajustes de monitores. Vuelven solos a los [`TRIAL`] segundos.
    TryOutputs(Vec<OutputSettings>),
    /// Quedarse con lo que se probó, o deshacerlo ya.
    EndTrial { keep: bool },
    /// Quién dibuja la pantalla. Se contesta con [`Event::Render`].
    Render,
    /// Apagar las pantallas hasta que se use el teclado o el mouse.
    ScreensOff,
    /// Un recado para la barra o de ella: les llega a todos los que escuchan.
    Relay(Relay),
    /// Bloquear la pantalla.
    Lock,
    /// Mostrar el protector de pantalla.
    Saver,
    /// Terminar wlwm.
    Quit,
}

/// Lo que el compositor le cuenta a un programa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// Un atajo que atiende la barra.
    Shell {
        command: Command,
        /// Monitor donde está el puntero.
        output: Option<String>,
    },
    /// Un panel tenía el teclado y se hizo clic en otro programa: los menús se cierran.
    ClickedOutside,
    /// Distribuciones de teclado, con su nombre en inglés. Llega al suscribirse, si hay más de
    /// una, y cuando cambia algo.
    Keyboard {
        layouts: Vec<String>,
        active: usize,
    },
    /// La pantalla se bloqueó o se desbloqueó. Al suscribirse llega solo si lo está.
    Locked(bool),
    /// Se pidió bloquear y ya estaba el protector: al salir, que pida la contraseña.
    LockAgain,
    Outputs(Vec<Output>),
    Render(Render),
    Relay(Relay),
    /// No se pudo abrir algo.
    NotOpened(String),
    /// No se pudo copiar, mover o renombrar un archivo.
    FileFailed(String),
    /// Se guardó una captura de pantalla.
    Captured(PathBuf),
    /// El pedido no se entendió.
    Error(String),
}

/// Lo que se le puede pedir a la barra con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// Abrir o cerrar el menú inicio.
    StartMenu,
    /// Abrir el cuadro Ejecutar.
    RunDialog,
    /// Menú de administración del botón inicio.
    AdminMenu,
    /// Abrir el administrador de tareas, o traerlo al frente.
    TaskManager,
    /// Abrir o alternar un elemento de la barra, desde 0.
    TaskbarItem(u8),
    /// Teclas de sonido y de brillo.
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
    PowerButton,
    LidClosed,
}

/// Lo que la barra y el panel de control se dicen por medio del compositor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Relay {
    /// Pide los íconos de sistema. Se contesta con `Tray`.
    AskTray,
    Tray(Vec<TrayIcon>),
    /// Deja un ícono siempre a la vista, o lo manda con los ocultos.
    ShowTray {
        id: String,
        shown: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayIcon {
    pub id: String,
    pub title: String,
    pub shown: bool,
}

/// Segundos que dura una prueba de monitores.
pub const TRIAL: u64 = 15;

/// Un monitor conectado, aunque esté apagado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub settings: OutputSettings,
    /// Los que admite, como `1920x1080@60`, el preferido primero.
    pub modes: Vec<String>,
    /// En píxeles lógicos.
    pub size: (i32, i32),
}

/// Quién dibuja la pantalla en esta sesión.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Render {
    /// El modo con el que arrancó, como en la configuración: `auto`, `cpu` o `gpu`.
    pub mode: String,
    /// Dibuja el procesador, lo haya pedido el modo o no.
    pub software: bool,
    /// Como se presenta OpenGL, por ejemplo `llvmpipe (LLVM 20.1.2, 256 bits)`.
    pub driver: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputSettings {
    /// Nombre del conector, por ejemplo `HDMI-A-1`.
    pub name: String,
    pub enabled: bool,
    pub mode: Option<String>,
    pub scale: f64,
    /// Grados hacia la derecha: 0, 90, 180 o 270.
    #[serde(default)]
    pub rotation: u16,
    pub position: Option<[i32; 2]>,
}

#[derive(Serialize, Deserialize)]
struct Message<T> {
    version: u32,
    message: T,
}

/// Una línea lista para enviar, con su salto al final.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>, Error> {
    let mut line = serde_json::to_vec(&Message {
        version: VERSION,
        message,
    })?;
    line.push(b'\n');
    Ok(line)
}

fn decode<T: DeserializeOwned>(line: &[u8]) -> Result<T, Error> {
    // La versión se mira primero: el contenido de otra versión puede no entenderse.
    let Message { version, message } = serde_json::from_slice::<Message<serde_json::Value>>(line)?;
    if version != VERSION {
        return Err(Error::Version(version));
    }
    Ok(serde_json::from_value(message)?)
}

/// Separa en mensajes lo que llega por un socket.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    /// Suma `bytes` y devuelve los mensajes completos. `TooLong` obliga a cortar la conexión:
    /// ya no se sabe dónde empieza el próximo.
    pub fn push<T: DeserializeOwned>(&mut self, bytes: &[u8]) -> Result<Vec<Result<T, Error>>, Error> {
        self.pending.extend_from_slice(bytes);
        let mut messages = Vec::new();
        let mut start = 0;
        while let Some(length) = self.pending[start..].iter().position(|byte| *byte == b'\n') {
            if length > MAX_LINE {
                return Err(Error::TooLong);
            }
            messages.push(decode(&self.pending[start..start + length]));
            start += length + 1;
        }
        self.pending.drain(..start);
        if self.pending.len() > MAX_LINE {
            return Err(Error::TooLong);
        }
        Ok(messages)
    }
}

/// Socket del compositor que atiende el socket Wayland `display`.
pub fn socket_path(display: &OsStr) -> Option<PathBuf> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty())?;
    socket_in(folder.as_ref(), display)
}

fn socket_in(folder: &Path, display: &OsStr) -> Option<PathBuf> {
    // `WAYLAND_DISPLAY` puede ser una ruta absoluta.
    let name = Path::new(display).file_name()?;
    let mut file = std::ffi::OsString::from("wlwm-");
    file.push(name);
    file.push(".sock");
    Some(folder.join(file))
}

/// Conexión bloqueante con el compositor.
pub struct Client {
    stream: UnixStream,
}

impl Client {
    /// Se conecta al compositor de `$WAYLAND_DISPLAY`.
    pub fn connect() -> io::Result<Self> {
        Self::connect_to(&std::env::var_os("WAYLAND_DISPLAY").unwrap_or_default())
    }

    /// Se conecta al compositor que atiende el socket Wayland `display`.
    pub fn connect_to(display: &OsStr) -> io::Result<Self> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "WAYLAND_DISPLAY no está definida");
        let path = socket_path(display).ok_or_else(missing)?;
        Ok(Self {
            stream: UnixStream::connect(path)?,
        })
    }

    pub fn send(&mut self, request: &Request) -> io::Result<()> {
        self.stream.write_all(&encode(request).map_err(io::Error::other)?)
    }

    /// Otra referencia a la misma conexión, para leer desde otro hilo.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            stream: self.stream.try_clone()?,
        })
    }

    /// Entrega los eventos hasta que se corta la conexión o `receive` devuelve falso.
    pub fn listen(mut self, mut receive: impl FnMut(Event) -> bool) -> io::Result<()> {
        let mut decoder = Decoder::default();
        let mut buffer = [0; 4096];
        loop {
            let count = self.stream.read(&mut buffer)?;
            if count == 0 {
                return Ok(());
            }
            for event in decoder.push(&buffer[..count]).map_err(io::Error::other)? {
                // Un evento desconocido viene de un compositor más nuevo: se saltea.
                if let Ok(event) = event
                    && !receive(event)
                {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_being_split() {
        let event = Event::Shell {
            command: Command::TaskbarItem(3),
            output: Some("eDP-1".into()),
        };
        let bytes = [encode(&event).unwrap(), encode(&event).unwrap()].concat();
        let mut decoder = Decoder::default();
        let mut received = Vec::new();
        for byte in bytes {
            received.extend(decoder.push::<Event>(&[byte]).unwrap());
        }
        let received: Vec<_> = received.into_iter().map(Result::unwrap).collect();
        assert_eq!(received, [event.clone(), event]);
    }

    #[test]
    fn a_bad_line_does_not_lose_the_next() {
        let mut bytes = b"basura\n{\"version\":9,\"message\":\"otra cosa\"}\n".to_vec();
        bytes.extend(encode(&Request::Subscribe).unwrap());
        let messages = Decoder::default().push::<Request>(&bytes).unwrap();
        assert!(matches!(messages[0], Err(Error::Invalid(_))));
        assert!(matches!(messages[1], Err(Error::Version(9))));
        assert!(matches!(messages[2], Ok(Request::Subscribe)));
    }

    #[test]
    fn endless_lines_are_cut() {
        let mut decoder = Decoder::default();
        assert!(decoder.push::<Request>(&vec![b'a'; MAX_LINE]).is_ok());
        assert!(matches!(decoder.push::<Request>(b"aa"), Err(Error::TooLong)));
    }

    #[test]
    fn the_socket_is_named_after_the_display() {
        let from = |display: &str| socket_in(Path::new("/run/user/1000"), OsStr::new(display));
        let expected = PathBuf::from("/run/user/1000/wlwm-wayland-1.sock");
        assert_eq!(from("wayland-1"), Some(expected.clone()));
        assert_eq!(from("/run/user/1000/wayland-1"), Some(expected));
        assert_eq!(from(""), None);
    }
}
