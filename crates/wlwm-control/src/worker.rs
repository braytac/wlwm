//! Todo lo que lee o escribe archivos y abre programas, en un hilo aparte del que dibuja.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File},
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

use jiff::{Timestamp, tz};
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use tracing::{info, warn};
use wlwm_config::{Config, Fit};
use wlwm_theme::{Color, Installed, Look, Skin, Wallpaper};
use wlwm_ui::{Image, image};
use wlwm_xdg::{
    apps::Apps,
    autostart,
    dirs::Dirs,
    entry::{Entry, Kind},
    exec::{Context, Target},
    icons::Icons,
    launch::{self, How},
    locale::Locale,
    matching,
    mime::{Defaults, Types},
    recent,
    shortcut::{self, Place, Problem, Shortcut},
    themes, trash,
    typed::{Typed, interpret},
};

use crate::{
    catalog::{self, Catalog, Inventory},
    data::{Folder, Layout, Machine, Palette, Preview, Program, Programs, Role, Startup, Themes, Zone},
    icons::Wanted,
    packages::{self, Manager, Plan, Progress},
};

/// Nombre de este escritorio en los archivos del estándar.
pub const DESKTOP: &str = "wlwm";
/// De mayor a menor preferencia: un tema de XP si está instalado, y si no, los que usan las skins.
const ICON_THEMES: [&str; 8] = [
    "Windows XP",
    "Windows-XP",
    "WinXP",
    "wlwm-win10",
    "Windows-10-Icons",
    "Win11",
    "Adwaita",
    "gnome",
];
/// Gestores de software, en orden.
const STORES: [&str; 9] = [
    "org.gnome.Software.desktop",
    "org.kde.discover.desktop",
    "snap-store_ubuntu-software.desktop",
    "snap-store_snap-store.desktop",
    "mintinstall.desktop",
    "pamac-manager.desktop",
    "octopi.desktop",
    "synaptic.desktop",
    "bauh.desktop",
];
/// El que se ve si no se eligió ninguno.
const OWN_WALLPAPER: &[u8] = include_bytes!("../../wlwm-ui/assets/wallpaper.svg");
/// Cuántas veces más grande que su vista previa es una pantalla común.
const SCREENFUL: u32 = 5;
const MAX_WALLPAPERS: usize = 300;
const MAX_FILES: usize = 5000;
/// Tamaño máximo de una hoja de estilos de GTK. Las de los temas grandes pasan de 200 KB.
const MAX_STYLE: u64 = 4 << 20;

/// Algo que se hace con la papelera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrashChange {
    Restore(OsString),
    Delete(OsString),
    Empty,
}

/// Qué se muestra de una carpeta, además de las que tiene adentro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    Pictures,
    Everything,
    Folders,
}

/// Algo que se hace con un acceso directo del escritorio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutChange {
    /// Agrega el de un programa instalado, por su id.
    Add(String),
    Create(Shortcut),
    /// Cambia el de esta ruta: cómo era y cómo queda.
    Edit(PathBuf, Box<(Shortcut, Shortcut)>),
}

pub enum Request {
    /// Hace el cambio, si hay uno, y vuelve a leer la papelera.
    Trash(Option<TrashChange>),
    Save {
        path: PathBuf,
        old: Box<Config>,
        new: Box<Config>,
    },
    Icon(Wanted),
    Preview(Preview),
    Skins(Look),
    Themes,
    /// Íconos de muestra de estos temas, en orden de preferencia.
    Samples(Vec<String>),
    /// Descarga el tema de íconos de una skin, con este aspecto, si no está instalado.
    FetchIcons(String, Look),
    Programs,
    /// Lee los paquetes instalados y de cuál es cada programa.
    Inventory,
    /// Lee lo que hay en los repositorios.
    Catalog,
    /// Trae la lista de los repositorios y la vuelve a leer.
    Refresh(Manager),
    /// Averigua qué se quitaría para desinstalar unos programas, por su id, y unos paquetes.
    PlanRemoval(Vec<String>, Vec<String>),
    /// Averigua qué cambiaría para instalar unos paquetes y actualizar otros.
    PlanChange(Manager, Vec<String>, Vec<String>),
    Change(Box<Plan>),
    Wallpapers,
    Layouts,
    Machine,
    Startup,
    Zones,
    Folder(PathBuf, Listing),
    /// Olvida los archivos recientes.
    ClearRecent,
    /// Lee un acceso directo.
    ReadShortcut(PathBuf),
    Shortcut(ShortcutChange),
    Enable(OsString, bool),
    Choose(Role, String),
    /// La vista elegida: si es la clásica.
    Remember(bool),
    /// Abre un programa por su id.
    Open(String, How),
    /// Lo que se escribió en la barra de dirección.
    Typed(String, How),
    /// Contesta cuando terminó todo lo anterior.
    Finish,
}

