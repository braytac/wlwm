//! Unidades de systemd: las lee con `systemctl`, que no pide permisos, y las cambia con
//! `change-units`.
//!
//! Para las del sistema, `change-units` corre como root desde que se desbloquea hasta que se cierra la
//! ventana: `pkexec` pide la contraseña una sola vez.

use std::{
    collections::HashSet,
    env,
    fs::{self, DirBuilder},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, mpsc},
    thread,
};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use wlwm_xdg::launch::is_installed;

use crate::{
    data::Found,
    packages::{DISMISSED, Problem, REFUSED, ask, reason},
    unit_file::UnitFile,
    unit_items::{Scope, UnitKind},
};

/// La regla de polkit lo nombra por esta ruta.
const CHANGE: &str = "/usr/lib/wlwm/change-units";
/// Renglones del registro que se muestran.
const LOG_LINES: &str = "500";
const PROPERTIES: &str = "--property=Id,Description,LoadState,ActiveState,SubState,UnitFileState,FragmentPath,\
    DropInPaths,TriggeredBy,WantedBy,RequiredBy,NextElapseUSecRealtime,MainPID,MemoryCurrent,\
    ActiveEnterTimestamp,Result,Transient";

/// Si este equipo usa systemd: es lo que dice que esté `systemctl`.
pub fn is_available() -> bool {
    is_installed("systemctl")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unit {
    pub name: String,
    pub description: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    /// Si está habilitada, como lo dice systemd.
    pub file_state: String,
    pub path: Option<PathBuf>,
    /// Tiene cambios en archivos aparte.
    pub drop_ins: bool,
    /// Los temporizadores, conectores y rutas que la inician.
    pub triggered_by: Vec<String>,
    /// Las que la piden al iniciarse.
    pub wanted_by: Vec<String>,
    /// Próxima vez de un temporizador.
    pub next: String,
    /// Desde cuándo está activa.
    pub since: String,
    pub pid: u32,
    /// En bytes. Cero si no se sabe.
    pub memory: u64,
    /// Por qué falló.
    pub result: String,
    pub transient: bool,
}

impl Unit {
    pub fn kind(&self) -> Option<UnitKind> {
        UnitKind::of(&self.name)
    }

    /// Un molde, como `getty@.service`: se usa con un nombre después de la arroba.
    pub fn is_template(&self) -> bool {
        self.name.contains("@.")
    }

    pub fn is_masked(&self) -> bool {
        self.load == "masked" || self.file_state.starts_with("masked")
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.active.as_str(),
            "active" | "activating" | "reloading" | "refreshing"
        )
    }

    /// `None` si no tiene sentido habilitarla.
    pub fn is_enabled(&self) -> Option<bool> {
        match self.file_state.as_str() {
            "enabled" | "enabled-runtime" => Some(true),
            "disabled" | "indirect" | "linked" | "linked-runtime" => Some(false),
            _ => None,
        }
    }

    /// El archivo que se edita. `None` si no tiene uno propio: la crea systemd o un programa.
    pub fn source(&self) -> Option<&Path> {
        let path = self.path.as_deref()?;
        let made = path.starts_with("/run") || path.starts_with("/proc") || self.transient;
        (!made && !self.is_masked()).then_some(path)
    }

    /// Su archivo está donde se guardan las que se crean o cambian acá.
    pub fn is_own(&self, scope: Scope) -> bool {
        let folder = self.source().and_then(Path::parent);
        folder.is_some_and(|folder| folder == own_folder(scope))
    }
}

/// Dónde se guarda lo que se crea o se cambia.
pub fn own_folder(scope: Scope) -> PathBuf {
    if scope == Scope::System {
        return "/etc/systemd/system".into();
    }
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let config = config.or_else(|| Some(env::home_dir()?.join(".config")));
    config.unwrap_or_default().join("systemd/user")
}

/// Un paquete también la trae: borrar la propia vuelve a esa.
fn is_packaged(scope: Scope, file: &str) -> bool {
    let folders: &[&str] = match scope {
        Scope::System => &[
            "/usr/local/lib/systemd/system",
            "/usr/lib/systemd/system",
            "/lib/systemd/system",
        ],
        Scope::User => &[
            "/etc/systemd/user",
            "/usr/local/lib/systemd/user",
            "/usr/share/systemd/user",
            "/usr/lib/systemd/user",
        ],
    };
    folders.iter().any(|folder| Path::new(folder).join(file).exists())
}

