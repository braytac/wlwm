//! Todo lo que lee del disco, en un hilo aparte para no demorar el dibujo.

use std::{
    ffi::OsString,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use smithay_client_toolkit::{data_device_manager::ReadPipe, reexports::calloop::channel::Sender};
use tracing::{info, warn};
use wlwm_config::Fit;
use wlwm_ui::{
    Image,
    image::{self, Fit as Placement},
};
use wlwm_xdg::{
    apps::Apps,
    dirs::Dirs,
    entry::Kind,
    exec::Target,
    icons::Icons,
    launch::{self, How},
    locale::Locale,
    mime::{Defaults, Types},
    recent::local_path,
    trash,
};

use crate::{
    download,
    files::{self, Clip},
    folder::{self, File, Generic, IconRef, System},
};

const FOLDER: &[u8] = include_bytes!("../assets/folder.svg");
const FILE: &[u8] = include_bytes!("../assets/file.svg");
const APP: &[u8] = include_bytes!("../assets/app.svg");

/// Panel de control de wlwm.
pub const CONTROL: &str = "wlwm-control";

pub enum Request {
    /// Vuelve a leer la carpeta Escritorio.
    Scan {
        /// `None` si no hay carpeta Escritorio.
        folder: Option<PathBuf>,
        /// Íconos del sistema que se piden, con su nombre.
        system: Vec<(System, String)>,
        icon_themes: Vec<String>,
    },
    Icon {
        icon: IconRef,
        /// Lado lógico y en píxeles.
        size: u32,
        pixels: u32,
    },
    Open {
        paths: Vec<PathBuf>,
        how: How,
    },
    /// Abre la terminal en una carpeta.
    Terminal {
        folder: PathBuf,
        how: How,
    },
    /// Abre un applet del panel de control.
    Control {
        applet: &'static str,
        /// El archivo que recibe.
        file: Option<PathBuf>,
        how: How,
    },
    /// Crea una carpeta que se llama así, o con un número si ya existe.
    NewFolder {
        folder: PathBuf,
        name: String,
    },
}

/// Lo que cambia archivos. Va en su hilo: copiar puede tardar mucho.
pub enum Operation {
    /// Lo que entregue `pipe`, en formato `mime`, se pega en `folder`.
    Paste {
        folder: PathBuf,
        mime: &'static str,
        pipe: ReadPipe,
    },
    Rename {
        path: PathBuf,
        name: String,
    },
    Trash(Vec<PathBuf>),
}

/// Lo más que se lee del portapapeles.
const MAX_CLIP: u64 = 4 * 1024 * 1024;

/// Pedido de un fondo.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    /// Vacía: el fondo propio.
    pub path: PathBuf,
    pub fit: Fit,
    pub pixels: (u32, u32),
}

/// Hilos que atienden los pedidos. Terminan cuando se suelta.
pub struct Worker {
    pub files: mpsc::Sender<Request>,
    pub operations: mpsc::Sender<Operation>,
    pub wallpapers: mpsc::Sender<Drawing>,
    /// Fondos por defecto que faltan.
    pub downloads: mpsc::Sender<wlwm_theme::Wallpaper>,
}

pub enum Response {
    Files(Vec<File>),
    Icon {
        icon: IconRef,
        pixels: u32,
        image: Image,
    },
    Wallpaper(Image),
    /// Se descargó el fondo por defecto.
    Downloaded,
    Renamed {
        from: PathBuf,
        to: PathBuf,
    },
}

fn operate(operation: Operation, data: Option<&Path>, responses: &Sender<Response>) {
    let failed = |path: &Path, error: &io::Error| {
        warn!(path = %path.display(), %error, "no se pudo cambiar el archivo");
        not_changed(&path.file_name().unwrap_or_default().to_string_lossy());
    };
    match operation {
        Operation::Paste { folder, mime, pipe } => {
            let mut text = String::new();
            if let Err(error) = pipe.take(MAX_CLIP).read_to_string(&mut text) {
                warn!(%error, "no se pudo leer el portapapeles");
                return;
            }
            for (path, error) in files::paste(&folder, &Clip::parse(mime, &text)) {
                failed(&path, &error);
            }
        }
        Operation::Rename { path, name } => match files::rename(&path, &name) {
            // Solo falla si el programa está cerrando.
            Ok(to) => drop(responses.send(Response::Renamed { from: path, to })),
            Err(error) => failed(&path, &error),
        },
        Operation::Trash(paths) => {
            let now = jiff::ZonedDateTime::now()
                .strftime("%Y-%m-%dT%H:%M:%S")
                .to_string();
            for path in paths {
                let trashed = match data {
                    Some(data) => trash::put(&path, data, &now),
                    None => Err(io::Error::other("no hay dónde poner la papelera")),
                };
                if let Err(error) = trashed {
                    failed(&path, &error);
                }
            }
        }
    }
}