pub enum Response {
    /// Se guardó, o por qué no.
    Saved(Result<(), String>),
    Icon(Wanted, Option<Image>),
    Preview(Preview, Option<Image>),
    Skins(Vec<(Installed, Skin)>),
    Themes(Themes),
    Samples(Vec<String>, Vec<Option<Image>>),
    /// Terminó la descarga de los íconos de una skin, o por qué no se pudo.
    Fetched(String, Result<(), String>),
    Programs(Programs),
    Inventory(Inventory),
    /// `None` si no se sabe instalar en esta distribución.
    Catalog(Option<Catalog>),
    /// Terminó de traer la lista. `false` si no se dio permiso.
    Refreshed(Result<bool, packages::Problem>),
    /// Lo que cambiaría, o por qué no se puede. Lleva si es para quitar.
    Planned(bool, Result<Box<Plan>, packages::Problem>),
    Progress(Progress),
    /// Terminó el cambio de paquetes. `false` si no se dio permiso.
    Changed(Result<bool, packages::Problem>),
    Wallpapers(Vec<PathBuf>),
    Layouts(Vec<Layout>),
    Machine(Machine),
    Startup(Vec<Startup>),
    Trash(Vec<trash::Item>, Option<String>),
    Zones(Vec<Zone>),
    Folder(Folder),
    /// Lo que dice un acceso directo.
    ReadShortcut(Result<Shortcut, Problem>),
    /// Se creó o se cambió el acceso directo, o por qué no.
    Shortcut(Result<(), Problem>),
    /// No se pudo hacer algo, con su motivo.
    Failed(String),
    /// No se pudo abrir.
    NotOpened(String),
    Finished,
}

pub struct Worker(mpsc::Sender<Request>);

impl Worker {
    pub fn ask(&self, request: Request) {
        if self.0.send(request).is_err() {
            tracing::error!("el hilo que lee archivos terminó");
        }
    }
}

/// Las imágenes van en otro hilo: decodificar un fondo grande no puede demorar un ícono.
pub fn start(dirs: Dirs, config: Option<PathBuf>, responses: Sender<Response>) -> Worker {
    let (requests, receiver) = mpsc::channel();
    thread::spawn(move || {
        let (previews, wanted) = mpsc::channel::<Preview>();
        let sender = responses.clone();
        thread::spawn(move || preview_images(&wanted, config.as_deref(), &sender));
        let themes = ICON_THEMES.map(String::from);
        let mut reader = Reader {
            icons: Icons::new(&dirs, &themes),
            locale: Locale::from_env(),
            apps: None,
            types: None,
            startup: Vec::new(),
            previews,
            responses: responses.clone(),
            dirs,
        };
        while let Ok(request) = receiver.recv() {
            if let Some(response) = reader.handle(request)
                && responses.send(response).is_err()
            {
                break;
            }
        }
    });
    Worker(requests)
}

/// El fondo por defecto de una skin. Vacío, el que trae wlwm, si no se descargó.
fn default_wallpaper(skin: &str, config: Option<&Path>) -> PathBuf {
    match Skin::load(skin, Look::default(), &wlwm_theme::folders()) {
        Ok(skin) => Wallpaper::downloaded(&skin.wallpaper, config, |error| {
            warn!(%error, "se usan los fondos por defecto de wlwm");
        }),
        Err(_) => PathBuf::new(),
    }
}

fn preview_images(wanted: &mpsc::Receiver<Preview>, config: Option<&Path>, responses: &Sender<Response>) {
    while let Ok(mut preview) = wanted.recv() {
        // Solo interesa la última.
        while let Ok(newer) = wanted.try_recv() {
            preview = newer;
        }
        let fit = match preview.fit {
            Fit::Fill => image::Fit::Fill,
            Fit::Center => image::Fit::Center,
            Fit::Contain => image::Fit::Contain,
            Fit::Stretch => image::Fit::Stretch,
        };
        let (mut width, mut height) = preview.pixels;
        if preview.fit == Fit::Center {
            // Sin agrandar ni achicar se ve bien solo al tamaño de una pantalla.
            (width, height) = (width * SCREENFUL, height * SCREENFUL);
        }
        let path = if preview.path.as_os_str().is_empty() {
            default_wallpaper(&preview.skin, config)
        } else {
            preview.path.clone()
        };
        let loaded = if path.as_os_str().is_empty() {
            image::decode(OWN_WALLPAPER, width, height, image::Fit::Fill)
        } else {
            image::load(&path, width, height, fit)
        };
        let image = loaded.inspect_err(|error| warn!(%error, "sin vista previa")).ok();
        if responses.send(Response::Preview(preview, image)).is_err() {
            break;
        }
    }
}

/// Los íconos con los que se compara un tema con otro, y su tamaño.
pub const SAMPLES: [&str; 8] = [
    "folder",
    "user-home",
    "text-x-generic",
    "image-x-generic",
    "audio-x-generic",
    "user-trash",
    "computer",
    "preferences-system",
];
pub const SAMPLE: u32 = 32;

/// Colores que declara la hoja de estilos de un tema, o la que esa importa.
fn palette(folder: &Path) -> Option<Palette> {
    let read = |name: &str| {
        let path = folder.join(name);
        let small = fs::metadata(&path).is_ok_and(|data| data.len() <= MAX_STYLE);
        small.then(|| fs::read_to_string(&path).ok()).flatten()
    };
    let main = read("gtk.css")?;
    let imported = main.lines().find_map(|line| {
        let name = line.trim().strip_prefix("@import url(")?.split(')').next()?;
        read(name.trim_matches(['"', '\'']))
    });
    parse_palette(&(main + &imported.unwrap_or_default()))
}

