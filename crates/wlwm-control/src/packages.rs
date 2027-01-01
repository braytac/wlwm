//! Desinstala el paquete de un programa con el gestor de paquetes que lo instaló.
//!
//! Averiguar qué se va a quitar no necesita permisos. Para quitarlo, `pkexec` pide la contraseña.

use std::{
    fs::{self, File},
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use wlwm_xdg::launch::is_installed;

/// Los paquetes de este escritorio. Quitarlos desde adentro lo dejaría a medias.
const OWN: [&str; 2] = ["wlwm", "wlwm-bin"];
/// Vueltas como mucho al buscar lo que depende de un paquete de rpm.
const ROUNDS: usize = 20;
/// Lo que devuelve `pkexec` si se cerró el cuadro de la contraseña, y si no pudo pedirla.
const DISMISSED: i32 = 126;
const REFUSED: i32 = 127;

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

    /// El comando que quita un paquete sin preguntar: eso ya lo hizo el panel.
    fn command(self, package: &str) -> Vec<String> {
        let options: &[&str] = match self {
            // Si otro programa está usando apt, lo espera un poco.
            Self::Apt => &["-y", "-o", "DPkg::Lock::Timeout=60", "remove"],
            Self::Pacman => &["-Rs", "--noconfirm"],
            Self::Dnf | Self::Yum => &["-y", "remove"],
            Self::Zypper => &["--non-interactive", "remove"],
        };
        let words = [self.program()].into_iter().chain(options.iter().copied());
        words.chain([package]).map(String::from).collect()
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

    /// Lo que se quita junto con un paquete.
    fn with(self, package: &str) -> Result<Vec<String>, Problem> {
        let mut all = match self {
            Self::Apt => {
                let output = ask(Command::new("apt-get").args(["-s", "remove", package]))?;
                if !output.success {
                    return Err(output.problem());
                }
                apt_removed(&output.text)
            }
            Self::Pacman => {
                let options = ["-Rs", "--print", "--print-format", "%n", package];
                let output = ask(Command::new("pacman").args(options))?;
                if !output.success {
                    let needed = pacman_needed(&output.both());
                    return Err(if needed.is_empty() {
                        output.problem()
                    } else {
                        Problem::Needed(needed)
                    });
                }
                output.text.lines().map(str::to_owned).collect()
            }
            Self::Dnf | Self::Yum | Self::Zypper => rpm_dependents(package)?,
        };
        all.retain(|other| short(other) != short(package));
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// Por qué no se puede desinstalar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Ningún gestor conocido lo instaló. Lleva su archivo.
    NotAPackage(PathBuf),
    /// Otros paquetes lo necesitan, y este gestor no los quita.
    Needed(Vec<String>),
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

/// Lo que se va a quitar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Nombre del programa, para mostrarlo.
    pub name: String,
    pub package: String,
    pub manager: Manager,
    /// Los otros paquetes que se van con él.
    pub also: Vec<String>,
}

struct Output {
    success: bool,
    text: String,
    errors: String,
}

impl Output {
    fn both(&self) -> String {
        format!("{}\n{}", self.text, self.errors)
    }

    fn problem(&self) -> Problem {
        Problem::Failed(reason(&self.both()))
    }
}

/// Ejecuta algo que solo consulta, con la salida en inglés para poder leerla.
fn ask(command: &mut Command) -> io::Result<Output> {
    let output = command.env("LC_ALL", "C").stdin(Stdio::null()).output()?;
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

/// El renglón que explica un error: el último que dice serlo, o el último.
fn reason(text: &str) -> String {
    let lines = || text.lines().map(str::trim).filter(|line| !line.is_empty());
    let is_error = |line: &&str| line.starts_with("E: ") || line.to_lowercase().starts_with("error");
    let line = lines().rfind(is_error).or_else(|| lines().next_back());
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

/// `Remv hola [2.10-3]`
fn apt_removed(text: &str) -> Vec<String> {
    let names = text
        .lines()
        .filter_map(|line| line.strip_prefix("Remv ")?.split(' ').next());
    names.map(str::to_owned).collect()
}

/// `:: removing zlib breaks dependency 'zlib' required by curl`
fn pacman_needed(text: &str) -> Vec<String> {
    let names = text
        .lines()
        .filter_map(|line| Some(line.split_once("' required by ")?.1.trim().to_owned()));
    let mut names: Vec<_> = names.collect();
    names.sort();
    names.dedup();
    names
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
fn rpm_dependents(package: &str) -> Result<Vec<String>, Problem> {
    let mut all = vec![package.to_owned()];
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
    Err(Problem::Failed(format!("rpm: {package}")))
}

/// Qué se quitaría para desinstalar un programa. `files` son los lugares donde puede estar su
/// `.desktop`: el que se usa puede ser una copia de la persona.
pub fn plan(name: &str, files: &[PathBuf]) -> Result<Plan, Problem> {
    for manager in Manager::ALL {
        if !is_installed(manager.program()) {
            continue;
        }
        for file in files {
            // Puede estar el gestor y no lo que consulta su base, como apt sin dpkg.
            let Ok(Some(package)) = manager.owner(file) else {
                continue;
            };
            let also = manager.with(&package)?;
            let own = |package: &str| OWN.contains(&short(package));
            if own(&package) || also.iter().any(|other| own(other)) {
                return Err(Problem::Desktop);
            }
            return Ok(Plan {
                name: name.to_owned(),
                package,
                manager,
                also,
            });
        }
    }
    Err(Problem::NotAPackage(files.first().cloned().unwrap_or_default()))
}

/// Desinstala. `false` si se cerró el cuadro de la contraseña.
///
/// La salida va a un archivo: así queda completa si algo falla.
pub fn remove(plan: &Plan, log: &Path) -> Result<bool, Problem> {
    if !is_installed("pkexec") {
        return Err(Problem::NoPassword);
    }
    if let Some(folder) = log.parent() {
        fs::create_dir_all(folder)?;
    }
    let output = File::create(log)?;
    let status = Command::new("pkexec")
        // Sin agente pediría la contraseña en la terminal desde la que se abrió el panel.
        .arg("--disable-internal-agent")
        .args(plan.manager.command(&plan.package))
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .process_group(0)
        .status()?;
    if status.success() {
        return Ok(true);
    }
    let text = fs::read_to_string(log).unwrap_or_default();
    match status.code() {
        Some(DISMISSED) => Ok(false),
        Some(REFUSED) if text.contains("No authentication agent") => Err(Problem::NoPassword),
        Some(REFUSED) if text.contains("Not authorized") => Err(Problem::Denied),
        _ => Err(Problem::Failed(reason(&text))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let apt = "Reading package lists...\nRemv meta [1.0]\nRemv lib:i386 [2] [meta ]\nInst otro\n";
        assert_eq!(apt_removed(apt), ["meta", "lib:i386"]);
        let pacman = "\
error: failed to prepare transaction (could not satisfy dependencies)
:: removing zlib breaks dependency 'zlib' required by curl
:: removing zlib breaks dependency 'libz.so=1-64' required by curl
:: removing zlib breaks dependency 'zlib' required by binutils
";
        assert_eq!(pacman_needed(pacman), ["binutils", "curl"]);
        let rpm = "\
error: Failed dependencies:
\tlibzypp >= 17.38.19 is needed by (installed) zypper-1.14.103-1.1.x86_64
\tlibzypp.so.1735()(64bit) is needed by (installed) zypper-1.14.103-1.1.x86_64
";
        assert_eq!(rpm_needed(rpm), ["zypper-1.14.103-1.1.x86_64"]);
    }

    #[test]
    fn the_reason_is_the_error_and_not_what_follows() {
        let text = "Reading…\nE: Sub-process dpkg returned an error code (1)\nW: otra cosa\n\n";
        assert_eq!(reason(text), "E: Sub-process dpkg returned an error code (1)");
        assert_eq!(reason("uno\ndos\n"), "dos");
    }

    #[test]
    fn each_manager_removes_without_asking() {
        let command = |manager: Manager| manager.command("hola").join(" ");
        assert_eq!(
            Manager::ALL.map(command),
            [
                "apt-get -y -o DPkg::Lock::Timeout=60 remove hola",
                "pacman -Rs --noconfirm hola",
                "dnf -y remove hola",
                "yum -y remove hola",
                "zypper --non-interactive remove hola",
            ]
        );
    }
}
