//! Qué paquetes hay: los que ofrecen los repositorios configurados y los que están instalados.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::SystemTime,
};

use crate::packages::{Manager, Problem, REFRESH, ask, elevate, pacman_base, pairs, short};

/// Separa los campos de lo que se le pide a cada gestor.
const TAB: char = '\t';

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Package {
    pub name: String,
    pub summary: String,
    /// Vacía si no está instalado.
    pub installed: String,
    /// La de los repositorios. Vacía si está instalado y al día.
    pub available: String,
    /// Lo que ocupa instalado, en bytes. Cero si no está instalado o no se sabe.
    pub size: u64,
    /// Una biblioteca, o algo para desarrollar: no es un programa.
    pub library: bool,
}

impl Package {
    pub fn is_installed(&self) -> bool {
        !self.installed.is_empty()
    }

    pub fn is_upgradable(&self) -> bool {
        self.is_installed() && !self.available.is_empty()
    }
}

/// Los paquetes de los repositorios y los instalados, por nombre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub manager: Manager,
    pub list: Vec<Package>,
    /// Cuándo se trajo la lista, si se sabe.
    pub refreshed: Option<SystemTime>,
}

/// Lo instalado.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inventory {
    pub list: Vec<Package>,
    /// El paquete de cada programa, por el id del programa.
    pub owners: HashMap<String, String>,
}

impl Inventory {
    pub fn package(&self, name: &str) -> Option<&Package> {
        let found = self
            .list
            .binary_search_by(|package| package.name.as_str().cmp(name));
        self.list.get(found.ok()?)
    }
}

/// Terminaciones de lo que no es un programa.
const LIBRARY_ENDS: [&str; 13] = [
    "-dev",
    "-devel",
    "-headers",
    "-dbg",
    "-dbgsym",
    "-debuginfo",
    "-debugsource",
    "-doc",
    "-docs",
    "-libs",
    "-static",
    "-javadoc",
    "-src",
];
/// Comienzos de las bibliotecas de cada lenguaje y de los idiomas de un programa.
const LIBRARY_STARTS: [&str; 20] = [
    "lib",
    "python-",
    "python3-",
    "perl-",
    "golang-",
    "rust-",
    "node-",
    "nodejs-",
    "ruby-",
    "rubygem-",
    "haskell-",
    "ghc-",
    "php-",
    "r-cran-",
    "r-bioc-",
    "R-",
    "ocaml-",
    "mingw32-",
    "mingw64-",
    "linux-modules-",
];
/// Programas que empiezan como una biblioteca.
const LIBRE: [&str; 3] = ["libreoffice", "librewolf", "librecad"];
/// Secciones de apt que no tienen programas.
const LIBRARY_SECTIONS: [&str; 18] = [
    "libs",
    "libdevel",
    "oldlibs",
    "debug",
    "introspection",
    "kernel",
    "doc",
    "rust",
    "golang",
    "haskell",
    "perl",
    "ruby",
    "gnu-r",
    "javascript",
    "ocaml",
    "php",
    "localization",
    "translations",
];

fn is_library(name: &str, section: &str) -> bool {
    if LIBRE.iter().any(|known| name.starts_with(known)) {
        return name.contains("-l10n-") || name.contains("-langpack-");
    }
    // La sección puede llevar adelante el componente: `universe/libs`.
    let section = section.rsplit('/').next().unwrap_or(section);
    LIBRARY_SECTIONS.contains(&section)
        || LIBRARY_ENDS.iter().any(|end| name.ends_with(end))
        || LIBRARY_STARTS.iter().any(|start| name.starts_with(start))
        || name.contains("-langpack-")
}

/// Un nombre que `change-packages` acepta.
fn is_valid(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.ends_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._+:@-".contains(c))
}

/// Lo que se lee de un gestor, por nombre.
type Found = HashMap<String, Package>;

fn add<'a>(found: &'a mut Found, name: &str, summary: &str, section: &str) -> Option<&'a mut Package> {
    if !is_valid(name) {
        return None;
    }
    let package = found.entry(name.to_owned()).or_insert_with(|| Package {
        name: name.to_owned(),
        library: is_library(name, section),
        ..Package::default()
    });
    if package.summary.is_empty() {
        summary.trim().clone_into(&mut package.summary);
    }
    Some(package)
}