/// Lo que hay en una de las dos pestañas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub units: Vec<Unit>,
    /// Las propias que reemplazan a una de un paquete.
    pub replaced: HashSet<String>,
    pub users: Vec<String>,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    Mask,
    Unmask,
    Delete,
}

impl Order {
    fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
            Self::Mask => "mask",
            Self::Unmask => "unmask",
            Self::Delete => "delete",
        }
    }

    /// Lo que se dice mientras se hace, con lugar para el nombre.
    pub fn text(self) -> &'static str {
        match self {
            Self::Start => "units.starting",
            Self::Stop => "units.stopping",
            Self::Restart => "units.restarting",
            Self::Enable => "units.enabling",
            Self::Disable => "units.disabling",
            Self::Mask => "units.masking",
            Self::Unmask => "units.unmasking",
            Self::Delete => "units.deleting",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    List(Scope),
    /// Pide la contraseña y deja todo listo para cambiar las del sistema.
    Unlock,
    Lock,
    Change(Scope, Order, String),
    /// Guarda el archivo de una unidad.
    Save(Scope, String, String),
    /// Lee el archivo de una unidad.
    Read(PathBuf),
    /// Qué opina systemd de un archivo, sin guardarlo.
    Check(Scope, String, String),
    Log(Scope, String),
}

impl Request {
    /// Si cambia algo: el programa no se cierra sin que termine.
    pub fn is_change(&self) -> bool {
        matches!(self, Self::Unlock | Self::Change(..) | Self::Save(..))
    }
}

#[derive(Debug)]
pub enum Response {
    Listed(Scope, Result<Listing, String>),
    /// `false` si se cerró el cuadro de la contraseña.
    Unlocked(Result<bool, Problem>),
    Changed(Scope, Result<(), Problem>),
    Saved(Scope, String, Result<(), Problem>),
    /// Se cortó el permiso sin que lo pidieran.
    Locked,
    Read(PathBuf, Result<String, String>),
    Checked(String, Vec<String>),
    Log(String, Vec<String>),
}

/// Lo que se sabe de las unidades y en qué está lo que se pidió.
#[derive(Debug, Default)]
pub struct State {
    /// Hay systemd.
    pub available: bool,
    listings: [Found<Arc<Listing>>; 2],
    /// Por qué no se pudo leer la lista.
    errors: [String; 2],
    reading: [bool; 2],
    /// Se pidió de nuevo mientras se leía.
    again: [bool; 2],
    pub unlocked: bool,
    pub unlocking: bool,
    /// El cambio en marcha: hay uno por vez.
    pub busy: Option<(Order, String)>,
    /// El archivo que se pidió leer.
    pub text: Option<(PathBuf, Result<String, String>)>,
    /// Lo que se encontró al revisar una unidad.
    pub checked: Option<(String, Vec<String>)>,
    /// La última que se quiso guardar, y si se pudo.
    pub saved: Option<(String, bool)>,
    /// El registro de una unidad.
    pub log: Option<(String, Vec<String>)>,
}

impl State {
    pub fn new(available: bool) -> Self {
        Self {
            available,
            ..Self::default()
        }
    }

    pub fn listing(&self, scope: Scope) -> &Found<Arc<Listing>> {
        &self.listings[scope as usize]
    }

    pub fn error(&self, scope: Scope) -> &str {
        &self.errors[scope as usize]
    }

    pub fn find(&self, scope: Scope, name: &str) -> Option<&Unit> {
        let units = &self.listing(scope).ready()?.units;
        units.iter().find(|unit| unit.name == name)
    }

    /// Se pueden cambiar las de ese lugar.
    pub fn can_change(&self, scope: Scope) -> bool {
        scope == Scope::User || self.unlocked
    }