fn parse_palette(style: &str) -> Option<Palette> {
    let defined: HashMap<&str, &str> = style
        .lines()
        .filter_map(|line| {
            let line = line.trim().strip_prefix("@define-color ")?;
            let (name, value) = line.split_once(char::is_whitespace)?;
            Some((name, value.trim().trim_end_matches(';').trim_end()))
        })
        .collect();
    let color = |name: &str| {
        let mut value = *defined.get(name)?;
        // Un color puede nombrar a otro, y ese a otro más.
        for _ in 0..8 {
            match value.strip_prefix('@') {
                Some(other) => value = defined.get(other)?,
                None => break,
            }
        }
        if value.len() != 4 {
            return value.parse::<Color>().ok();
        }
        // `#abc` es `#aabbcc`.
        let digits = value.strip_prefix('#')?.chars().flat_map(|c| [c, c]);
        format!("#{}", digits.collect::<String>()).parse().ok()
    };
    let background = color("theme_bg_color")?;
    Some(Palette {
        background,
        // Puede estar escrito de otras formas, y tiene que leerse sobre el fondo.
        text: color("theme_fg_color").unwrap_or_else(|| background.readable()),
        field: color("theme_base_color")?,
        selection: color("theme_selected_bg_color")?,
    })
}

/// Los que vienen dentro de GTK 3 no tienen un archivo para leer, y los oscuros lo importan de ahí.
fn builtin_palette(id: &str) -> Option<Palette> {
    let [background, text, field, selection] = match id {
        "Adwaita" => ["#f6f5f4", "#2e3436", "#ffffff", "#3584e4"],
        "Adwaita-dark" | "wlwm-dark" => ["#353535", "#eeeeec", "#2d2d2d", "#15539e"],
        "HighContrast" => ["#ffffff", "#000000", "#ffffff", "#000000"],
        _ => return None,
    }
    .map(|color| color.parse().ok());
    Some(Palette {
        background: background?,
        text: text?,
        field: field?,
        selection: selection?,
    })
}

struct Reader {
    dirs: Dirs,
    locale: Locale,
    icons: Icons,
    apps: Option<Apps>,
    types: Option<Types>,
    startup: Vec<autostart::Item>,
    previews: mpsc::Sender<Preview>,
    /// Para lo que contesta más tarde.
    responses: Sender<Response>,
}

fn state_folder(dirs: &Dirs) -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    state
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| dirs.home.join(".local/state"))
        .join("wlwm")
}

/// Se escribe cada vez que se trae la lista de los repositorios.
fn stamp(dirs: &Dirs) -> PathBuf {
    state_folder(dirs).join("packages-refreshed")
}

fn read_catalog(stamp: &Path) -> Response {
    let found = catalog::read(stamp).inspect_err(|problem| warn!(?problem, "no se leyeron los repositorios"));
    Response::Catalog(found.unwrap_or_default())
}

/// Dónde puede estar el `.desktop` que instaló un paquete: el que se usa puede ser una copia de la
/// persona, que tapa a ese.
fn places(dirs: &Dirs, file: &Path) -> Vec<PathBuf> {
    let mut files = vec![file.to_owned()];
    files.extend(file.canonicalize());
    if let Some(name) = file.file_name() {
        files.extend(dirs.data.iter().map(|data| data.join("applications").join(name)));
    }
    files.dedup();
    files
}

/// Lo que el panel recuerda de una vez a otra.
fn memory(dirs: &Dirs) -> PathBuf {
    state_folder(dirs).join("control.toml")
}

/// Descarga el primero de `themes` que `program` conozca, si falta. En el error va su motivo.
///
/// Sigue aunque se cierre el panel: tiene su propio grupo de procesos, y escribe en un archivo y no
/// en una tubería que se cortaría.
fn fetch_icons(program: &str, themes: &[String], log: &Path) -> Result<(), String> {
    let run = || {
        if let Some(folder) = log.parent() {
            fs::create_dir_all(folder)?;
        }
        let output = File::create(log)?;
        Command::new(program)
            .arg("--icons")
            .args(themes)
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .process_group(0)
            .status()
    };
    let status = run().map_err(|error: io::Error| format!("{program}: {error}"))?;
    if status.success() {
        return Ok(());
    }
    let text = fs::read_to_string(log).unwrap_or_default();
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    Err(last.map_or_else(|| format!("{program}: {status}"), str::to_owned))
}

/// Si la última vista fue la clásica.
pub fn remembered(dirs: &Dirs) -> bool {
    #[derive(serde::Deserialize)]
    struct Memory {
        classic: bool,
    }
    let text = fs::read_to_string(memory(dirs)).unwrap_or_default();
    toml::from_str::<Memory>(&text).is_ok_and(|memory| memory.classic)
}