fn sorted(found: Found) -> Vec<Package> {
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    list
}

/// Los campos de un paquete en `apt-cache dumpavail`. Un renglón que sigue al anterior empieza con un
/// espacio, y un paquete termina en un renglón vacío.
fn read_apt(text: impl BufRead, native: &str, found: &mut Found) {
    let mut fields: [String; 5] = Default::default();
    let names = [
        "Package: ",
        "Version: ",
        "Architecture: ",
        "Section: ",
        "Description",
    ];
    let mut finish = |fields: &mut [String; 5]| {
        let [name, version, architecture, section, summary] = std::mem::take(fields);
        if (architecture == native || architecture == "all")
            && let Some(package) = add(found, &name, &summary, &section)
        {
            package.available = version;
        }
    };
    let mut line = Vec::new();
    let mut text = text;
    loop {
        line.clear();
        // Una descripción puede no ser UTF-8.
        if text.read_until(b'\n', &mut line).unwrap_or_default() == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        if line.is_empty() {
            finish(&mut fields);
        } else if !line.starts_with(' ')
            && let Some(index) = names.iter().position(|name| line.starts_with(name))
            && let Some((field, value)) = line.split_once(": ")
            && field != "Description-md5"
            && fields[index].is_empty()
        {
            value.clone_into(&mut fields[index]);
        }
    }
    finish(&mut fields);
}

/// `nombre - resumen`, en el idioma de la sesión si la distribución lo trae.
fn apt_summaries() -> HashMap<String, String> {
    let output = Command::new("apt-cache")
        .args(["search", "."])
        .stdin(Stdio::null())
        .output();
    let text = output.map_or_else(|_| Vec::new(), |output| output.stdout);
    let text = String::from_utf8_lossy(&text);
    let split = |line: &str| {
        let (name, summary) = line.split_once(" - ")?;
        Some((name.to_owned(), summary.to_owned()))
    };
    text.lines().filter_map(split).collect()
}

fn apt(found: &mut Found) -> Result<(), Problem> {
    let native = ask(Command::new("dpkg").arg("--print-architecture"))?.text;
    let summaries = thread::spawn(apt_summaries);
    let mut child = Command::new("apt-cache")
        .arg("dumpavail")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(output) = child.stdout.take() {
        read_apt(BufReader::new(output), native.trim(), found);
    }
    child.wait()?;
    for (name, summary) in summaries.join().unwrap_or_default() {
        if let Some(package) = found.get_mut(&name) {
            package.summary = summary;
        }
    }
    // La que se ofrece es la que apt instalaría: si es la que está, no hay nada nuevo.
    let held = ask(Command::new("apt-mark").arg("showhold"))?.text;
    for package in installed(Manager::Apt)? {
        if let Some(known) = found.get_mut(&package.name) {
            let kept = held.lines().any(|name| short(name) == package.name);
            if kept || known.available == package.installed {
                known.available.clear();
            }
            known.installed = package.installed;
            known.size = package.size;
        } else {
            found.insert(package.name.clone(), package);
        }
    }
    Ok(())
}

/// `repositorio/nombre versión (grupos) [installed]` y, debajo, el resumen con sangría.
fn read_pacman(text: &str, found: &mut Found, set: impl Fn(&mut Package, &str)) {
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((name, rest)) = line.split_once('/').and_then(|(_, rest)| rest.split_once(' ')) else {
            continue;
        };
        let summary = lines.next_if(|line| line.starts_with(' ')).unwrap_or_default();
        // Puede estar en dos repositorios: vale el primero, como al instalar.
        let known = found.contains_key(name);
        if !known && let Some(package) = add(found, name, summary, "") {
            set(package, rest.split(' ').next().unwrap_or_default());
        }
    }
}

fn pacman(found: &mut Found) -> Result<(), Problem> {
    let base = pacman_base();
    let text = ask(Command::new("pacman").arg("-Ss").args(&base))?.text;
    read_pacman(&text, found, |package, version| {
        version.clone_into(&mut package.available)
    });
    let newer = ask(Command::new("pacman").arg("-Qu").args(&base))?.text;
    settle(found, installed(Manager::Pacman)?, &pacman_newer(&newer));
    Ok(())
}

