//! Instala, actualiza y quita paquetes con el gestor de la distribución.
//!
//! Averiguar qué va a cambiar no necesita permisos. El cambio lo hace `change-packages` como root, y
//! `pkexec` pide la contraseña.

use std::{
    fs::{self, File},
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use wlwm_xdg::launch::is_installed;

/// Los paquetes de este escritorio. Quitarlos desde adentro lo dejaría a medias.
const OWN: [&str; 2] = ["wlwm", "wlwm-bin"];
/// Vueltas como mucho al buscar lo que depende de un paquete de rpm.
const ROUNDS: usize = 20;
/// Los programas que corren como root. La regla de polkit los nombra por su ruta.
const CHANGE: &str = "/usr/lib/wlwm/change-packages";
pub const REFRESH: &str = "/usr/lib/wlwm/refresh-packages";
/// Cada cuánto se mira el avance.
const GLANCE: Duration = Duration::from_millis(300);
/// Lo que devuelve `pkexec` si se cerró el cuadro de la contraseña, y si no pudo pedirla.
pub const DISMISSED: i32 = 126;
pub const REFUSED: i32 = 127;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Apt,
    Pacman,
    Dnf,
    Yum,
    Zypper,
}

impl Manager {
    /// Puede haber más de uno instalado: vale el primero que conoce el archivo.
    const ALL: [Self; 5] = [Self::Apt, Self::Pacman, Self::Dnf, Self::Yum, Self::Zypper];

    fn program(self) -> &'static str {
        match self {
            Self::Apt => "apt-get",
            Self::Pacman => "pacman",
            Self::Dnf => "dnf",
            Self::Yum => "yum",
            Self::Zypper => "zypper",
        }
    }

    /// Como lo conocen los programas que corren como root.
    pub fn name(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            other => other.program(),
        }
    }

    /// El de esta distribución. Puede haber otro instalado, pero sin paquetes.
    pub fn detect() -> Option<Self> {
        let filled = |path: &str| fs::metadata(path).is_ok_and(|data| data.len() > 0);
        let any = |path: &str| fs::read_dir(path).is_ok_and(|mut found| found.next().is_some());
        let used = |manager: &Self| {
            let has = match manager {
                Self::Apt => filled("/var/lib/dpkg/status"),
                Self::Pacman => any("/var/lib/pacman/local"),
                _ => true,
            };
            has && is_installed(manager.program())
        };
        // openSUSE también ofrece dnf, sin sus repositorios.
        let order = [Self::Apt, Self::Pacman, Self::Zypper, Self::Dnf, Self::Yum];
        order.into_iter().find(used)
    }

    /// El paquete que trae un archivo.
    fn owner(self, file: &Path) -> io::Result<Option<String>> {
        let (program, options): (_, &[&str]) = match self {
            Self::Apt => ("dpkg-query", &["-S"]),
            Self::Pacman => ("pacman", &["-Qqo"]),
            Self::Dnf | Self::Yum | Self::Zypper => ("rpm", &["-qf", "--qf", "%{NAME}\\n"]),
        };
        let output = ask(Command::new(program).args(options).arg(file))?;
        if !output.success {
            return Ok(None);
        }
        Ok(match self {
            Self::Apt => dpkg_owner(&output.text, file),
            _ => output.text.lines().next().map(str::to_owned),
        })
    }

    /// Lo que se quita junto con unos paquetes: los que dependen de ellos, y los que quedan sin uso.
    fn with(self, packages: &[String]) -> Result<(Vec<String>, Vec<String>), Problem> {
        let (mut dependents, mut unused) = match self {
            Self::Apt => {
                let output = ask(Command::new("apt-get").args(["-s", "remove"]).args(packages))?;
                if !output.success {
                    return Err(output.problem());
                }
                (simulated(&output.text).1, Vec::new())
            }
            Self::Pacman => {
                let names = |options: &str| -> Result<Vec<String>, Problem> {
                    let options = [options, "--print", "--print-format", "%n"];
                    let output = ask(Command::new("pacman").args(options).args(packages))?;
                    if !output.success {
                        return Err(output.problem());
                    }
                    Ok(output.text.lines().map(str::to_owned).collect())
                };
                // `c`, en cascada: también los que dependen. `s`: además, lo que queda sin uso.
                let dependents = names("-Rc")?;
                let mut unused = names("-Rsc")?;
                unused.retain(|name| !dependents.contains(name));
                (dependents, unused)
            }
            Self::Dnf => {
                let options = ["-C", "--assumeno", "remove"];
                let output = ask(Command::new("dnf").args(options).args(packages))?;
                match removed(&output.text) {
                    Some(found) => found,
                    // Sin la caché de la persona, dnf no arma la tabla: se pregunta a rpm.
                    None => (rpm_dependents(packages)?, Vec::new()),
                }
            }
            Self::Yum | Self::Zypper => (rpm_dependents(packages)?, Vec::new()),
        };
        let asked = |other: &str| packages.iter().any(|package| short(other) == short(package));
        for list in [&mut dependents, &mut unused] {
            list.retain(|other| !asked(other));
            list.sort();
            list.dedup();
        }
        Ok((dependents, unused))
    }
}