    /// Se va a pedir algo. `false` si no hace falta.
    pub fn asked(&mut self, request: &Request) -> bool {
        match request {
            Request::List(scope) => {
                let at = *scope as usize;
                if self.reading[at] {
                    self.again[at] = true;
                    return false;
                }
                self.reading[at] = true;
                if self.listings[at].ready().is_none() {
                    self.listings[at] = Found::Waiting;
                }
            }
            Request::Unlock => {
                if self.unlocked || self.unlocking {
                    return false;
                }
                self.unlocking = true;
            }
            Request::Lock => self.unlocked = false,
            Request::Change(_, order, name) => {
                if self.busy.is_some() {
                    return false;
                }
                self.busy = Some((*order, name.clone()));
            }
            Request::Save(..) => self.saved = None,
            Request::Read(_) => self.text = None,
            Request::Check(..) => self.checked = None,
            Request::Log(..) => self.log = None,
        }
        true
    }

    /// Llegó una lista. `true` si hay que volver a pedirla.
    pub fn listed(&mut self, scope: Scope, result: Result<Listing, String>) -> bool {
        let at = scope as usize;
        self.reading[at] = false;
        match result {
            Ok(listing) => self.listings[at] = Found::Ready(Arc::new(listing)),
            Err(error) => {
                self.listings[at] = Found::Missing;
                self.errors[at] = error;
            }
        }
        std::mem::take(&mut self.again[at])
    }
}

/// Atiende los pedidos sin demorar a la ventana. No arranca hasta el primero.
pub struct Units {
    responses: Sender<Response>,
    changes: Option<mpsc::Sender<Request>>,
}

impl Units {
    pub fn new(responses: Sender<Response>) -> Self {
        Self {
            responses,
            changes: None,
        }
    }

    pub fn ask(&mut self, request: Request) {
        if request.is_change() || request == Request::Lock {
            // Los cambios van en orden, en un hilo que conserva el permiso.
            let responses = &self.responses;
            let changes = self.changes.get_or_insert_with(|| {
                let (sender, receiver) = mpsc::channel();
                let responses = responses.clone();
                thread::spawn(move || change(&receiver, &responses));
                sender
            });
            if changes.send(request).is_err() {
                tracing::error!("el hilo que cambia las unidades terminó");
            }
            return;
        }
        // Lo que solo lee no espera a un servicio que tarda en parar.
        let responses = self.responses.clone();
        thread::spawn(move || {
            let response = match request {
                Request::List(scope) => Response::Listed(scope, list(scope)),
                Request::Read(path) => {
                    let text = fs::read_to_string(&path);
                    let text = text.map_err(|error| format!("{}: {error}", path.display()));
                    Response::Read(path, text)
                }
                Request::Check(scope, name, text) => {
                    let found = check(scope, &name, &text);
                    Response::Checked(name, found)
                }
                Request::Log(scope, name) => {
                    let lines = log(scope, &name);
                    Response::Log(name, lines)
                }
                _ => return,
            };
            let _ = responses.send(response);
        });
    }
}

fn change(requests: &mpsc::Receiver<Request>, responses: &Sender<Response>) {
    let mut helpers: [Option<Helper>; 2] = [None, None];
    while let Ok(request) = requests.recv() {
        let system = Scope::System as usize;
        let (scope, lines) = match &request {
            Request::Unlock => {
                let result = Helper::start(Scope::System);
                let response = Response::Unlocked(result.map(|helper| {
                    helpers[system] = helper;
                    helpers[system].is_some()
                }));
                let _ = responses.send(response);
                continue;
            }
            Request::Lock => {
                helpers[system] = None;
                continue;
            }
            Request::Change(scope, order, name) => (*scope, format!("{} {name}\n", order.name())),
            Request::Save(scope, name, text) => {
                let text = text.trim_end();
                let count = text.lines().count();
                (*scope, format!("write {name} {count}\n{text}\n"))
            }
            _ => continue,
        };
        let helper = &mut helpers[scope as usize];
        let result = with_helper(scope, helper, &lines);
        // Si terminó, el permiso también.
        let lost = helper.is_none() && scope == Scope::System;
        let response = match request {
            Request::Save(_, name, _) => Response::Saved(scope, name, result),
            _ => Response::Changed(scope, result),
        };
        let _ = responses.send(response);
        if lost {
            let _ = responses.send(Response::Locked);
        }
    }
}