/// `hola 1-1 -> 2-1`. Lo que se pidió no actualizar termina en `[ignored]`.
fn pacman_newer(text: &str) -> HashMap<&str, &str> {
    let newer = pairs(text).filter(|(_, rest)| !rest.ends_with(']'));
    newer
        .filter_map(|(name, rest)| Some((name, rest.split_once(" -> ")?.1)))
        .collect()
}

/// Agrega lo instalado. De eso, solo queda como disponible lo que tiene una versión más nueva.
fn settle(found: &mut Found, installed: Vec<Package>, newer: &HashMap<&str, &str>) {
    for package in installed {
        let available = newer.get(package.name.as_str()).copied().unwrap_or_default();
        let known = found
            .entry(package.name.clone())
            .or_insert_with(|| package.clone());
        known.installed = package.installed;
        known.size = package.size;
        available.clone_into(&mut known.available);
    }
}

/// Renglones de `nombre`, versión y resumen.
fn read_fields(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    text.lines().filter_map(|line| {
        let mut fields = line.splitn(3, TAB);
        Some((fields.next()?, fields.next()?, fields.next().unwrap_or_default()))
    })
}

fn dnf(found: &mut Found) -> Result<(), Problem> {
    let query = |which, fields: &str| {
        // Sin bajar nada: eso lo hace `refresh`.
        let options = ["-q", "-C", "repoquery", which, "--latest-limit=1", "--qf", fields];
        ask(Command::new("dnf").args(options))
    };
    let (newer, available) = thread::scope(|scope| {
        let newer = scope.spawn(|| query("--upgrades", "%{name}\t%{evr}\t\n"));
        let available = query("--available", "%{name}\t%{evr}\t%{summary}\n");
        (newer.join(), available)
    });
    for (name, version, summary) in read_fields(&available?.text) {
        if let Some(package) = add(found, name, summary, "") {
            version.clone_into(&mut package.available);
        }
    }
    let newer = match newer {
        Ok(output) => output?.text,
        Err(_) => String::new(),
    };
    let newer = read_fields(&newer)
        .map(|(name, version, _)| (name, version))
        .collect();
    settle(found, installed(Manager::Dnf)?, &newer);
    Ok(())
}

/// Los paquetes instalados, con su versión.
fn installed(manager: Manager) -> Result<Vec<Package>, Problem> {
    let mut found = Found::new();
    // `unit` es lo que vale cada uno del tamaño que informa el gestor.
    let mut read = |text: &str, unit: u64| {
        for (name, version, rest) in read_fields(text) {
            let mut rest = rest.splitn(3, TAB);
            let size = rest
                .next()
                .and_then(|size| size.parse::<u64>().ok())
                .unwrap_or_default();
            let (section, summary) = (rest.next().unwrap_or_default(), rest.next().unwrap_or_default());
            // Puede haber varias versiones a la vez, como los núcleos: queda la última.
            if let Some(package) = add(&mut found, name, summary, section) {
                version.clone_into(&mut package.installed);
                package.size = size.saturating_mul(unit);
            }
        }
    };
    match manager {
        Manager::Apt => {
            let fields = "${db:Status-Status}\t${Package}\t${Version}\t${Installed-Size}\t${Section}\t${binary:Summary}\n";
            let text = ask(Command::new("dpkg-query").args(["-W", "-f", fields]))?.text;
            let lines: Vec<&str> = text
                .lines()
                .filter_map(|line| line.strip_prefix("installed\t"))
                .collect();
            read(&lines.join("\n"), 1024);
        }
        Manager::Pacman => {
            let text = ask(Command::new("pacman").arg("-Qs"))?.text;
            read_pacman(&text, &mut found, |package, version| {
                version.clone_into(&mut package.installed)
            });
            // `-Qs` no dice cuánto ocupan.
            let details = ask(Command::new("pacman").arg("-Qi"))?.text;
            let sizes = pacman_sizes(&details);
            for (name, package) in &mut found {
                package.size = sizes.get(name.as_str()).copied().unwrap_or_default();
            }
        }
        Manager::Dnf | Manager::Yum | Manager::Zypper => {
            let fields = "%{NAME}\t%{EVR}\t%{SIZE}\t\t%{SUMMARY}\n";
            read(&ask(Command::new("rpm").args(["-qa", "--qf", fields]))?.text, 1);
        }
    }
    Ok(sorted(found))
}