/// Los que dependen y los que quedan sin uso, de la tabla que dnf 5 muestra antes de quitar.
fn removed(text: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (mut dependents, mut unused) = (Vec::new(), Vec::new());
    let mut section = None;
    let mut found = false;
    for line in text.lines() {
        if line.starts_with("Transaction Summary") {
            break;
        }
        if line.ends_with(':') && !line.starts_with(' ') {
            section = Some(line);
            found |= line.starts_with("Removing");
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let (Some(section), [name, _, _, ..]) = (section, words.as_slice()) else {
            continue;
        };
        if section.starts_with("Removing dependent") {
            dependents.push((*name).to_owned());
        } else if section.starts_with("Removing unused") {
            unused.push((*name).to_owned());
        }
    }
    found.then_some((dependents, unused))
}

/// Por qué no se puede hacer un cambio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Ningún gestor conocido lo instaló. Lleva su nombre y su archivo.
    NotAPackage(String, PathBuf),
    /// Se iría también este escritorio.
    Desktop,
    /// No hay con qué pedir la contraseña.
    NoPassword,
    /// Contraseña equivocada, o un usuario que no administra el equipo.
    Denied,
    Failed(String),
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// Un paquete de un cambio, con las versiones que se conocen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    pub name: String,
    pub old: String,
    pub new: String,
}

/// Lo que se va a hacer. O quita, o instala y actualiza.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub manager: Manager,
    /// Lo que se eligió quitar, como se muestra.
    pub chosen: Vec<String>,
    /// Sus paquetes.
    pub remove: Vec<String>,
    pub install: Vec<Step>,
    pub upgrade: Vec<Step>,
    /// Lo que hace falta para eso.
    pub needed: Vec<Step>,
    /// Los otros paquetes que se van. Al quitar, los que dependen de lo elegido.
    pub gone: Vec<String>,
    /// Al quitar, lo que queda sin uso y también se va.
    pub unused: Vec<String>,
    /// El gestor no dijo todo lo que cambia.
    pub vague: bool,
}

impl Plan {
    pub fn new(manager: Manager) -> Self {
        Self {
            manager,
            chosen: Vec::new(),
            remove: Vec::new(),
            install: Vec::new(),
            upgrade: Vec::new(),
            needed: Vec::new(),
            gone: Vec::new(),
            unused: Vec::new(),
            vague: false,
        }
    }

    fn arguments<'a>(&'a self) -> Vec<&'a str> {
        let mut words = vec![self.manager.name()];
        if !self.gone.is_empty() && self.remove.is_empty() {
            words.push("--replace");
        }
        let names = |steps: &'a [Step]| steps.iter().map(|step| step.name.as_str()).collect();
        let parts: [(&str, Vec<&str>); 3] = [
            ("--remove", self.remove.iter().map(String::as_str).collect()),
            ("--install", names(&self.install)),
            ("--upgrade", names(&self.upgrade)),
        ];
        for (order, packages) in parts {
            if !packages.is_empty() {
                words.push(order);
                words.extend(packages);
            }
        }
        words
    }

    /// Cuántos paquetes cambian.
    fn total(&self) -> usize {
        let added = self.install.len() + self.upgrade.len() + self.needed.len();
        added + self.remove.len() + self.gone.len() + self.unused.len()
    }
}

/// Cómo va un cambio.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Progress {
    /// Lo último que dijo el gestor.
    pub line: String,
    /// De 0 a 1.
    pub part: f32,
}