/// Le pasa un pedido a `change-units`. Para las del usuario lo abre si hace falta.
fn with_helper(scope: Scope, helper: &mut Option<Helper>, lines: &str) -> Result<(), Problem> {
    if helper.is_none() && scope == Scope::User {
        *helper = Helper::start(scope)?;
    }
    let Some(open) = helper else {
        return Err(Problem::Denied);
    };
    match open.ask(lines) {
        Ok(result) => result.map_err(Problem::Failed),
        Err(error) => {
            *helper = None;
            Err(error.into())
        }
    }
}

/// `change-units` en marcha. Termina cuando se suelta, porque se cierra su entrada.
struct Helper {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Helper {
    /// `None` si se cerró el cuadro de la contraseña.
    fn start(scope: Scope) -> Result<Option<Self>, Problem> {
        if !Path::new(CHANGE).exists() {
            let error = io::Error::from(io::ErrorKind::NotFound);
            return Err(Problem::Failed(format!("{CHANGE}: {error}")));
        }
        if scope == Scope::User {
            return Self::run(Command::new(CHANGE).arg("--user"));
        }
        if !is_installed("pkexec") {
            return Err(Problem::NoPassword);
        }
        // Sin agente pediría la contraseña en la terminal desde la que se abrió el panel.
        Self::run(Command::new("pkexec").args(["--disable-internal-agent", CHANGE]))
    }

    fn run(command: &mut Command) -> Result<Option<Self>, Problem> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Problem::Failed(String::new()));
        };
        let mut helper = Self {
            child,
            input: Some(input),
            output: BufReader::new(output),
        };
        let mut line = String::new();
        helper.output.read_line(&mut line)?;
        if line.trim() == "ready" {
            return Ok(Some(helper));
        }
        helper.input = None;
        let mut errors = String::new();
        if let Some(mut stderr) = helper.child.stderr.take() {
            stderr.read_to_string(&mut errors)?;
        }
        match helper.child.wait()?.code() {
            Some(DISMISSED) => Ok(None),
            Some(REFUSED) if errors.contains("No authentication agent") => Err(Problem::NoPassword),
            Some(REFUSED) if errors.contains("Not authorized") => Err(Problem::Denied),
            _ => Err(Problem::Failed(reason(&errors))),
        }
    }

    /// Hace un pedido: lo que dijo systemd si no se pudo. Falla si el programa terminó.
    fn ask(&mut self, lines: &str) -> io::Result<Result<(), String>> {
        let ended = || io::Error::from(io::ErrorKind::BrokenPipe);
        let input = self.input.as_mut().ok_or_else(ended)?;
        input.write_all(lines.as_bytes())?;
        input.flush()?;
        let mut said: Vec<String> = Vec::new();
        loop {
            let mut line = Vec::new();
            if self.output.read_until(b'\n', &mut line)? == 0 {
                return Err(ended());
            }
            let line = String::from_utf8_lossy(&line);
            match line.trim_end().strip_prefix("end ") {
                Some("0") => return Ok(Ok(())),
                Some(_) => return Ok(Err(said.join("\n"))),
                None => said.push(line.trim().to_owned()),
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.input = None;
        // Ya no tiene nada que leer: termina enseguida.
        let _ = self.child.wait();
    }
}

fn systemctl(scope: Scope) -> Command {
    let mut command = Command::new("systemctl");
    if scope == Scope::User {
        command.arg("--user");
    }
    command.args(["--no-pager", "--no-ask-password"]);
    command
}

/// Todas las unidades: las que systemd tiene en memoria y las que solo están en un archivo.
fn list(scope: Scope) -> Result<Listing, String> {
    let run = |arguments: &[&str]| {
        let output = ask(systemctl(scope).args(arguments)).map_err(|error| error.to_string())?;
        // Puede fallar por una sola unidad y mostrar las demás.
        if output.text.trim().is_empty() && !output.success {
            return Err(reason(&output.errors));
        }
        Ok(output.text)
    };
    let loaded = run(&["list-units", "--all", "--plain", "--no-legend", "--full"])?;
    let files = run(&["list-unit-files", "--no-legend", "--full"])?;
    let names = names(&loaded, &files);
    let (templates, names): (Vec<_>, Vec<_>) = names.into_iter().partition(|(name, _)| name.contains("@."));
    let mut arguments = vec!["show", PROPERTIES, "--"];
    arguments.extend(names.iter().map(|(name, _)| *name));
    let mut units = shown(&run(&arguments)?);
    units.extend(
        templates
            .into_iter()
            .filter_map(|(name, state)| template(scope, name, state)),
    );
    units.sort_by(|a, b| a.name.cmp(&b.name));
    let replaced = units.iter().filter(|unit| {
        let file = unit.path.as_deref().and_then(Path::file_name);
        let file = file.and_then(|name| name.to_str());
        unit.is_own(scope) && file.is_some_and(|file| is_packaged(scope, file))
    });
    let replaced = replaced.map(|unit| unit.name.clone()).collect();
    Ok(Listing {
        units,
        replaced,
        users: accounts("/etc/passwd"),
        groups: accounts("/etc/group"),
    })
}

/// Nombre y estado del archivo, de las dos listas. Sin los alias: la unidad ya está con su nombre.
fn names<'a>(loaded: &'a str, files: &'a str) -> Vec<(&'a str, &'a str)> {
    let files = files.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        Some((words.next()?, words.next().unwrap_or_default()))
    });
    let files: Vec<_> = files.filter(|(_, state)| *state != "alias").collect();
    let mut seen: HashSet<&str> = files.iter().map(|(name, _)| *name).collect();
    let loaded = loaded.lines().filter_map(|line| line.split_whitespace().next());
    let more: Vec<_> = loaded
        .filter(|name| seen.insert(name))
        .map(|name| (name, ""))
        .collect();
    files.into_iter().chain(more).collect()
}