impl Reader {
    fn handle(&mut self, request: Request) -> Option<Response> {
        match request {
            Request::Save { path, old, new } => {
                let result = wlwm_config::save(&path, &old, &new);
                return Some(Response::Saved(result.map_err(|error| error.to_string())));
            }
            Request::Icon(wanted) => {
                let image = self.icon(&wanted);
                return Some(Response::Icon(wanted, image));
            }
            Request::Preview(preview) => {
                // Solo falla si el programa está cerrando.
                let _ = self.previews.send(preview);
            }
            Request::Skins(look) => {
                let folders = wlwm_theme::folders();
                let skins = wlwm_theme::installed(&folders)
                    .into_iter()
                    .filter_map(|installed| {
                        let skin = Skin::load(&installed.id, look.clone(), &folders)
                            .inspect_err(|error| warn!(%error, id = installed.id, "skin inválida"))
                            .ok()?;
                        Some((installed, skin))
                    });
                return Some(Response::Skins(skins.collect()));
            }
            Request::Themes => return Some(Response::Themes(self.themes())),
            Request::Samples(names) => {
                let mut icons = Icons::new(&self.dirs, &names);
                let samples = SAMPLES.map(|name| {
                    let path = icons.find(name, SAMPLE, 1)?;
                    image::load(&path, 2 * SAMPLE, 2 * SAMPLE, image::Fit::Contain).ok()
                });
                return Some(Response::Samples(names, samples.to_vec()));
            }
            Request::FetchIcons(id, look) => {
                let skin = match Skin::load(&id, look, &wlwm_theme::folders()) {
                    Ok(skin) => skin,
                    Err(error) => return Some(Response::Fetched(id, Err(error.to_string()))),
                };
                let log = state_folder(&self.dirs).join(format!("themes-{id}.log"));
                let responses = self.responses.clone();
                // Aparte: puede tardar minutos, y se pueden descargar varios a la vez.
                thread::spawn(move || {
                    let result = fetch_icons("wlwm-themes", &skin.themes.icons, &log)
                        .inspect_err(|error| warn!(id, error, "no se descargaron los íconos"));
                    // Solo falla si el panel se cerró.
                    let _ = responses.send(Response::Fetched(id, result));
                });
            }
            Request::Finish => return Some(Response::Finished),
            Request::Programs => return Some(Response::Programs(self.programs())),
            Request::Inventory => {
                self.apps();
                let apps = self.apps.iter().flat_map(Apps::iter);
                let programs: Vec<_> = apps
                    .map(|(id, entry)| (id.to_owned(), places(&self.dirs, &entry.file)))
                    .collect();
                self.aside(move |_| {
                    let found = catalog::inventory(&programs)
                        .inspect_err(|problem| warn!(?problem, "no se leyeron los paquetes instalados"));
                    Response::Inventory(found.unwrap_or_default())
                });
            }
            Request::Catalog => {
                let stamp = stamp(&self.dirs);
                self.aside(move |_| read_catalog(&stamp));
            }
            Request::Refresh(manager) => {
                let (stamp, log) = (stamp(&self.dirs), state_folder(&self.dirs).join("refresh.log"));
                self.aside(move |responses| {
                    let result = catalog::refresh(manager, &stamp, &log)
                        .inspect_err(|problem| warn!(?problem, "no se trajo la lista de paquetes"));
                    if result.is_ok() {
                        // Solo falla si el panel se cerró.
                        let _ = responses.send(read_catalog(&stamp));
                    }
                    Response::Refreshed(result)
                });
            }
            Request::PlanRemoval(ids, packages) => self.plan_removal(&ids, packages),
            Request::PlanChange(manager, install, upgrade) => self.aside(move |_| {
                let plan = packages::plan_change(manager, &install, &upgrade);
                Response::Planned(false, plan.map(Box::new))
            }),
            Request::Change(plan) => {
                let log = state_folder(&self.dirs).join("changes.log");
                self.aside(move |responses| {
                    info!(?plan, "cambiando paquetes");
                    let result = packages::change(&plan, &log, |progress| {
                        let _ = responses.send(Response::Progress(progress));
                    });
                    if let Err(problem) = &result {
                        warn!(?problem, "no se cambiaron los paquetes");
                    }
                    Response::Changed(result)
                });
            }
            Request::Wallpapers => return Some(Response::Wallpapers(self.wallpapers())),
            Request::Layouts => return Some(Response::Layouts(layouts())),
            Request::Machine => return Some(Response::Machine(machine())),
            Request::Startup => return Some(Response::Startup(self.read_startup())),
            Request::Trash(change) => return Some(self.trash(change)),
            Request::Zones => return Some(Response::Zones(zones())),
            Request::Folder(path, listing) => return Some(Response::Folder(folder(path, listing))),
            Request::ClearRecent => {
                if let Err(error) = recent::clear(&self.dirs) {
                    return Some(Response::Failed(error.to_string()));
                }
            }
            Request::ReadShortcut(path) => {
                return Some(Response::ReadShortcut(Shortcut::load(&path, &self.locale)));
            }
            Request::Shortcut(change) => {
                let result = self.shortcut(&change);
                if let Err(problem) = &result {
                    warn!(?problem, "no se guardó el acceso directo");
                }
                return Some(Response::Shortcut(result));
            }
            Request::Enable(id, enabled) => {
                let item = self.startup.iter().find(|item| item.id == id)?;
                if let Err(error) = autostart::enable(&self.dirs, item, enabled) {
                    return Some(Response::Failed(error.to_string()));
                }
                return Some(Response::Startup(self.read_startup()));
            }
            Request::Choose(role, id) => {
                if let Err(error) = Defaults::choose(&self.dirs, role.mimes(), &id) {
                    return Some(Response::Failed(error.to_string()));
                }
                return Some(Response::Programs(self.programs()));
            }
            Request::Remember(classic) => {
                let path = memory(&self.dirs);
                let folder = path.parent().map_or(Ok(()), fs::create_dir_all);
                let written = folder.and_then(|()| fs::write(&path, format!("classic = {classic}\n")));
                if let Err(error) = written {
                    warn!(path = %path.display(), %error, "no se va a recordar la vista");
                }
            }
            Request::Open(id, how) => {
                let apps = self.apps();
                let entry = apps.get(&id)?;
                info!(id, "abriendo");
                if let Err(error) = launch::open(entry, &[], &how) {
                    warn!(id, %error, "no se pudo abrir");
                    return Some(Response::NotOpened(entry.name.clone()));
                }
            }
            Request::Typed(text, how) => {
                if let Err(error) = self.run(&text, &how) {
                    warn!(text, %error, "no se pudo abrir");
                    return Some(Response::NotOpened(text));
                }
            }
        }
        None
    }

