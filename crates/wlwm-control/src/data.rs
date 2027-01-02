//! Lo que muestran los applets y no está en la configuración. Lo juntan otros hilos.

use std::{ffi::OsString, path::PathBuf, sync::Arc};

use jiff::tz::TimeZone;
use wlwm_ipc::{Output, Render, TrayIcon};
use wlwm_system::{account::Account, audio::Audio, battery::Battery, clock::Clock, network::Network};
use wlwm_theme::{Color, Installed, Skin};
use wlwm_ui::Image;
use wlwm_xdg::{
    shortcut::{self, Shortcut},
    themes::Theme,
};

use crate::{
    catalog::{Catalog, Inventory},
    packages::{Problem, Progress},
};

/// Algo que se pidió.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Found<T> {
    #[default]
    Unasked,
    Waiting,
    /// El servicio no está o no contestó a tiempo.
    Missing,
    Ready(T),
}

impl<T> Found<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    pub fn from_option(value: Option<T>) -> Self {
        value.map_or(Self::Missing, Self::Ready)
    }
}

/// Lo que se pide la primera vez que hace falta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Need {
    Audio,
    Network,
    Battery,
    Clock,
    Account,
    Outputs,
    Render,
    Tray,
    Skins,
    Programs,
    Inventory,
    Catalog,
    Wallpapers,
    Layouts,
    Machine,
    Startup,
    Zones,
    Trash,
    Units,
}

/// Un programa instalado.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    /// Aparece en el menú inicio.
    pub shown: bool,
    pub roles: Vec<Role>,
    /// Comando que abre algo adentro, si es una terminal.
    pub terminal: Vec<String>,
}

/// Para qué se puede elegir un programa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Browser,
    Mail,
    Files,
    Text,
    Pictures,
    Music,
    Video,
    Terminal,
}

impl Role {
    pub const ALL: [Self; 8] = [
        Self::Browser,
        Self::Mail,
        Self::Files,
        Self::Terminal,
        Self::Text,
        Self::Pictures,
        Self::Music,
        Self::Video,
    ];

    /// Tipos que le tocan. El primero es el que dice cuál está elegido.
    pub fn mimes(self) -> &'static [&'static str] {
        match self {
            Self::Browser => &[
                "x-scheme-handler/https",
                "x-scheme-handler/http",
                "text/html",
                "application/xhtml+xml",
            ],
            Self::Mail => &["x-scheme-handler/mailto"],
            Self::Files => &["inode/directory"],
            Self::Text => &["text/plain"],
            Self::Pictures => &[
                "image/jpeg",
                "image/png",
                "image/gif",
                "image/webp",
                "image/bmp",
                "image/tiff",
            ],
            Self::Music => &[
                "audio/mpeg",
                "audio/flac",
                "audio/ogg",
                "audio/x-vorbis+ogg",
                "audio/x-wav",
                "audio/mp4",
            ],
            Self::Video => &[
                "video/mp4",
                "video/x-matroska",
                "video/webm",
                "video/quicktime",
                "video/x-msvideo",
                "video/mpeg",
            ],
            Self::Terminal => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Programs {
    pub list: Vec<Program>,
    /// El elegido para cada cosa, por su id.
    pub chosen: Vec<(Role, String)>,
    /// Gestor de software instalado.
    pub store: Option<String>,
}

impl Programs {
    pub fn chosen(&self, role: Role) -> Option<&str> {
        let found = self.chosen.iter().find(|(other, _)| *other == role);
        found.map(|(_, id)| id.as_str())
    }
}

/// En qué está el cambio de paquetes que se pidió. Hay uno por vez.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Work {
    #[default]
    Idle,
    /// Averiguando qué cambiaría.
    Checking,
    /// Lleva si es para quitar.
    Changing(bool, Progress),
    /// Ya cambió, y se vuelve a leer lo que hay.
    Reading,
}

/// En qué está la lista de los repositorios.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Refresh {
    #[default]
    Idle,
    Running,
    /// No se pudo traer.
    Failed(Problem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Startup {
    pub id: OsString,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub enabled: bool,
}

/// Una distribución de teclado de xkb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub layout: String,
    pub variant: String,
    pub name: String,
}

/// Una zona horaria.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// Nombre de la base de zonas.
    pub id: String,
    /// Con su diferencia con Greenwich adelante.
    pub name: String,
    pub zone: TimeZone,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Machine {
    pub system: String,
    pub version: String,
    pub kernel: String,
    pub host: String,
    pub processor: String,
    pub cores: usize,
    /// En kibibytes.
    pub memory: u64,
    pub graphics: Vec<String>,
}

/// Contenido de una carpeta, para elegir un archivo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Folder {
    pub path: PathBuf,
    pub folders: Vec<String>,
    pub files: Vec<String>,
}

#[derive(Default)]
pub struct Data {
    pub audio: Found<Audio>,
    pub network: Found<Network>,
    pub battery: Found<Battery>,
    pub clock: Found<Clock>,
    pub account: Found<Account>,
    pub outputs: Found<Vec<Output>>,
    /// Quién dibuja la pantalla.
    pub render: Found<Render>,
    pub tray: Found<Vec<TrayIcon>>,
    /// Con su aspecto, para la vista previa.
    pub skins: Found<Vec<(Installed, Skin)>>,
    pub themes: Found<Themes>,
    /// Íconos de muestra: de qué temas, y los que se encontraron.
    pub samples: Option<(Vec<String>, Vec<Option<Image>>)>,
    /// Skins de las que se está descargando el tema de íconos.
    pub fetching: Vec<String>,
    pub programs: Found<Programs>,
    pub inventory: Found<Arc<Inventory>>,
    /// Lo que hay en los repositorios.
    pub catalog: Found<Arc<Catalog>>,
    pub refresh: Refresh,
    pub work: Work,
    pub wallpapers: Found<Vec<PathBuf>>,
    pub layouts: Found<Vec<Layout>>,
    pub machine: Found<Machine>,
    pub startup: Found<Vec<Startup>>,
    pub trash: Found<Vec<wlwm_xdg::trash::Item>>,
    pub zones: Found<Vec<Zone>>,
    /// Las unidades de systemd.
    pub units: crate::units::State,
    /// Carpeta de imágenes del usuario.
    pub pictures: PathBuf,
    pub folder: Found<Folder>,
    /// El acceso directo que se va a editar.
    pub read_shortcut: Option<Result<Shortcut, shortcut::Problem>>,
    /// Cómo salió el último cambio de un acceso directo que se pidió.
    pub shortcut: Option<Result<(), shortcut::Problem>>,
    /// Última vista previa de una imagen: cuál es y cómo quedó.
    pub preview: Option<(Preview, Option<Image>)>,
}

impl Data {
    /// El nombre de una skin, o su id si no se leyó.
    pub fn skin_name<'a>(&'a self, id: &'a str) -> &'a str {
        let skins = self.skins.ready().map_or(&[][..], Vec::as_slice);
        let found = skins.iter().find(|(installed, _)| installed.id == id);
        found.map_or(id, |(installed, _)| &installed.name)
    }
}

/// Temas instalados.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Themes {
    pub icons: Vec<Theme>,
    /// Con sus colores, si se pudieron leer.
    pub gtk: Vec<(Theme, Option<Palette>)>,
}

/// Colores principales de un tema de GTK.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Color,
    pub text: Color,
    pub field: Color,
    pub selection: Color,
}

/// Una imagen acomodada en un tamaño.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    /// Vacía: el fondo por defecto de `skin`.
    pub path: PathBuf,
    pub skin: String,
    pub fit: wlwm_config::Fit,
    pub pixels: (u32, u32),
}