/// Lee lo que contesta `systemctl show`: un bloque por unidad.
fn shown(text: &str) -> Vec<Unit> {
    let mut seen = HashSet::new();
    let units = text.split("\n\n").filter_map(|block| {
        let mut unit = Unit::default();
        for (key, value) in block.lines().filter_map(|line| line.split_once('=')) {
            let text = value.to_owned();
            let words = || value.split_whitespace().map(ToOwned::to_owned);
            match key {
                "Id" => unit.name = text,
                "Description" => unit.description = text,
                "LoadState" => unit.load = text,
                "ActiveState" => unit.active = text,
                "SubState" => unit.sub = text,
                "UnitFileState" => unit.file_state = text,
                "FragmentPath" if !value.is_empty() => unit.path = Some(text.into()),
                "DropInPaths" => unit.drop_ins = !value.is_empty(),
                "TriggeredBy" => unit.triggered_by = words().collect(),
                "WantedBy" | "RequiredBy" => unit.wanted_by.extend(words()),
                "NextElapseUSecRealtime" => unit.next = moment(value),
                "ActiveEnterTimestamp" => unit.since = moment(value),
                "MainPID" => unit.pid = value.parse().unwrap_or_default(),
                // Sin el dato dice «[not set]», o el número más grande.
                "MemoryCurrent" => unit.memory = value.parse().ok().filter(|m| *m < u64::MAX).unwrap_or(0),
                "Result" if value != "success" => unit.result = text,
                "Transient" => unit.transient = value == "yes",
                _ => {}
            }
        }
        // Las que otras nombran pero no existen.
        let real = !unit.name.is_empty() && unit.load != "not-found";
        (real && seen.insert(unit.name.clone())).then_some(unit)
    });
    units.collect()
}

/// `Sat 2027-01-02 05:16:30 UTC` → `2027-01-02 05:16`.
fn moment(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        [_, date, time, ..] => format!("{date} {}", time.get(..5).unwrap_or(time)),
        _ => String::new(),
    }
}

/// systemd no describe los moldes: se lee su archivo.
fn template(scope: Scope, name: &str, state: &str) -> Option<Unit> {
    let mut folders = vec![own_folder(scope)];
    let rest: &[&str] = match scope {
        Scope::System => &[
            "/run/systemd/system",
            "/usr/local/lib/systemd/system",
            "/usr/lib/systemd/system",
            "/lib/systemd/system",
        ],
        Scope::User => &[
            "/etc/systemd/user",
            "/usr/local/lib/systemd/user",
            "/usr/share/systemd/user",
            "/usr/lib/systemd/user",
        ],
    };
    folders.extend(rest.iter().map(PathBuf::from));
    let path = folders
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|path| path.exists())?;
    let file = UnitFile::parse(&fs::read_to_string(&path).unwrap_or_default());
    Some(Unit {
        name: name.to_owned(),
        description: file.get("Unit", "Description").unwrap_or_default().to_owned(),
        load: if state.starts_with("masked") {
            "masked"
        } else {
            "loaded"
        }
        .to_owned(),
        file_state: state.to_owned(),
        path: Some(path),
        ..Unit::default()
    })
}