    fn apps(&mut self) -> &Apps {
        let (dirs, locale) = (&self.dirs, &self.locale);
        self.apps.get_or_insert_with(|| Apps::scan(dirs, locale))
    }

    /// Hace aparte algo que puede tardar segundos.
    fn aside(&self, work: impl FnOnce(&Sender<Response>) -> Response + Send + 'static) {
        let responses = self.responses.clone();
        thread::spawn(move || {
            let response = work(&responses);
            // Solo falla si el panel se cerró.
            let _ = responses.send(response);
        });
    }

    fn plan_removal(&mut self, ids: &[String], others: Vec<String>) {
        self.apps();
        let (Some(apps), dirs) = (&self.apps, &self.dirs) else {
            return;
        };
        let programs = ids.iter().map(|id| match apps.get(id) {
            Some(entry) => packages::Target {
                name: entry.name.clone(),
                files: places(dirs, &entry.file),
            },
            // Lo quitaron desde que se leyó la lista.
            None => packages::Target {
                name: id.clone(),
                files: vec![id.into()],
            },
        });
        let others = others.into_iter().map(|name| packages::Target {
            name,
            files: Vec::new(),
        });
        let targets: Vec<packages::Target> = programs.chain(others).collect();
        self.aside(move |_| {
            let plan = packages::plan_removal(&targets);
            Response::Planned(true, plan.map(Box::new))
        });
    }

    fn shortcut(&mut self, change: &ShortcutChange) -> Result<(), Problem> {
        // Sin carpeta de escritorio no hay dónde dejarlo.
        let desktop = self.dirs.desktop();
        let desktop = || desktop.ok_or_else(|| Problem::from(io::Error::from(io::ErrorKind::NotFound)));
        self.apps();
        let Some(apps) = &self.apps else { return Ok(()) };
        if let ShortcutChange::Add(id) = change {
            let entry = apps.get(id).ok_or_else(|| Problem::NotFound(id.clone()))?;
            return Ok(shortcut::add_app(&entry.file, &desktop()?, id)?);
        }
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let icons = &mut self.icons;
        let icon = |place: &Place| {
            let names = match place {
                Place::Program(program) => {
                    let name = program.rsplit('/').next().unwrap_or(program);
                    let known = matching::find(name, apps).and_then(|id| apps.get(&id)?.icon.clone());
                    return known.unwrap_or_else(|| "application-x-executable".into());
                }
                Place::File(path) | Place::Entry(path) => types.icon_names(&types.of(path)),
                Place::Web(_) => ["web-browser", "internet-web-browser", "applications-internet"]
                    .map(String::from)
                    .to_vec(),
            };
            let known = names.iter().find(|name| icons.find(name, 32, 1).is_some());
            known.or(names.first()).cloned().unwrap_or_default()
        };
        let home = &self.dirs.home;
        match change {
            ShortcutChange::Add(_) => Ok(()),
            ShortcutChange::Create(new) => new.create(&desktop()?, home, icon).map(drop),
            ShortcutChange::Edit(path, versions) => versions.1.save(&versions.0, path, home, icon),
        }
    }

    fn run(&mut self, text: &str, how: &How) -> Result<(), launch::Error> {
        let target = match interpret(text, &self.dirs.home) {
            Some(Typed::Target(target)) => target,
            Some(Typed::Command(command)) => return launch::spawn(&command, None, how.token.as_deref()),
            None => return Err(launch::Error::NoApp(text.to_owned())),
        };
        self.apps();
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let mime = match &target {
            Target::File(path) => types.of(path),
            Target::Uri(uri) => {
                let scheme = uri.split(':').next().unwrap_or_default().to_lowercase();
                format!("x-scheme-handler/{scheme}")
            }
        };
        let apps = self.apps.as_ref();
        let app = apps.and_then(|apps| {
            let id = Defaults::load(&self.dirs, DESKTOP).app_for(&mime, types, apps)?;
            apps.get(&id)
        });
        match app {
            Some(app) => launch::open(app, &[target], how),
            None => Err(launch::Error::NoApp(mime)),
        }
    }

    fn icon(&mut self, wanted: &Wanted) -> Option<Image> {
        let scale = wanted.pixels.div_ceil(wanted.size.max(1)).max(1);
        let load = |path: &Path| {
            image::load(path, wanted.pixels, wanted.pixels, image::Fit::Contain)
                .inspect_err(|error| warn!(path = %path.display(), %error, "no se pudo leer un ícono"))
                .ok()
        };
        wanted
            .names
            .iter()
            .find_map(|name| load(&self.icons.find(name, wanted.size, scale)?))
            .or_else(|| {
                let own = wanted.own?.as_bytes();
                image::decode(own, wanted.pixels, wanted.pixels, image::Fit::Contain).ok()
            })
    }