/// `Name : hola` y, más abajo, `Installed Size : 1.50 MiB`.
fn pacman_sizes(text: &str) -> HashMap<&str, u64> {
    let mut name = "";
    let mut sizes = HashMap::new();
    for line in text.lines() {
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match field.trim() {
            "Name" => name = value,
            "Installed Size" => {
                if let Some((number, unit)) = value.split_once(' ')
                    && let Ok(number) = number.parse::<f64>()
                {
                    let power = ["B", "KiB", "MiB", "GiB"].iter().position(|known| *known == unit);
                    if let Some(power) = power {
                        sizes.insert(name, (number * 1024_f64.powi(power as i32)) as u64);
                    }
                }
            }
            _ => {}
        }
    }
    sizes
}

/// El paquete que trae cada archivo, en el mismo orden.
fn owners(manager: Manager, files: &[&Path]) -> Result<Vec<Option<String>>, Problem> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    Ok(match manager {
        Manager::Apt => {
            // Un archivo que no es de un paquete solo agrega un error.
            let text = ask(Command::new("dpkg-query").arg("-S").args(files))?.text;
            let known: HashMap<&str, &str> = text
                .lines()
                .filter(|line| !line.starts_with("diversion "))
                .filter_map(|line| line.split_once(": "))
                .filter_map(|(names, file)| Some((file, short(names.split(", ").next()?))))
                .collect();
            let owner = |file: &&Path| known.get(file.to_str()?).map(|name| (*name).to_owned());
            files.iter().map(owner).collect()
        }
        Manager::Pacman => {
            // `/ruta is owned by hola 1-1`
            let text = ask(Command::new("pacman").arg("-Qo").args(files))?.text;
            let split = |line| {
                let (file, rest): (&str, &str) = str::split_once(line, " is owned by ")?;
                Some((file, rest.split(' ').next()?))
            };
            let known: HashMap<&str, &str> = text.lines().filter_map(split).collect();
            let owner = |file: &&Path| known.get(file.to_str()?).map(|name| (*name).to_owned());
            files.iter().map(owner).collect()
        }
        Manager::Dnf | Manager::Yum | Manager::Zypper => {
            // Un renglón por archivo, también para los que no son de ninguno: «file … is not owned by…».
            let text = ask(Command::new("rpm").args(["-qf", "--qf", "%{NAME}\n"]).args(files))?.text;
            let mut lines = text.lines().map(|line| is_valid(line).then(|| line.to_owned()));
            files.iter().map(|_| lines.next().flatten()).collect()
        }
    })
}

/// Lee lo instalado, y de qué paquete es cada programa. De cada uno van su id y dónde puede estar.
pub fn inventory(programs: &[(String, Vec<PathBuf>)]) -> Result<Inventory, Problem> {
    let Some(manager) = Manager::detect() else {
        return Ok(Inventory::default());
    };
    let present: Vec<(&String, &Path)> = programs
        .iter()
        .flat_map(|(id, files)| files.iter().map(move |file| (id, file.as_path())))
        .filter(|(_, file)| file.exists())
        .collect();
    let files: Vec<&Path> = present.iter().map(|(_, file)| *file).collect();
    let owners = owners(manager, &files)?;
    let owners = present.iter().zip(owners);
    Ok(Inventory {
        list: installed(manager)?,
        owners: owners
            .filter_map(|((id, _), owner)| Some(((*id).clone(), owner?)))
            .collect(),
    })
}