/// Lee el avance de la salida del gestor. apt desempaqueta y configura cada paquete por separado.
fn progress(text: &str, plan: &Plan) -> Progress {
    let lines = || {
        text.split(['\n', '\r'])
            .map(str::trim)
            .filter(|line| !line.is_empty())
    };
    let line = lines().next_back().unwrap_or_default();
    let verbs: &[&str] = match plan.manager {
        Manager::Apt => &["Unpacking ", "Setting up ", "Removing "],
        Manager::Pacman => &["installing ", "upgrading ", "removing ", "reinstalling "],
        _ => &["Installing ", "Upgrading ", "Removing ", "Erasing "],
    };
    let steps = match plan.manager {
        Manager::Apt if plan.remove.is_empty() => 2 * plan.total() - plan.gone.len(),
        _ => plan.total(),
    };
    let done = lines().filter(|line| {
        // dnf 5 escribe adelante «[2/7] ».
        let line = line
            .strip_prefix('[')
            .and_then(|rest| Some(rest.split_once("] ")?.1))
            .unwrap_or(line);
        verbs.iter().any(|verb| line.starts_with(verb)) && !line.ends_with(':')
    });
    Progress {
        line: line.to_owned(),
        part: (done.count() as f32 / steps.max(1) as f32).min(1.0),
    }
}

pub struct Output {
    pub success: bool,
    pub text: String,
    pub errors: String,
}

impl Output {
    fn both(&self) -> String {
        format!("{}\n{}", self.text, self.errors)
    }

    pub fn problem(&self) -> Problem {
        Problem::Failed(reason(&self.both()))
    }
}

/// Ejecuta algo que solo consulta, con la salida en inglés para poder leerla.
pub fn ask(command: &mut Command) -> io::Result<Output> {
    let output = command.env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output()?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ok(Output {
        success: output.status.success(),
        text: text(&output.stdout),
        errors: text(&output.stderr),
    })
}

/// Sin la arquitectura que agrega dpkg: `hola:amd64` → `hola`.
pub fn short(package: &str) -> &str {
    package.split(':').next().unwrap_or(package)
}

/// El renglón que explica un error: el que dice qué choca con qué, el último que dice ser un error, o
/// el último.
pub fn reason(text: &str) -> String {
    let lines = || text.lines().map(str::trim).filter(|line| !line.is_empty());
    let is_clash = |line: &&str| line.starts_with("Problem") || line.ends_with("are in conflict");
    let is_error = |line: &&str| line.starts_with("E: ") || line.to_lowercase().starts_with("error");
    let line = lines()
        .rfind(is_clash)
        .or_else(|| lines().rfind(is_error))
        .or_else(|| lines().next_back());
    line.unwrap_or_default().to_owned()
}

/// `uno, otro:amd64: /ruta`, uno por renglón.
fn dpkg_owner(text: &str, file: &Path) -> Option<String> {
    let file = file.to_str()?;
    text.lines()
        .filter(|line| !line.starts_with("diversion "))
        .filter_map(|line| line.strip_suffix(file)?.strip_suffix(": "))
        .find_map(|owners| owners.split(", ").next())
        .map(str::to_owned)
}

/// Lo que apt instalaría y lo que quitaría, de su simulación:
///
/// `Inst hola [2.10-3] (2.12-1 Debian:13/stable [amd64])`, `Remv chau [1.0]`
fn simulated(text: &str) -> (Vec<Step>, Vec<String>) {
    let (mut added, mut gone) = (Vec::new(), Vec::new());
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Remv ") {
            gone.extend(rest.split(' ').next().map(str::to_owned));
        } else if let Some(rest) = line.strip_prefix("Inst ") {
            let (before, after) = rest.split_once('(').unwrap_or((rest, ""));
            let mut words = before.split_whitespace();
            added.push(Step {
                name: words.next().unwrap_or_default().to_owned(),
                old: words
                    .next()
                    .unwrap_or_default()
                    .trim_matches(['[', ']'])
                    .to_owned(),
                new: after.split(' ').next().unwrap_or_default().to_owned(),
            });
        }
    }
    (added, gone)
}