    fn themes(&self) -> Themes {
        let gtk = themes::installed_gtk(&self.dirs, &self.locale);
        Themes {
            icons: themes::installed_icons(&self.dirs, &self.locale),
            gtk: gtk
                .into_iter()
                .map(|theme| {
                    let palette = match &theme.folder {
                        Some(folder) => palette(&folder.join("gtk-3.0")),
                        None => builtin_palette(&theme.id),
                    };
                    (theme, palette)
                })
                .collect(),
        }
    }

    fn programs(&mut self) -> Programs {
        self.apps = None;
        self.apps();
        let types = self.types.get_or_insert_with(|| Types::load(&self.dirs));
        let Some(apps) = &self.apps else {
            return Programs::default();
        };
        let mut list: Vec<Program> = apps.iter().filter_map(|(id, entry)| program(id, entry)).collect();
        list.sort_by_cached_key(|program| wlwm_xdg::locale::plain(&program.name));
        let defaults = Defaults::load(&self.dirs, DESKTOP);
        let chosen = Role::ALL.into_iter().filter_map(|role| {
            let id = defaults.app_for(role.mimes().first()?, types, apps)?;
            Some((role, id))
        });
        Programs {
            chosen: chosen.collect(),
            store: STORES
                .iter()
                .find(|id| apps.get(id).is_some())
                .map(ToString::to_string),
            list,
        }
    }

    fn wallpapers(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let shared = self.dirs.data.iter().map(|data| data.join("backgrounds"));
        let own = self.dirs.user("PICTURES", "Pictures");
        for folder in shared.chain(own) {
            pictures(&folder, 2, &mut found);
        }
        found.sort_by_key(|path| path.file_name().map(|name| name.to_ascii_lowercase()));
        found.dedup();
        found
    }

    fn trash(&self, change: Option<TrashChange>) -> Response {
        let Some(data) = self.dirs.data.first() else {
            return Response::Trash(Vec::new(), None);
        };
        let changed = match change {
            None => Ok(()),
            Some(TrashChange::Restore(name)) => trash::restore(data, &name).map(drop),
            Some(TrashChange::Delete(name)) => trash::delete(data, &name),
            Some(TrashChange::Empty) => trash::empty(data),
        };
        let items = trash::list(data);
        let error = changed.err().map(|error| error.to_string());
        Response::Trash(items.unwrap_or_default(), error)
    }

    fn read_startup(&mut self) -> Vec<Startup> {
        self.startup = autostart::list(&self.dirs, &self.locale, DESKTOP);
        // El agente de polkit se maneja en su pestaña.
        self.startup
            .retain(|item| !wlwm_xdg::polkit::is_agent(&item.entry));
        let items = self.startup.iter().map(|item| Startup {
            id: item.id.clone(),
            name: item.entry.name.clone(),
            comment: item.entry.comment.clone().unwrap_or_default(),
            icon: item.entry.icon.clone().unwrap_or_default(),
            enabled: item.enabled,
        });
        items.collect()
    }
}

/// `None` si no es una aplicación.
fn program(id: &str, entry: &Entry) -> Option<Program> {
    let Kind::Application { exec, .. } = &entry.kind else {
        return None;
    };
    let category = |name: &str| entry.categories.iter().any(|category| category == name);
    let opens = |mime: &str| entry.mime_types.iter().any(|other| other == mime);
    let shown = entry.shown_in(&[DESKTOP]);
    let is_terminal = category("TerminalEmulator") && shown;
    let roles = Role::ALL.into_iter().filter(|role| match role {
        Role::Terminal => is_terminal,
        // Muchos programas dicen que abren carpetas o páginas sin ser para eso.
        Role::Files => opens("inode/directory") && category("FileManager"),
        Role::Browser => opens("x-scheme-handler/https") && category("WebBrowser"),
        role => role.mimes().first().is_some_and(|mime| opens(mime)),
    });
    let mut terminal = Vec::new();
    if is_terminal {
        let commands = exec.commands(Context::default());
        let words = commands.into_iter().next().unwrap_or_default();
        terminal.extend(words.into_iter().map(|word| word.to_string_lossy().into_owned()));
    }
    // Cada una recibe de una forma el comando que tiene que correr.
    match exec.program().unwrap_or_default() {
        "foot" | "footclient" => {}
        "gnome-terminal" | "kgx" | "ptyxis" => terminal.push("--".into()),
        "xfce4-terminal" => terminal.push("-x".into()),
        _ if is_terminal => terminal.push("-e".into()),
        _ => {}
    }
    Some(Program {
        id: id.to_owned(),
        name: entry.name.clone(),
        comment: entry
            .comment
            .clone()
            .or_else(|| entry.generic_name.clone())
            .unwrap_or_default(),
        icon: entry.icon.clone().unwrap_or_default(),
        shown,
        roles: roles.collect(),
        terminal,
    })
}

pub fn is_picture(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase());
    extension.is_some_and(|extension| ["jpg", "jpeg", "png", "webp", "svg"].contains(&extension.as_str()))
}