/// Lee los repositorios. `None` si wlwm no sabe instalar con el gestor de esta distribución.
///
/// `stamp` es un archivo que se escribe cada vez que se trae la lista.
pub fn read(stamp: &Path) -> Result<Option<Catalog>, Problem> {
    let mut found = Found::new();
    let manager = Manager::detect();
    match manager {
        Some(Manager::Apt) => apt(&mut found)?,
        Some(Manager::Pacman) => pacman(&mut found)?,
        Some(Manager::Dnf) => dnf(&mut found)?,
        _ => return Ok(None),
    }
    let changed = |path: &Path| fs::metadata(path).and_then(|data| data.modified()).ok();
    let mut refreshed = changed(stamp);
    if manager == Some(Manager::Apt) {
        // También la pudo haber traído otro programa.
        refreshed = refreshed.max(changed(Path::new("/var/lib/apt/lists/partial")));
    }
    Ok(manager.map(|manager| Catalog {
        manager,
        list: sorted(found),
        refreshed,
    }))
}

/// Trae la lista de los repositorios. `false` si se pidió una contraseña y no se dio.
pub fn refresh(manager: Manager, stamp: &Path, log: &Path) -> Result<bool, Problem> {
    let done = if manager == Manager::Dnf {
        // dnf guarda una lista por usuario: no hacen falta permisos.
        let output = ask(Command::new("dnf").args(["-q", "makecache", "--refresh"]))?;
        if !output.success {
            return Err(output.problem());
        }
        true
    } else {
        elevate(REFRESH, &[manager.name()], log, |_| {})?
    };
    if done {
        fs::write(stamp, "")?;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, summary: &str, installed: &str, available: &str) -> Package {
        let [name, summary, installed, available] = [name, summary, installed, available].map(String::from);
        let library = is_library(&name, "");
        Package {
            name,
            summary,
            installed,
            available,
            library,
            size: 0,
        }
    }

    #[test]
    fn pacman_says_how_much_each_one_takes() {
        let text =
            "Name            : hola\nInstalled Size  : 1.50 MiB\n\nName : b\nInstalled Size : 20.00 B\n";
        let sizes = pacman_sizes(text);
        assert_eq!((sizes["hola"], sizes["b"]), (1_572_864, 20));
    }

    #[test]
    fn libraries_are_told_apart_from_programs() {
        for name in ["gimp", "libreoffice-writer", "python3", "gcc", "perl", "rustup"] {
            assert!(!is_library(name, "universe/utils"), "{name}");
        }
        for name in [
            "libssl3",
            "gtk4-devel",
            "python3-numpy",
            "firefox-langpack-es",
            "bash-doc",
        ] {
            assert!(is_library(name, ""), "{name}");
        }
        assert!(is_library("zlib1g", "libs") && is_library("zlib1g", "universe/libs"));
    }

    #[test]
    fn apt_offers_one_version_of_each_package() {
        let text = "\
Package: hola
Architecture: amd64
Version: 2-1
Section: utils
Description-en: Saluda
 Version: mentira
 .
Description-md5: abc

Package: hola
Architecture: i386
Version: 9

Package: -malo
Architecture: all
Version: 1

Package: datos
Version: 1
Architecture: all
Description: Cosas";
        let mut found = Found::new();
        read_apt(text.as_bytes(), "amd64", &mut found);
        let expected = [
            package("datos", "Cosas", "", "1"),
            package("hola", "Saluda", "", "2-1"),
        ];
        assert_eq!(sorted(found), expected);
    }

    #[test]
    fn pacman_offers_the_first_repository_and_keeps_what_it_did_not_install() {
        let text = "\
extra/hola 2-1 (grupo) [installed: 1-1]
    Saluda
extra/chau 1-1
    Se despide
otro/chau 5-1
    Otro
";
        let mut found = Found::new();
        read_pacman(text, &mut found, |package, version| {
            version.clone_into(&mut package.available)
        });
        let own = vec![
            package("hola", "Saluda", "1-1", ""),
            package("propio", "De AUR", "3-1", ""),
        ];
        settle(
            &mut found,
            own,
            &pacman_newer("hola 1-1 -> 2-1\nfijo 1 -> 2 [ignored]\n"),
        );
        let expected = [
            package("chau", "Se despide", "", "1-1"),
            package("hola", "Saluda", "1-1", "2-1"),
            package("propio", "De AUR", "3-1", ""),
        ];
        assert_eq!(sorted(found), expected);
    }
}