/// Los nombres de `/etc/passwd` o `/etc/group`, en orden.
fn accounts(path: &str) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let names = text.lines().filter_map(|line| line.split(':').next());
    let mut names: Vec<String> = names
        .filter(|name| !name.is_empty() && !name.starts_with(['#', '+', '-']))
        .map(ToOwned::to_owned)
        .collect();
    names.sort();
    names
}

/// Lo que systemd le encuentra a un archivo. Vacío si está bien o si no se pudo revisar.
fn check(scope: Scope, name: &str, text: &str) -> Vec<String> {
    if !is_installed("systemd-analyze") {
        return Vec::new();
    }
    let base = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let folder = base.join(format!("wlwm-unit-{}", std::process::id()));
    // Una vieja, si se cortó a la mitad.
    let _ = fs::remove_dir_all(&folder);
    let path = folder.join(name);
    let output = DirBuilder::new()
        .mode(0o755)
        .create(&folder)
        .and_then(|()| fs::write(&path, text))
        .and_then(|()| {
            let mut command = Command::new("systemd-analyze");
            command.args(["verify", "--man=no"]);
            if scope == Scope::User {
                command.arg("--user");
            }
            ask(command.arg(&path))
        });
    let _ = fs::remove_dir_all(&folder);
    match output {
        Ok(output) => complaints(&output.errors, name, &folder),
        Err(error) => {
            tracing::warn!(%error, "no se pudo revisar una unidad");
            Vec::new()
        }
    }
}

/// Los avisos que son de esta unidad: también revisa las que nombra.
fn complaints(text: &str, name: &str, folder: &Path) -> Vec<String> {
    let folder = format!("{}/", folder.display());
    text.lines()
        .filter(|line| line.contains(name) && !line.contains("marked world-"))
        .map(|line| line.replace(&folder, ""))
        .collect()
}