/// Junta las imágenes de una carpeta y de `depth` niveles más.
fn pictures(folder: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let mut inside: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    inside.sort();
    for path in inside {
        if found.len() >= MAX_WALLPAPERS {
            return;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_file() && is_picture(&name) {
            found.push(path);
        } else if depth > 0 && path.is_dir() && !name.starts_with('.') {
            pictures(&path, depth - 1, found);
        }
    }
}

/// Lo que hay en `path`, o en la carpeta más cercana que la contenga si no existe.
fn folder(mut path: PathBuf, listing: Listing) -> Folder {
    while !path.is_dir() && path.pop() {}
    let mut folder = Folder::default();
    for entry in fs::read_dir(&path)
        .into_iter()
        .flatten()
        .flatten()
        .take(MAX_FILES)
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if entry.path().is_dir() {
            folder.folders.push(name);
        } else if listing == Listing::Everything || (listing == Listing::Pictures && is_picture(&name)) {
            folder.files.push(name);
        }
    }
    folder.folders.sort_by_key(|name| name.to_lowercase());
    folder.files.sort_by_key(|name| name.to_lowercase());
    folder.path = path;
    folder
}

/// Distribuciones que conoce xkb, de su lista en texto.
fn layouts() -> Vec<Layout> {
    let root = std::env::var_os("XKB_CONFIG_ROOT").map(PathBuf::from);
    let roots = root.into_iter().chain([
        PathBuf::from("/usr/share/X11/xkb"),
        PathBuf::from("/usr/share/xkeyboard-config-2"),
    ]);
    let text = roots
        .map(|root| root.join("rules/evdev.lst"))
        .find_map(|path| fs::read_to_string(path).ok());
    parse_layouts(&text.unwrap_or_default())
}