pub fn start(dirs: Dirs, responses: Sender<Response>) -> Worker {
    let (operations, requests) = mpsc::channel();
    let data = dirs.data.first().cloned();
    let sender = responses.clone();
    thread::spawn(move || {
        while let Ok(operation) = requests.recv() {
            operate(operation, data.as_deref(), &sender);
        }
    });
    let (files, requests) = mpsc::channel();
    let sender = responses.clone();
    thread::spawn(move || {
        let locale = Locale::from_env();
        let mut reader = Reader {
            types: Types::load(&dirs),
            icons: Icons::new(&dirs, &[]),
            dirs,
            locale,
        };
        while let Ok(request) = requests.recv() {
            if let Some(response) = reader.handle(request)
                && sender.send(response).is_err()
            {
                break;
            }
        }
    });
    // Un fondo grande tarda, y mientras tanto los íconos tienen que responder.
    let (wallpapers, requests) = mpsc::channel();
    let sender = responses.clone();
    let downloads = download::start(move || {
        // Solo falla si el programa está cerrando.
        let _ = sender.send(Response::Downloaded);
    });
    thread::spawn(move || {
        while let Ok(first) = requests.recv() {
            let mut pending = vec![first];
            pending.extend(requests.try_iter());
            for request in newest(pending) {
                if let Some(image) = draw_wallpaper(&request)
                    && responses.send(Response::Wallpaper(image)).is_err()
                {
                    return;
                }
            }
        }
    });
    Worker {
        operations,
        files,
        wallpapers,
        downloads,
    }
}

/// Le pide a la barra que avise que algo no se pudo abrir.
fn not_opened(name: &str) {
    let request = wlwm_ipc::Request::NotOpened(name.to_owned());
    let sent = wlwm_ipc::Client::connect().and_then(|mut client| client.send(&request));
    if let Err(error) = sent {
        warn!(%error, "no se pudo avisar en pantalla");
    }
}

/// Lo mismo, con un archivo que no se pudo cambiar.
fn not_changed(name: &str) {
    let request = wlwm_ipc::Request::FileFailed(name.to_owned());
    let sent = wlwm_ipc::Client::connect().and_then(|mut client| client.send(&request));
    if let Err(error) = sent {
        warn!(%error, "no se pudo avisar en pantalla");
    }
}

/// Deja el último pedido de cada tamaño: los anteriores ya no se van a ver.
fn newest(requests: Vec<Drawing>) -> Vec<Drawing> {
    let mut kept: Vec<Drawing> = Vec::new();
    for request in requests {
        kept.retain(|other| other.pixels != request.pixels);
        kept.push(request);
    }
    kept
}

struct Reader {
    dirs: Dirs,
    locale: Locale,
    types: Types,
    icons: Icons,
}

impl Reader {
    fn handle(&mut self, request: Request) -> Option<Response> {
        match request {
            Request::Scan {
                folder,
                system,
                icon_themes,
            } => {
                // Desde la última vez se pudo instalar un programa con íconos nuevos.
                self.icons = Icons::new(&self.dirs, &icon_themes);
                let full = self.dirs.data.first().is_some_and(|data| !trash::is_empty(data));
                let mut files: Vec<_> = system
                    .into_iter()
                    .map(|(system, label)| system.file(label, full))
                    .collect();
                if let Some(folder) = folder {
                    files.extend(folder::scan(&folder, &self.types, &self.locale));
                }
                Some(Response::Files(files))
            }
            Request::Icon { icon, size, pixels } => {
                let image = self.icon(&icon, size, pixels)?;
                Some(Response::Icon { icon, pixels, image })
            }
            Request::Open { paths, how } => {
                // Se leen al abrir: así no ocupan memoria y siempre están al día.
                let apps = Apps::scan(&self.dirs, &self.locale);
                let defaults = Defaults::load(&self.dirs, "wlwm");
                for path in paths {
                    let path = match System::of(&path) {
                        Some(System::Home) => self.dirs.home.clone(),
                        // Los equipos y discos solo los muestra pcmanfm; sin él, la raíz.
                        Some(System::Computer) if launch::is_installed("pcmanfm") => {
                            computer(&how);
                            continue;
                        }
                        Some(System::Computer) => "/".into(),
                        Some(System::Trash) => {
                            control(Some("trash"), None, &how);
                            continue;
                        }
                        Some(System::ControlPanel) => {
                            control(None, None, &how);
                            continue;
                        }
                        None => path,
                    };
                    if let Err(error) = self.open(&path, &apps, &defaults, &how) {
                        warn!(path = %path.display(), %error, "no se pudo abrir");
                        not_opened(&path.file_name().unwrap_or_default().to_string_lossy());
                    }
                }
                None
            }
            Request::Terminal { folder, how } => {
                let program = how.terminal.first().map(OsString::from);
                let command: Vec<_> = program.into_iter().collect();
                if let Err(error) = launch::spawn(&command, Some(&folder), how.token.as_deref()) {
                    warn!(%error, "no se pudo abrir la terminal");
                    not_opened(&how.terminal.join(" "));
                }
                None
            }
            Request::Control { applet, file, how } => {
                control(Some(applet), file.as_deref(), &how);
                None
            }
            Request::NewFolder { folder, name } => {
                if let Err(error) = new_folder(&folder, &name) {
                    warn!(folder = %folder.display(), %error, "no se pudo crear la carpeta");
                }
                None
            }
        }
    }

