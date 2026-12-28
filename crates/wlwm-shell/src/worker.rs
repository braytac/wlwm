//! Todo lo que lee del disco o abre programas, en un hilo aparte del que dibuja.

use std::{
    ffi::OsString,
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
    exec::{Context, Exec, Target},
    icons::{self, Icons},
    launch::{self, How},
    locale::Locale,
    matching,
    mime::{Defaults, Types},
    recent,
};

use crate::{
    catalog::{Catalog, DESKTOP},
    images::IconKey,
    recent::Recent,
    store::{self, Store},
};

const MAX_RECENT: usize = 30;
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
    /// Se leen la primera vez que hay que abrir un archivo.
    types: Option<Types>,
    store: Option<PathBuf>,
}

impl Reader {
    fn handle(&mut self, request: Request) -> Option<Response> {
        match request {
            Request::Scan { icon_themes, suggest } => {
                self.icons = Icons::new(&self.dirs, &icon_themes);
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

    /// Archivos, navegador y terminal, los que haya.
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

#[derive(Debug, PartialEq)]
enum Typed {
    Target(Target),
    Command(Vec<OsString>),
}

/// Qué quiso abrir quien escribió `text`: un archivo, una dirección o un comando.
fn interpret(text: &str, home: &Path) -> Option<Typed> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    };
    let program = || launch::is_installed(&path.to_string_lossy());
    if path.is_absolute() && path.exists() && (path.is_dir() || !program()) {
        return Some(Typed::Target(Target::File(path)));
    }
    let scheme = text.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric)) {
        return Some(Typed::Target(Target::Uri(text.to_owned())));
    }
    if text.starts_with("www.") {
        return Some(Typed::Target(Target::Uri(format!("https://{text}"))));
    }
    // Las comillas funcionan como en un `.desktop`, y `%` no es especial.
    let exec = Exec::parse(&text.replace('%', "%%")).ok()?;
    let mut command = exec.commands(Context::default()).pop()?;
    if let Some(rest) = command.first()?.to_str()?.strip_prefix("~/") {
        command[0] = home.join(rest).into();
    }
    Some(Typed::Command(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("nota.txt"), "").unwrap();
        let typed = |text: &str| interpret(text, home.path());
        let command = |parts: &[&str]| Some(Typed::Command(parts.iter().map(OsString::from).collect()));
        assert_eq!(
            typed("foot -T \"dos palabras\""),
            command(&["foot", "-T", "dos palabras"])
        );
        assert_eq!(typed(" date +%H "), command(&["date", "+%H"]));
        assert_eq!(typed("/bin/sh"), command(&["/bin/sh"]));
        assert_eq!(
            typed("~/nota.txt"),
            Some(Typed::Target(Target::File(home.path().join("nota.txt"))))
        );
        assert_eq!(typed("~"), Some(Typed::Target(Target::File(home.path().into()))));
        assert_eq!(typed("/tmp"), Some(Typed::Target(Target::File("/tmp".into()))));
        assert_eq!(
            typed("www.debian.org"),
            Some(Typed::Target(Target::Uri("https://www.debian.org".into())))
        );
        assert_eq!(
            typed("https://a.b/%20"),
            Some(Typed::Target(Target::Uri("https://a.b/%20".into())))
        );
        // Nada de esto llega a una shell.
        assert_eq!(typed("echo $(id); ls"), command(&["echo", "$(id);", "ls"]));
        assert_eq!(typed("\"sin cerrar"), None);
        assert_eq!(typed("  "), None);
    }
}