fn parse_layouts(text: &str) -> Vec<Layout> {
    let mut section = "";
    let mut found = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix('!') {
            section = name.trim();
            continue;
        }
        let Some((id, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        match section {
            "layout" => found.push(Layout {
                layout: id.into(),
                variant: String::new(),
                name: rest.into(),
            }),
            // `dvorak   es: Spanish (Dvorak)`.
            "variant" => {
                if let Some((layout, name)) = rest.split_once(':') {
                    found.push(Layout {
                        layout: layout.trim().into(),
                        variant: id.into(),
                        name: name.trim().into(),
                    });
                }
            }
            _ => {}
        }
    }
    found.retain(|layout| layout.layout != "custom");
    found.sort_by_key(|layout| layout.name.to_lowercase());
    found
}

/// Zonas horarias, de oeste a este como en Windows.
fn zones() -> Vec<Zone> {
    let now = Timestamp::now();
    let mut found: Vec<(i32, Zone)> = tz::db()
        .available()
        .filter_map(|id| {
            let id = id.as_str();
            // Las de la base sin región son nombres viejos de otras.
            let (region, _) = id.split_once('/').or_else(|| (id == "UTC").then_some((id, "")))?;
            if [
                "Etc", "posix", "right", "SystemV", "US", "Canada", "Brazil", "Chile", "Mexico",
            ]
            .contains(&region)
            {
                return None;
            }
            let zone = tz::TimeZone::get(id).ok()?;
            let seconds = zone.to_offset(now).seconds();
            let minutes = seconds.abs() / 60;
            let sign = if seconds < 0 { '-' } else { '+' };
            let name = format!(
                "(GMT{sign}{:02}:{:02}) {}",
                minutes / 60,
                minutes % 60,
                id.replace('_', " ")
            );
            let id = id.to_owned();
            Some((seconds, Zone { id, name, zone }))
        })
        .collect();
    found.sort_by(|(a, one), (b, other)| a.cmp(b).then_with(|| one.id.cmp(&other.id)));
    found.into_iter().map(|(_, zone)| zone).collect()
}

fn read(path: &str) -> String {
    fs::read_to_string(path).map_or_else(|_| String::new(), |text| text.trim().to_owned())
}

fn machine() -> Machine {
    let release = [Path::new("/etc/os-release"), Path::new("/usr/lib/os-release")]
        .into_iter()
        .find_map(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let value = |key: &str| {
        let line = release
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        line.map(|value| value.trim().trim_matches(['"', '\'']).to_owned())
            .unwrap_or_default()
    };
    let processors = read("/proc/cpuinfo");
    let field = |text: &str, name: &str| {
        let line = text.lines().find(|line| line.starts_with(name))?;
        Some(line.split_once(':')?.1.trim().to_owned())
    };
    let memory = field(&read("/proc/meminfo"), "MemTotal")
        .and_then(|value| value.split_whitespace().next()?.parse().ok());
    Machine {
        system: value("NAME"),
        version: Some(value("VERSION"))
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| value("VERSION_ID")),
        kernel: format!(
            "{} {}",
            read("/proc/sys/kernel/ostype"),
            read("/proc/sys/kernel/osrelease")
        ),
        host: read("/proc/sys/kernel/hostname"),
        processor: ["model name", "Model", "Hardware", "cpu model"]
            .iter()
            .find_map(|name| field(&processors, name))
            .unwrap_or_default(),
        cores: thread::available_parallelism().map_or(0, usize::from),
        memory: memory.unwrap_or_default(),
        graphics: graphics().unwrap_or_default(),
    }
}

/// Placas de video, por su número en la lista de dispositivos PCI.
fn graphics() -> io::Result<Vec<String>> {
    let mut cards: Vec<(String, String)> = Vec::new();
    let mut entries: Vec<PathBuf> = fs::read_dir("/sys/bus/pci/devices")?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for device in entries {
        let value = |name: &str| {
            let text = fs::read_to_string(device.join(name)).unwrap_or_default();
            text.trim().trim_start_matches("0x").to_owned()
        };
        // 0x03: pantallas.
        if value("class").starts_with("03") {
            cards.push((value("vendor"), value("device")));
        }
    }
    let names = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"]
        .iter()
        .find_map(|path| fs::read(path).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    Ok(cards
        .iter()
        .map(|(vendor, device)| {
            pci_name(&names, vendor, device).unwrap_or_else(|| format!("PCI {vendor}:{device}"))
        })
        .collect())
}

fn pci_name(names: &str, vendor: &str, device: &str) -> Option<String> {
    let mut lines = names.lines();
    let maker = lines.find_map(|line| line.strip_prefix(vendor)?.strip_prefix("  "))?;
    let model = lines
        .take_while(|line| line.starts_with(['\t', '#']))
        .find_map(|line| line.strip_prefix('\t')?.strip_prefix(device)?.strip_prefix("  "))?;
    Some(format!("{maker} {model}"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn keyboard_layouts_come_from_the_xkb_list() {
        let text = "! model\n  pc105  Generic\n\n! layout\n  us  English (US)\n  es  Spanish\n\n\
                    ! variant\n  dvorak  es: Spanish (Dvorak)\n  roto\n\n! option\n  grp  Switching\n";
        let found = parse_layouts(text);
        let names: Vec<_> = found
            .iter()
            .map(|layout| {
                (
                    layout.layout.as_str(),
                    layout.variant.as_str(),
                    layout.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("us", "", "English (US)"),
                ("es", "", "Spanish"),
                ("es", "dvorak", "Spanish (Dvorak)")
            ]
        );
    }

    #[test]
    fn a_failed_download_tells_why() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("wlwm/themes.log");
        let script = dir.path().join("fetch");
        let run = |body: &str| {
            fs::write(&script, body).unwrap();
            // Con `sh` adelante, `--icons` sería una opción suya.
            let wrapper = format!("#!/bin/sh\n. {}\n", script.display());
            let program = dir.path().join("wlwm-themes");
            if !program.exists() {
                fs::write(&program, wrapper).unwrap();
                fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            }
            fetch_icons(program.to_str().unwrap(), &["Uno".into(), "Dos".into()], &log)
        };
        assert_eq!(run("[ \"$*\" = '--icons Uno Dos' ]"), Ok(()));
        let failed = run("echo Descargando; echo 'Falta git.' >&2; echo; exit 1");
        assert_eq!(failed, Err("Falta git.".to_owned()));
        assert!(run("exit 3").unwrap_err().contains('3'));
        assert!(
            fetch_icons("/no/existe", &[], &log)
                .unwrap_err()
                .starts_with("/no/existe: ")
        );
    }

    #[test]
    fn cards_are_named_from_the_pci_list() {
        let names = "# lista\n1000  Uno\n\t0001  Nada\n10de  NVIDIA\n# nota\n\t0abc  GeForce\n\t\t1 2  Sub\n8086  Intel\n\t0abd  Otra\n";
        assert_eq!(pci_name(names, "10de", "0abc").as_deref(), Some("NVIDIA GeForce"));
        assert_eq!(pci_name(names, "10de", "0abd"), None);
        assert_eq!(pci_name(names, "ffff", "0001"), None);
    }

    #[test]
    fn programs_get_the_roles_they_declare() {
        let parse = |rest: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName=X\n{rest}");
            let entry = Entry::parse(Path::new("/x.desktop"), &text, &Locale::new("es")).unwrap();
            program("x.desktop", &entry).unwrap()
        };
        let editor = parse("Exec=code %F\nMimeType=text/plain;inode/directory;\n");
        assert_eq!(editor.roles, [Role::Text]);
        let terminal = parse("Exec=/usr/bin/xfce4-terminal\nCategories=System;TerminalEmulator;\n");
        assert_eq!(terminal.roles, [Role::Terminal]);
        assert_eq!(terminal.terminal, ["/usr/bin/xfce4-terminal", "-x"]);
        let hidden = parse("Exec=foot\nCategories=TerminalEmulator;\nNoDisplay=true\n");
        assert!(hidden.roles.is_empty());
    }

    #[test]
    fn colors_of_a_gtk_theme() {
        let style = "@define-color base #ffffff;\n\
            @define-color theme_bg_color #ddd;\n\
            @define-color theme_fg_color rgba(0, 0, 0, 0.87);\n\
            @define-color theme_base_color @base;\n\
            @define-color theme_selected_bg_color #1A73E8;\n";
        let palette = parse_palette(style).unwrap();
        assert_eq!(palette.background, Color::rgb(0xdd, 0xdd, 0xdd));
        assert_eq!(palette.text, Color::rgb(0, 0, 0));
        assert_eq!(palette.field, Color::rgb(255, 255, 255));
        assert_eq!(palette.selection, Color::rgb(0x1a, 0x73, 0xe8));
        // Colores que se nombran en círculo.
        let looped = style.replace("#ffffff", "@theme_base_color");
        assert_eq!(parse_palette(&looped), None);
        for id in ["Adwaita", "Adwaita-dark", "wlwm-dark", "HighContrast"] {
            assert!(builtin_palette(id).is_some(), "{id}");
        }
    }
}