    fn icon(&mut self, icon: &IconRef, size: u32, pixels: u32) -> Option<Image> {
        let scale = pixels.div_ceil(size.max(1)).max(1);
        if let Some(path) = self.icons.find_any(&icon.names, size, scale) {
            match image::load(&path, pixels, pixels, Placement::Contain) {
                Ok(image) => return Some(image),
                Err(error) => warn!(path = %path.display(), %error, "no se pudo leer un ícono"),
            }
        }
        let own = match icon.generic {
            Generic::Folder => FOLDER,
            Generic::File => FILE,
            Generic::App => APP,
        };
        image::decode(own, pixels, pixels, Placement::Contain).ok()
    }

    fn open(&self, path: &Path, apps: &Apps, defaults: &Defaults, how: &How) -> Result<(), launch::Error> {
        let (target, mime) = match folder::shortcut_entry(path, &self.locale) {
            Some(entry) => match &entry.kind {
                Kind::Application { .. } => return launch::open(&entry, &[], how),
                Kind::Link { url } if let Some(path) = local_path(url) => {
                    let mime = self.types.of(&path);
                    (Target::File(path), mime)
                }
                Kind::Link { url } => {
                    let scheme = url.split(':').next().unwrap_or_default().to_lowercase();
                    (Target::Uri(url.clone()), format!("x-scheme-handler/{scheme}"))
                }
            },
            None => (Target::File(path.to_owned()), self.types.of(path)),
        };
        let app = defaults
            .app_for(&mime, &self.types, apps)
            .and_then(|id| Some((apps.get(&id)?, id)));
        let Some((app, id)) = app else {
            return Err(launch::Error::NoApp(mime));
        };
        info!(path = %path.display(), mime, app = id, "abriendo");
        launch::open(app, &[target], how)
    }
}

/// Abre pcmanfm en «Mi PC».
fn computer(how: &How) {
    let command = ["pcmanfm", "computer:///"].map(OsString::from);
    if let Err(error) = launch::spawn(&command, None, how.token.as_deref()) {
        warn!(%error, "no se pudo abrir pcmanfm");
        not_opened("pcmanfm");
    }
}

/// Abre el panel de control, o una parte de él.
fn control(part: Option<&str>, file: Option<&Path>, how: &How) {
    let command: Vec<_> = [Some(CONTROL), part]
        .into_iter()
        .flatten()
        .map(OsString::from)
        .chain(file.map(OsString::from))
        .collect();
    if let Err(error) = launch::spawn(&command, None, how.token.as_deref()) {
        warn!(%error, "no se pudo abrir el panel de control");
        not_opened(CONTROL);
    }
}

fn new_folder(folder: &Path, name: &str) -> io::Result<()> {
    for number in 1..1000 {
        let path = match number {
            1 => folder.join(name),
            number => folder.join(format!("{name} ({number})")),
        };
        match fs::create_dir(path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return result,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn draw_wallpaper(request: &Drawing) -> Option<Image> {
    let fit = match request.fit {
        Fit::Fill => Placement::Fill,
        Fit::Contain => Placement::Contain,
        Fit::Stretch => Placement::Stretch,
        Fit::Center => Placement::Center,
    };
    image::wallpaper(&request.path, request.pixels, fit, |error| {
        warn!(%error, "no se pudo usar el fondo elegido; queda el de wlwm");
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(path: &str, side: u32) -> Drawing {
        Drawing {
            path: path.into(),
            fit: Fit::Fill,
            pixels: (side, side),
        }
    }

    #[test]
    fn only_the_last_wallpaper_of_each_size_is_drawn() {
        let all = vec![request("/a", 1), request("/a", 2), request("/b", 1)];
        assert_eq!(newest(all), [request("/a", 2), request("/b", 1)]);
    }

    #[test]
    fn new_folders_do_not_repeat_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Nueva"), "").unwrap();
        for _ in 0..2 {
            new_folder(dir.path(), "Nueva").unwrap();
        }
        assert!(dir.path().join("Nueva").is_file());
        assert!(dir.path().join("Nueva (3)").is_dir());
        assert!(new_folder(&dir.path().join("no-existe"), "Nueva").is_err());
    }

    #[test]
    fn own_images_are_valid() {
        for data in [FOLDER, FILE, APP] {
            assert!(image::decode(data, 64, 64, Placement::Fill).is_ok());
        }
        // Un fondo que no se puede leer no deja la pantalla vacía.
        assert!(draw_wallpaper(&request("/no/existe.png", 32)).is_some());
    }
}
