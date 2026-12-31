//! Todo lo que lee del disco o abre programas, en un hilo aparte del que dibuja.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use tracing::{info, warn};
use wlwm_ui::{
    Image,
    image::{self, Fit},
};
use wlwm_xdg::{
    apps::Apps,
    dirs::Dirs,
    exec::Target,
    icons::{self, Icons},
    launch::{self, How},
    locale::Locale,
    matching,
    mime::{Defaults, Types},
    recent, themes,
    typed::{Typed, interpret},
};

use crate::{
    bus::notify::PICTURE,
    catalog::{Catalog, DESKTOP},
    images::{IconKey, LOGO},
    recent::Recent,
    store::{self, Store},
    view::CONTROL_PANEL,
};

const MAX_RECENT: usize = 30;
/// Más que cualquier tamaño de un tema de íconos.
const LARGEST: u32 = 4096;
const APP: &[u8] = include_bytes!("../../wlwm-desktop/assets/app.svg");

pub enum Request {
    /// Vuelve a leer las aplicaciones instaladas.
    Scan {
        icon_themes: Vec<String>,
        /// Terminal configurada, si además hay que sugerir qué anclar.
        suggest: Option<Vec<String>>,
    },
    Icon(IconKey),
    /// Vuelve a leer los archivos recientes.
    Recent,
    /// Abre algo, con el comando de la terminal y el permiso para pasar al frente.
    Start(Start, How),
    /// Pone en el escritorio un acceso directo a una aplicación.
    Shortcut(String),
    /// Lee una captura de pantalla que se acaba de guardar.
    Captured(PathBuf),
    Save(Store),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// Una aplicación, o una de sus acciones.
    App { id: String, action: Option<String> },
    /// Una carpeta o un archivo, con su programa.
    Path(PathBuf),
    /// Lo que se escribió en Ejecutar.
    Typed(String),
}

pub enum Response {
    /// Aplicaciones, y las que conviene anclar si se pidió.
    Catalog(Catalog, Vec<String>),
    Icon(IconKey, Image),
    Recent(Vec<Recent>),
    /// Lo que se escribió en Ejecutar, y si se pudo abrir.
    Ran(String, bool),
    /// No se pudo abrir una aplicación o un archivo, por su nombre.
    NotOpened(String),
    /// No se pudo crear un archivo, por su nombre.
    FileFailed(String),
    /// Una captura de pantalla, en chico.
    Captured(PathBuf, Image),
}

pub struct Worker {
    requests: mpsc::Sender<Request>,
}

impl Worker {
    pub fn ask(&self, request: Request) {
        if self.requests.send(request).is_err() {
            tracing::error!("el hilo que lee archivos terminó");
        }
    }
}

pub fn start(dirs: Dirs, store: Option<PathBuf>, responses: Sender<Response>) -> Worker {
    let (requests, receiver) = mpsc::channel();
    thread::spawn(move || {
        let locale = Locale::from_env();
        let mut reader = Reader {
            catalog: Catalog::default(),
            icons: Icons::new(&dirs, &[]),
            icon_theme: None,
            types: None,
            dirs,
            locale,
            store,
        };
        while let Ok(request) = receiver.recv() {
            if let Some(response) = reader.handle(request)
                && responses.send(response).is_err()
            {
                break;
            }
        }
    });
    Worker { requests }
}

struct Reader {
    dirs: Dirs,
    locale: Locale,
    catalog: Catalog,
    icons: Icons,
    /// Tema de íconos activo.
    icon_theme: Option<String>,
    /// Se leen la primera vez que hay que abrir un archivo.
    types: Option<Types>,
    store: Option<PathBuf>,
}