/// Lo último que registró una unidad, lo más nuevo arriba.
fn log(scope: Scope, name: &str) -> Vec<String> {
    let option = match scope {
        Scope::System => "--unit",
        Scope::User => "--user-unit",
    };
    let output = ask(Command::new("journalctl")
        .args([
            "--no-pager",
            "--reverse",
            "--output=short-iso",
            "--lines",
            LOG_LINES,
        ])
        .args([option, name]));
    match output {
        // Si falta permiso, lo explica aparte.
        Ok(output) => [output.errors, output.text]
            .iter()
            .flat_map(|text| text.lines())
            .filter(|line| !line.trim().is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        Err(error) => vec![format!("journalctl: {error}")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_come_from_both_lists() {
        let loaded = "cron.service loaded active running Cron\n\
                      dev-sda.device loaded active plugged Disk\n";
        let files =
            "cron.service enabled enabled\ndbus-org.x.service alias -\ngetty@.service enabled enabled\n";
        assert_eq!(
            names(loaded, files),
            [
                ("cron.service", "enabled"),
                ("getty@.service", "enabled"),
                ("dev-sda.device", ""),
            ]
        );
    }

    #[test]
    fn what_systemd_shows_is_read() {
        let text = "MainPID=70\nResult=success\nMemoryCurrent=212992\nId=cron.service\n\
            WantedBy=multi-user.target\nRequiredBy=\nTriggeredBy=\nDescription=Cron = siempre\n\
            LoadState=loaded\nActiveState=active\nSubState=running\n\
            FragmentPath=/usr/lib/systemd/system/cron.service\nUnitFileState=enabled\n\
            ActiveEnterTimestamp=Sat 2027-01-02 05:16:30 UTC\nTransient=no\n\n\
            Id=nada.service\nLoadState=not-found\nActiveState=inactive\n\n\
            NextElapseUSecRealtime=Sat 2027-01-02 17:58:15 UTC\nId=x.timer\nLoadState=loaded\n\
            MemoryCurrent=[not set]\nActiveState=failed\nResult=exit-code\nActiveEnterTimestamp=\n\n\
            Id=cron.service\nLoadState=loaded\n";
        let units = shown(text);
        let [cron, timer] = &units[..] else {
            panic!("{units:?}");
        };
        assert_eq!(
            (cron.pid, cron.memory, cron.since.as_str()),
            (70, 212_992, "2027-01-02 05:16")
        );
        assert_eq!(cron.description, "Cron = siempre");
        assert_eq!(cron.is_enabled(), Some(true));
        assert!(cron.is_active() && cron.source().is_some() && !cron.is_own(Scope::System));
        assert_eq!((timer.next.as_str(), timer.memory), ("2027-01-02 17:58", 0));
        assert_eq!((timer.result.as_str(), timer.source()), ("exit-code", None));
    }

    #[test]
    fn only_its_own_complaints_are_shown() {
        let text = "Configuration file /r/u/x.timer is marked world-writable. Please remove.\n\
            /r/u/x.timer:5: Failed to parse calendar specification, ignoring: nunca\n\
            /usr/lib/systemd/system/otra.service:3: Unknown key\n\
            x.timer: Timer unit lacks value setting. Refusing.\n";
        assert_eq!(
            complaints(text, "x.timer", Path::new("/r/u")),
            [
                "x.timer:5: Failed to parse calendar specification, ignoring: nunca",
                "x.timer: Timer unit lacks value setting. Refusing.",
            ]
        );
    }

    /// Un `systemctl` que anota lo que le piden.
    fn helper(home: &Path) -> Helper {
        use std::os::unix::fs::PermissionsExt;
        let stub = home.join("systemctl");
        fs::write(
            &stub,
            "#!/bin/sh\necho \"$*\" >>\"$HOME/calls\"\n\
             case \"$*\" in *falla*) echo 'Unit falla.service not loaded.'; exit 5 ;; esac\n",
        )
        .unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/change-units");
        let path = format!("{}:/usr/bin:/bin", home.display());
        let mut command = Command::new("sh");
        command
            .arg(tool)
            .arg("--user")
            .env("HOME", home)
            .env("PATH", path)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("PKEXEC_UID");
        Helper::run(&mut command).unwrap().unwrap()
    }

    #[test]
    fn the_helper_changes_only_what_it_should() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".config/systemd/user");
        let mut helper = helper(home.path());
        let mut ask = |lines: &str| helper.ask(lines).unwrap();
        let text = "[Unit]\n# uno \\\n  dos\nDescription=a %n ñ";
        assert_eq!(ask(&format!("write a.service 4\n{text}\n")), Ok(()));
        let written = fs::read_to_string(folder.join("a.service")).unwrap();
        assert_eq!(written, format!("{text}\n"));
        assert_eq!(ask("start a.service\n"), Ok(()));
        assert_eq!(
            ask("start falla.service\n"),
            Err("Unit falla.service not loaded.".into())
        );
        // Ni rutas, ni comodines, ni opciones, ni otros archivos.
        for bad in ["../a.service", "*.service", "--force", "a.conf", ".service"] {
            assert!(ask(&format!("start {bad}\n")).is_err(), "{bad}");
            assert!(ask(&format!("write {bad} 1\nx\n")).is_err(), "{bad}");
        }
        // Un enlace no se reemplaza ni se borra: lleva a otro lado.
        let other = home.path().join("otro");
        fs::write(&other, "intacto").unwrap();
        std::os::unix::fs::symlink(&other, folder.join("b.service")).unwrap();
        assert!(ask("write b.service 1\nx\n").is_err());
        assert!(ask("delete b.service\n").is_err());
        assert_eq!(fs::read_to_string(&other).unwrap(), "intacto");
        assert_eq!(ask("delete a.service\n"), Ok(()));
        assert!(!folder.join("a.service").exists());
        let calls = fs::read_to_string(home.path().join("calls")).unwrap();
        let calls: Vec<&str> = calls.lines().collect();
        assert_eq!(
            calls,
            [
                "--user --no-ask-password daemon-reload",
                "--user --no-ask-password start -- a.service",
                "--user --no-ask-password start -- falla.service",
                "--user --no-ask-password disable --now -- a.service",
                "--user --no-ask-password daemon-reload",
                "--user --no-ask-password reset-failed -- a.service",
            ]
        );
    }
}