/// Lo mismo, de la tabla que dnf 5 muestra antes de preguntar.
fn tabled(text: &str) -> (Vec<Step>, Vec<String>) {
    let (mut added, mut gone): (Vec<Step>, Vec<String>) = (Vec::new(), Vec::new());
    let mut removing = None;
    for line in text.lines() {
        if line.starts_with("Transaction Summary") {
            break;
        }
        if line.ends_with(':') && !line.starts_with(' ') {
            removing = Some(line.starts_with("Removing"));
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match (removing, words.as_slice()) {
            (Some(_), ["replacing", name, _, version, ..]) => match added.last_mut() {
                Some(step) if step.name == *name => (*version).clone_into(&mut step.old),
                _ => gone.push((*name).to_owned()),
            },
            (Some(true), [name, _, _, ..]) => gone.push((*name).to_owned()),
            (Some(false), [name, _, version, ..]) => added.push(Step {
                name: (*name).to_owned(),
                new: (*version).to_owned(),
                ..Step::default()
            }),
            _ => {}
        }
    }
    (added, gone)
}

/// Lo que reemplazan unos paquetes de Arch: `Replaces        : uno  dos`.
fn replaced(text: &str) -> Vec<String> {
    let names = text.lines().filter_map(|line| {
        let (field, names) = line.split_once(':')?;
        (field.trim_end() == "Replaces").then(|| names.split_whitespace())
    });
    // Puede pedir una versión: `hola<2`.
    let bare = |name: &str| name.split(['<', '>', '=']).next().map(str::to_owned);
    names
        .flatten()
        .filter(|name| *name != "None")
        .filter_map(bare)
        .collect()
}

/// `libzypp >= 17.38 is needed by (installed) zypper-1.14.103-1.1.x86_64`
fn rpm_needed(text: &str) -> Vec<&str> {
    let mut names: Vec<_> = text
        .lines()
        .filter_map(|line| Some(line.split_once(" is needed by (installed) ")?.1.trim()))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// rpm nombra solo a los que dependen directamente, así que se pregunta de nuevo con ellos.
fn rpm_dependents(packages: &[String]) -> Result<Vec<String>, Problem> {
    let mut all = packages.to_vec();
    for _ in 0..ROUNDS {
        let output = ask(Command::new("rpm").args(["-e", "--test"]).args(&all))?;
        let errors = output.both();
        let needed = rpm_needed(&errors);
        if needed.is_empty() {
            if output.success {
                return Ok(all);
            }
            return Err(output.problem());
        }
        let names = ask(Command::new("rpm")
            .args(["-q", "--qf", "%{NAME}\\n"])
            .args(needed))?;
        let before = all.len();
        for name in names.text.lines() {
            if !all.iter().any(|other| other == name) {
                all.push(name.to_owned());
            }
        }
        if !names.success || all.len() == before {
            return Err(output.problem());
        }
    }
    Err(Problem::Failed(format!("rpm: {}", packages.join(" "))))
}

fn is_own(package: &str) -> bool {
    OWN.contains(&short(package))
}

/// Un programa o un paquete que se quiere quitar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Como se muestra.
    pub name: String,
    /// Los lugares donde puede estar su `.desktop`: el que se usa puede ser una copia de la persona.
    /// Vacío si `name` es el de un paquete.
    pub files: Vec<PathBuf>,
}

/// El paquete que trae un programa, y el gestor que lo instaló.
fn owner(files: &[PathBuf]) -> Option<(Manager, String)> {
    let installed = Manager::ALL
        .into_iter()
        .filter(|manager| is_installed(manager.program()));
    installed
        .flat_map(|manager| files.iter().map(move |file| (manager, file)))
        // Puede estar el gestor y no lo que consulta su base, como apt sin dpkg.
        .find_map(|(manager, file)| Some((manager, manager.owner(file).ok()??)))
}

/// Qué se quitaría para desinstalar unos programas.
pub fn plan_removal(targets: &[Target]) -> Result<Plan, Problem> {
    let mut manager = None;
    let mut remove = Vec::new();
    for target in targets {
        let missing = || {
            let file = target.files.first().cloned().unwrap_or_default();
            Problem::NotAPackage(target.name.clone(), file)
        };
        let (found, package) = if target.files.is_empty() {
            (Manager::detect().ok_or_else(missing)?, target.name.clone())
        } else {
            owner(&target.files).ok_or_else(missing)?
        };
        if *manager.get_or_insert(found) != found {
            return Err(missing());
        }
        // Un paquete puede traer varios programas.
        if !remove.contains(&package) {
            remove.push(package);
        }
    }
    let Some(manager) = manager else {
        return Err(Problem::Failed(String::new()));
    };
    let (gone, unused) = manager.with(&remove)?;
    if remove
        .iter()
        .chain(&gone)
        .chain(&unused)
        .any(|package| is_own(package))
    {
        return Err(Problem::Desktop);
    }
    Ok(Plan {
        chosen: targets.iter().map(|target| target.name.clone()).collect(),
        remove,
        gone,
        unused,
        ..Plan::new(manager)
    })
}

/// Qué cambiaría para instalar y actualizar unos paquetes. En Arch se actualiza todo junto.
pub fn plan_change(manager: Manager, install: &[String], upgrade: &[String]) -> Result<Plan, Problem> {
    let mut vague = false;
    let (added, mut gone) = match manager {
        Manager::Apt => {
            let output = ask(Command::new("apt-get")
                .args(["-s", "-q", "install"])
                .args(install)
                .args(upgrade))?;
            if !output.success {
                return Err(output.problem());
            }
            simulated(&output.text)
        }
        Manager::Pacman => pacman_change(install)?,
        Manager::Dnf => {
            let mut all = (Vec::new(), Vec::new());
            for (order, packages) in [("upgrade", upgrade), ("install", install)] {
                if packages.is_empty() {
                    continue;
                }
                // Con la lista que se está mostrando, sin volver a bajarla.
                let options = ["-C", "--assumeno", order];
                let output = ask(Command::new("dnf").args(options).args(packages))?;
                let (added, gone) = tabled(&output.text);
                if added.is_empty() && !output.success {
                    // dnf 4 no dice nada sin ser root.
                    if !output.both().contains("superuser") {
                        return Err(output.problem());
                    }
                    vague = true;
                }
                all.0.extend(added);
                all.1.extend(gone);
            }
            all
        }
        Manager::Yum | Manager::Zypper => return Err(Problem::Failed(manager.name().to_owned())),
    };
    if gone.iter().any(|package| is_own(package)) {
        return Err(Problem::Desktop);
    }
    gone.sort();
    gone.dedup();
    Ok(sort_out(manager, added, gone, (install, upgrade), vague))
}

/// Separa lo que se pidió de lo que hace falta para eso.
fn sort_out(
    manager: Manager,
    added: Vec<Step>,
    gone: Vec<String>,
    (install, upgrade): (&[String], &[String]),
    vague: bool,
) -> Plan {
    let mut plan = Plan {
        gone,
        vague,
        ..Plan::new(manager)
    };
    for step in added {
        let known = |list: &[String]| list.contains(&step.name);
        if known(install) {
            plan.install.push(step);
        } else if known(upgrade) || (manager == Manager::Pacman && !step.old.is_empty()) {
            plan.upgrade.push(step);
        } else if !plan.needed.contains(&step) {
            plan.needed.push(step);
        }
    }
    // Lo que el gestor no nombró va igual en el pedido.
    for (asked, steps) in [(install, &mut plan.install), (upgrade, &mut plan.upgrade)] {
        for name in asked {
            if !steps.iter().any(|step| step.name == *name) {
                steps.push(Step {
                    name: name.clone(),
                    ..Step::default()
                });
            }
        }
    }
    plan
}

/// Dónde está la lista de paquetes de Arch que trajo `refresh-packages`.
pub fn pacman_base() -> Vec<&'static str> {
    const COPY: &str = "/var/cache/wlwm/pacman";
    let copied = fs::read_dir(Path::new(COPY).join("sync")).is_ok_and(|mut found| found.next().is_some());
    if copied {
        vec!["--dbpath", COPY]
    } else {
        Vec::new()
    }
}