impl Reader {
    fn handle(&mut self, request: Request) -> Option<Response> {
        match request {
            Request::Scan { icon_themes, suggest } => {
                self.icons = Icons::new(&self.dirs, &icon_themes);
                self.icon_theme = themes::main_icons(&self.dirs, &icon_themes).map(str::to_owned);
                self.catalog = Catalog::new(Apps::scan(&self.dirs, &self.locale));
                let suggested = suggest.map_or_else(Vec::new, |terminal| self.suggested(&terminal));
                return Some(Response::Catalog(self.catalog.clone(), suggested));
            }
            Request::Icon(key) => {
                let image = self.icon(&key)?;
                return Some(Response::Icon(key, image));
            }
            Request::Recent => return Some(Response::Recent(self.recent())),
            Request::Start(Start::App { id, action }, how) => {
                let entry = self.catalog.apps.get(&id)?;
                let action = action.and_then(|id| entry.actions.iter().find(|action| action.id == id));
                info!(id, action = action.map(|action| action.id.as_str()), "abriendo");
                let result = match action {
                    Some(action) => launch::open_action(entry, action, &how),
                    None => launch::open(entry, &[], &how),
                };
                if let Err(error) = result {
                    warn!(id, %error, "no se pudo abrir");
                    return Some(Response::NotOpened(entry.name.clone()));
                }
            }
            Request::Start(Start::Path(path), how) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let name = name.to_string_lossy().into_owned();
                if let Err(error) = self.open(Target::File(path), &how) {
                    warn!(%error, "no se pudo abrir");
                    return Some(Response::NotOpened(name));
                }
            }
            Request::Start(Start::Typed(text), how) => {
                let result = self.run(&text, &how);
                if let Err(error) = &result {
                    warn!(text, %error, "no se pudo ejecutar");
                }
                return Some(Response::Ran(text, result.is_ok()));
            }
            Request::Shortcut(id) => {
                let entry = self.catalog.apps.get(&id)?;
                // Sin carpeta de escritorio no hay dónde dejarlo.
                let added = self.dirs.desktop().ok_or_else(|| io::ErrorKind::NotFound.into());
                if let Err(error) = added.and_then(|folder| add_shortcut(&entry.file, &folder, &id)) {
                    warn!(id, %error, "no se pudo crear el acceso directo");
                    return Some(Response::FileFailed(entry.name.clone()));
                }
            }
            Request::Captured(path) => match image::load(&path, PICTURE, PICTURE, Fit::Fill) {
                Ok(image) => return Some(Response::Captured(path, image)),
                Err(error) => warn!(path = %path.display(), %error, "no se pudo leer la captura"),
            },
            Request::Save(store) => {
                if let Some(path) = &self.store
                    && let Err(error) = store::save(path, &store)
                {
                    warn!(path = %path.display(), %error, "no se pudieron guardar los anclados");
                }
            }
        }
        None
    }

    fn recent(&mut self) -> Vec<Recent> {
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let icons = &mut self.icons;
        recent::load(&self.dirs, MAX_RECENT)
            .into_iter()
            .map(|file| {
                let names = types.icon_names(&file.mime);
                let known = names.iter().find(|name| icons.find(name, 32, 1).is_some());
                Recent {
                    icon: known.or(names.first()).cloned().unwrap_or_default(),
                    path: file.path,
                    used: file.used,
                }
            })
            .collect()
    }

    fn icon(&mut self, key: &IconKey) -> Option<Image> {
        let scale = key.pixels.div_ceil(key.size.max(1)).max(1);
        if key.name == LOGO {
            let theme = self.icon_theme.as_ref()?;
            // El más grande, que es el dibujo completo: hay temas con los chicos blancos, que no se
            // ven sobre una barra clara.
            let path = icons::own_png(&self.dirs, theme, "start-here", LARGEST)?;
            return image::load(&path, key.pixels, key.pixels, Fit::Contain)
                .inspect_err(|error| warn!(path = %path.display(), %error, "no se pudo leer el logotipo"))
                .ok();
        }
        let own = key.folder.as_ref().and_then(|folder| {
            let folder = Path::new(folder);
            // Una ruta en el nombre podría salir de la carpeta.
            let named = folder.is_absolute() && !key.name.contains('/');
            named.then(|| icons::find_in(folder, &key.name, key.size, scale))?
        });
        let path = if key.name.starts_with('/') {
            Some(PathBuf::from(&key.name))
        } else {
            own.or_else(|| self.icons.find(&key.name, key.size, scale))
        };
        if let Some(path) = path {
            match image::load(&path, key.pixels, key.pixels, Fit::Contain) {
                Ok(image) => return Some(key.tint.map_or(image.clone(), |color| image.tinted(color))),
                Err(error) => warn!(path = %path.display(), %error, "no se pudo leer un ícono"),
            }
        }
        image::decode(APP, key.pixels, key.pixels, Fit::Contain).ok()
    }

    /// Archivos, navegador, terminal y panel de control, los que haya.
    fn suggested(&mut self, terminal: &[String]) -> Vec<String> {
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let defaults = Defaults::load(&self.dirs, DESKTOP);
        let mut suggested: Vec<String> = ["inode/directory", "x-scheme-handler/https"]
            .iter()
            .filter_map(|mime| defaults.app_for(mime, types, &self.catalog.apps))
            .collect();
        suggested.extend(
            terminal
                .first()
                .and_then(|name| matching::find(name, &self.catalog.apps)),
        );
        suggested.push(CONTROL_PANEL.into());
        let mut seen = Vec::new();
        suggested.retain(|id| {
            let new = !seen.contains(id) && self.catalog.shown().any(|(shown, _)| shown == id);
            seen.push(id.clone());
            new
        });
        suggested
    }

    fn open(&mut self, target: Target, how: &How) -> Result<(), launch::Error> {
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let mime = match &target {
            Target::File(path) => types.of(path),
            Target::Uri(uri) => {
                let scheme = uri.split(':').next().unwrap_or_default().to_lowercase();
                format!("x-scheme-handler/{scheme}")
            }
        };
        let app = Defaults::load(&self.dirs, DESKTOP).app_for(&mime, types, &self.catalog.apps);
        match app.and_then(|id| self.catalog.apps.get(&id)) {
            Some(app) => launch::open(app, &[target], how),
            None => Err(launch::Error::NoApp(mime)),
        }
    }

    fn run(&mut self, text: &str, how: &How) -> Result<(), launch::Error> {
        match interpret(text, &self.dirs.home) {
            Some(Typed::Target(target)) => self.open(target, how),
            Some(Typed::Command(command)) => launch::spawn(&command, None, how.token.as_deref()),
            None => Err(launch::Error::NoApp(text.to_owned())),
        }
    }
}

