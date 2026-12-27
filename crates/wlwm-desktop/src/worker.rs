//! Todo lo que lee del disco, en un hilo aparte para no demorar el dibujo.

use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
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
    launch,
    locale::Locale,
    mime::{Defaults, Types},
};

use crate::folder::{self, File, Generic, IconRef};

const WALLPAPER: &[u8] = include_bytes!("../assets/wallpaper.svg");
const FOLDER: &[u8] = include_bytes!("../assets/folder.svg");
const FILE: &[u8] = include_bytes!("../assets/file.svg");
const APP: &[u8] = include_bytes!("../assets/app.svg");

pub enum Request {
    /// Vuelve a leer la carpeta Escritorio.
    Scan {
        folder: PathBuf,
        icon_themes: Vec<String>,
    },
    Icon {
        icon: IconRef,
        /// Lado lógico y en píxeles.
        size: u32,
        pixels: u32,
    },
    Wallpaper {
        /// Vacía: el fondo propio.
        path: PathBuf,
        fit: Fit,
        pixels: (u32, u32),
    },
    Open {
        paths: Vec<PathBuf>,
        terminal: Vec<String>,
    },
}

pub enum Response {
    Files(Vec<File>),
    Icon {
        icon: IconRef,
        pixels: u32,
        image: Image,
    },
    Wallpaper(Image),
}

/// Abre el hilo. Termina cuando se suelta el emisor.
pub fn start(dirs: Dirs, responses: Sender<Response>) -> mpsc::Sender<Request> {
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        let locale = Locale::from_env();
        let mut worker = Worker {
            types: Types::load(&dirs),
            icons: Icons::new(&dirs, &[]),
            dirs,
            locale,
        };
        while let Ok(request) = requests.recv() {
            if let Some(response) = worker.handle(request)
                && responses.send(response).is_err()
            {
                break;
            }
        }
    });
    sender
}

struct Worker {
    dirs: Dirs,
    locale: Locale,
    types: Types,
    icons: Icons,
}

impl Worker {
    fn handle(&mut self, request: Request) -> Option<Response> {
        match request {
            Request::Scan { folder, icon_themes } => {
                // Desde la última vez se pudo instalar un programa con íconos nuevos.
                self.icons = Icons::new(&self.dirs, &icon_themes);
                Some(Response::Files(folder::scan(&folder, &self.types, &self.locale)))
            }
            Request::Icon { icon, size, pixels } => {
                let image = self.icon(&icon, size, pixels)?;
                Some(Response::Icon { icon, pixels, image })
            }
            Request::Wallpaper { path, fit, pixels } => {
                wallpaper(&path, fit, pixels).map(Response::Wallpaper)
            }
            Request::Open { paths, terminal } => {
                // Se leen al abrir: así no ocupan memoria y siempre están al día.
                let apps = Apps::scan(&self.dirs, &self.locale);
                let defaults = Defaults::load(&self.dirs, "wlwm");
                for path in paths {
                    if let Err(error) = self.open(&path, &apps, &defaults, &terminal) {
                        warn!(path = %path.display(), %error, "no se pudo abrir");
                    }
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

    fn open(
        &self,
        path: &Path,
        apps: &Apps,
        defaults: &Defaults,
        terminal: &[String],
    ) -> Result<(), launch::Error> {
        let (target, mime) = match folder::trusted_entry(path, &self.locale) {
            Some(entry) => match &entry.kind {
                Kind::Application { .. } => return launch::open(&entry, &[], terminal),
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
        launch::open(app, &[target], terminal)
    }
}

fn wallpaper(path: &Path, fit: Fit, (width, height): (u32, u32)) -> Option<Image> {
    if !path.as_os_str().is_empty() {
        let fit = match fit {
            Fit::Fill => Placement::Fill,
            Fit::Contain => Placement::Contain,
            Fit::Stretch => Placement::Stretch,
            Fit::Center => Placement::Center,
        };
        match image::load(path, width, height, fit) {
            Ok(image) => return Some(image),
            Err(error) => warn!(%error, "no se pudo usar el fondo elegido; queda el de wlwm"),
        }
    }
    image::decode(WALLPAPER, width, height, Placement::Fill)
        .inspect_err(|error| warn!(%error, "no se pudo dibujar el fondo"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_images_are_valid() {
        for data in [WALLPAPER, FOLDER, FILE, APP] {
            assert!(image::decode(data, 64, 64, Placement::Fill).is_ok());
        }
        // Un fondo que no se puede leer no deja la pantalla vacía.
        assert!(wallpaper(Path::new("/no/existe.png"), Fit::Fill, (32, 18)).is_some());
    }
}