fn pacman_change(install: &[String]) -> Result<(Vec<Step>, Vec<String>), Problem> {
    let base = pacman_base();
    let output = ask(Command::new("pacman")
        .args([
            "-Su",
            "--needed",
            "--noconfirm",
            "--print",
            "--print-format",
            "%n %v",
        ])
        .args(&base)
        .args(install))?;
    if !output.success {
        return Err(output.problem());
    }
    let installed = ask(Command::new("pacman").arg("-Q"))?;
    let installed: Vec<(&str, &str)> = pairs(&installed.text).collect();
    let added: Vec<Step> = pairs(&output.text)
        .map(|(name, version)| Step {
            name: name.to_owned(),
            old: installed
                .iter()
                .find(|(other, _)| *other == name)
                .map_or_else(String::new, |(_, version)| (*version).to_owned()),
            new: version.to_owned(),
        })
        .collect();
    let new: Vec<&str> = added
        .iter()
        .filter(|step| step.old.is_empty())
        .map(|step| step.name.as_str())
        .collect();
    let mut gone = Vec::new();
    if !new.is_empty() {
        let details = ask(Command::new("pacman").arg("-Si").args(&base).args(new))?;
        gone = replaced(&details.text);
        gone.retain(|name| installed.iter().any(|(other, _)| other == name));
    }
    Ok((added, gone))
}