/// Deja en `folder` una copia de la entrada `file`, con el nombre `id` y ejecutable, que es lo que pide
/// el escritorio para abrirla como programa. Si ya hay un archivo con ese nombre, no lo pisa.
fn add_shortcut(file: &Path, folder: &Path, id: &str) -> io::Result<()> {
    let contents = fs::read(file)?;
    fs::create_dir_all(folder)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o755);
    match options.open(folder.join(id)) {
        Ok(mut shortcut) => shortcut.write_all(&contents),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn shortcuts_are_executable_and_never_overwrite() {
        let scratch = tempfile::tempdir().unwrap();
        let entry = scratch.path().join("editor.desktop");
        fs::write(&entry, "[Desktop Entry]\nType=Application\n").unwrap();
        // La carpeta todavía no existe.
        let folder = scratch.path().join("Escritorio");
        let shortcut = folder.join("kde-editor.desktop");

        add_shortcut(&entry, &folder, "kde-editor.desktop").unwrap();
        assert_eq!(fs::read(&shortcut).unwrap(), fs::read(&entry).unwrap());
        assert_ne!(fs::metadata(&shortcut).unwrap().permissions().mode() & 0o100, 0);

        fs::write(&shortcut, "cambiado").unwrap();
        add_shortcut(&entry, &folder, "kde-editor.desktop").unwrap();
        assert_eq!(fs::read_to_string(&shortcut).unwrap(), "cambiado");
    }
}