/// `nombre versión`, uno por renglón.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.trim().split_once(' '))
}

/// Ejecuta como root uno de los programas de wlwm. `false` si se cerró el cuadro de la contraseña.
///
/// La salida va a un archivo: así queda completa si algo falla.
pub fn elevate(
    program: &str,
    arguments: &[&str],
    log: &Path,
    mut told: impl FnMut(&str),
) -> Result<bool, Problem> {
    if !is_installed("pkexec") {
        return Err(Problem::NoPassword);
    }
    if !Path::new(program).exists() {
        return Err(Problem::Failed(format!(
            "{program}: {}",
            io::Error::from(io::ErrorKind::NotFound)
        )));
    }
    if let Some(folder) = log.parent() {
        fs::create_dir_all(folder)?;
    }
    let output = File::create(log)?;
    let read = || String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    let mut child = Command::new("pkexec")
        // Sin agente pediría la contraseña en la terminal desde la que se abrió el panel.
        .arg("--disable-internal-agent")
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .process_group(0)
        .spawn()?;
    let mut size = 0;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(GLANCE);
        let now = fs::metadata(log).map_or(0, |data| data.len());
        if now != size {
            size = now;
            told(&read());
        }
    };
    if status.success() {
        return Ok(true);
    }
    let text = read();
    match status.code() {
        Some(DISMISSED) => Ok(false),
        Some(REFUSED) if text.contains("No authentication agent") => Err(Problem::NoPassword),
        Some(REFUSED) if text.contains("Not authorized") => Err(Problem::Denied),
        _ => Err(Problem::Failed(reason(&text))),
    }
}

/// Hace el cambio, y avisa cómo va. `false` si se cerró el cuadro de la contraseña.
pub fn change(plan: &Plan, log: &Path, mut told: impl FnMut(Progress)) -> Result<bool, Problem> {
    elevate(CHANGE, &plan.arguments(), log, |text| told(progress(text, plan)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(name: &str, old: &str, new: &str) -> Step {
        let [name, old, new] = [name, old, new].map(String::from);
        Step { name, old, new }
    }

    #[test]
    fn the_owner_is_the_one_of_that_file() {
        let file = Path::new("/usr/share/applications/hola.desktop");
        let text = "\
diversion by otro from: /usr/share/applications/hola.desktop
ajeno: /usr/share/applications/hola.desktop.bak
hola:amd64, hola-data: /usr/share/applications/hola.desktop
";
        assert_eq!(dpkg_owner(text, file).as_deref(), Some("hola:amd64"));
        assert_eq!(dpkg_owner("ajeno: /usr/share/otro\n", file), None);
        assert_eq!(short("hola:amd64"), "hola");
    }

    #[test]
    fn what_goes_away_is_read_from_each_manager() {
        let dnf = "\
Package         Arch   Version  Repository      Size
Removing:
 hola           noarch 1-1      @System      0.0   B
Removing dependent packages:
 usa-hola       noarch 1-1      @System      0.0   B
Removing unused dependencies:
 hola-datos     noarch 1-1      @System      0.0   B

Transaction Summary:
 Removing:      3 packages
";
        let found = (vec!["usa-hola".to_owned()], vec!["hola-datos".to_owned()]);
        assert_eq!(removed(dnf), Some(found));
        assert_eq!(removed("No match for argument: hola\n"), None);
        let rpm = "\
error: Failed dependencies:
\tlibzypp >= 17.38.19 is needed by (installed) zypper-1.14.103-1.1.x86_64
\tlibzypp.so.1735()(64bit) is needed by (installed) zypper-1.14.103-1.1.x86_64
";
        assert_eq!(rpm_needed(rpm), ["zypper-1.14.103-1.1.x86_64"]);
        let details =
            "Name            : sucesor\nReplaces        : antiguo  otro<2\nReplaces        : None\n";
        assert_eq!(replaced(details), ["antiguo", "otro"]);
    }

    #[test]
    fn what_apt_would_do_is_read_from_its_simulation() {
        let text = "\
Reading package lists...
Remv meta [1.0]
Remv lib:i386 [2] [meta ]
Inst nueva-1 (1 Debian:13.1/stable [all])
Inst hola [1:2.10-3] (1:2.12-1 Debian:13.1/stable, Debian:stable-security [amd64]) []
Conf hola (1:2.12-1 Debian:13.1/stable [amd64])
";
        let (added, gone) = simulated(text);
        assert_eq!(
            added,
            [step("nueva-1", "", "1"), step("hola", "1:2.10-3", "1:2.12-1")]
        );
        assert_eq!(gone, ["meta", "lib:i386"]);
    }

    #[test]
    fn what_dnf_would_do_is_read_from_its_table() {
        let text = "\
Package                Arch   Version Repository      Size
Upgrading:
 hola                  noarch 2-1     p           59.0   B
   replacing hola      noarch 1-1     <unknown>   59.0   B
Installing:
 sucesor               noarch 1-1     p           58.0   B
   replacing antiguo   noarch 1-1     <unknown>   58.0   B
Installing dependencies:
 libnueva              noarch 1-1     p           59.0   B
Removing dependent packages:
 chau                  noarch 1-1     <unknown>   55.0   B

Transaction Summary:
 Installing:         1 package
";
        let (added, gone) = tabled(text);
        let new = |name| step(name, "", "1-1");
        assert_eq!(
            added,
            [step("hola", "1-1", "2-1"), new("sucesor"), new("libnueva")]
        );
        assert_eq!(gone, ["antiguo", "chau"]);
    }

    #[test]
    fn the_request_says_only_what_was_asked() {
        let added = vec![
            step("lib", "", "1"),
            step("hola", "", "1"),
            step("chau", "1", "2"),
        ];
        let asked = (
            &["hola".to_owned()][..],
            &["chau".to_owned(), "mudo".to_owned()][..],
        );
        let plan = sort_out(Manager::Apt, added.clone(), Vec::new(), asked, false);
        assert_eq!(plan.needed, [step("lib", "", "1")]);
        assert_eq!(
            plan.arguments().join(" "),
            "apt --install hola --upgrade chau mudo"
        );
        // Arch actualiza también lo que no se marcó.
        let plan = sort_out(
            Manager::Pacman,
            added,
            vec!["viejo".into()],
            (asked.0, &[]),
            false,
        );
        assert_eq!(plan.upgrade, [step("chau", "1", "2")]);
        assert_eq!(
            plan.arguments().join(" "),
            "pacman --replace --install hola --upgrade chau"
        );
        let plan = Plan {
            remove: vec!["hola".into()],
            gone: vec!["hola-datos".into()],
            ..Plan::new(Manager::Zypper)
        };
        assert_eq!(plan.arguments().join(" "), "zypper --remove hola");
    }

    #[test]
    fn the_progress_counts_the_packages_already_done() {
        let plan = |manager| Plan {
            install: vec![step("hola", "", "1")],
            needed: vec![step("lib", "", "1")],
            ..Plan::new(manager)
        };
        let apt =
            "Unpacking lib (1) ...\nUnpacking hola (1) ...\nSetting up lib (1) ...\n(Reading\r(Reading 5%\r";
        let now = progress(apt, &plan(Manager::Apt));
        assert_eq!((now.line.as_str(), now.part), ("(Reading 5%", 0.75));
        let pacman = ":: Processing package changes...\ninstalling lib...\n";
        assert_eq!(progress(pacman, &plan(Manager::Pacman)).part, 0.5);
        let dnf = "Installing:\n[1/4] lib-0:1 100% |\n[3/4] Installing lib-0:1 100% |\n";
        assert_eq!(progress(dnf, &plan(Manager::Dnf)).part, 0.5);
    }

    #[test]
    fn the_reason_is_the_error_and_not_what_follows() {
        let text = "Reading…\nE: Sub-process dpkg returned an error code (1)\nW: otra cosa\n\n";
        assert_eq!(reason(text), "E: Sub-process dpkg returned an error code (1)");
        assert_eq!(reason("uno\ndos\n"), "dos");
        let text = ":: malo-1-1 and hola-1-1 are in conflict\nerror: failed to prepare transaction\n";
        assert_eq!(reason(text), ":: malo-1-1 and hola-1-1 are in conflict");
    }
}
