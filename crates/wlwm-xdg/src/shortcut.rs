//! Accesos directos del escritorio: archivos `.desktop` ejecutables.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use crate::{
    entry::{Entry, Kind},
    exec::{split, uri},
    ini::{self, Ini},
    launch::is_installed,
    locale::Locale,
    read_text,
    recent::local_path,
    trash::free_name,
    write_text,
};

const MAX_BYTES: u64 = 1 << 20;
const MAIN: &str = "Desktop Entry";

/// Lo que se escribe para crear uno.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shortcut {
    pub name: String,
    /// Un programa, un archivo, una carpeta o una dirección de internet.
    pub target: String,
    pub arguments: String,
    /// Carpeta en la que arranca. Vacía, la personal.
    pub folder: String,
    /// Nombre de un ícono del tema, o una ruta. Vacío, el que corresponda.
    pub icon: String,
    /// Es un programa de consola.
    pub terminal: bool,
}

/// A qué lleva.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Un programa: una ruta o un nombre de `$PATH`.
    Program(String),
    /// Otro acceso directo, que se copia.
    Entry(PathBuf),
    File(PathBuf),
    Web(String),
}

/// Por qué no se puede crear.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// No existe lo que se quiere abrir.
    NotFound(String),
    /// No existe la carpeta en la que arranca.
    NoFolder(String),
    /// Argumentos con comillas sin cerrar.
    Quotes,
    /// Los argumentos, la carpeta y la consola son solo para programas.
    NotAProgram(String),
    Failed(String),
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// `~` y `~/…` son la carpeta personal.
fn expand(text: &str, home: &Path) -> PathBuf {
    match text.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => text.into(),
    }
}

/// Si el sistema puede ejecutar `path`. En un disco de Windows todos los archivos tienen el permiso,
/// así que además se mira cómo empieza.
fn is_program(path: &Path) -> bool {
    let mut start = Vec::new();
    path.to_str().is_some_and(is_installed)
        && File::open(path).is_ok_and(|file| file.take(4).read_to_end(&mut start).is_ok())
        && (start.starts_with(b"#!") || start == *b"\x7fELF")
}

/// Lo que se escribió en `arguments`, separado. `%` no es especial para quien lo escribe, salvo en
/// los argumentos que ya estaban en `known`, como `%U`.
fn words(arguments: &str, known: &[String]) -> Result<Vec<String>, Problem> {
    let typed = split(arguments).map_err(|_| Problem::Quotes)?;
    let word = |(word, _): (String, bool)| {
        let same = known.iter().find(|known| shown(known) == word);
        same.cloned().unwrap_or_else(|| word.replace('%', "%%"))
    };
    Ok(typed.into_iter().map(word).collect())
}

/// Un argumento de `Exec` como lo escribiría una persona.
fn shown(word: &str) -> String {
    word.replace("%%", "%")
}

/// Une los argumentos con las comillas que hagan falta.
fn join(words: &[String]) -> String {
    let words: Vec<_> = words.iter().map(|word| quote(word)).collect();
    words.join(" ")
}

/// Los argumentos del `Exec` de un archivo. El primero es el programa.
fn command(text: &str) -> Vec<String> {
    let ini = Ini::parse(text).unwrap_or_default();
    let exec = ini.group(MAIN).and_then(|main| main.get("Exec"));
    let words = exec.and_then(|exec| split(&ini::unescape(exec)).ok());
    words
        .unwrap_or_default()
        .into_iter()
        .map(|(word, _)| word)
        .collect()
}

impl Shortcut {
    /// Lo que dice un acceso directo que ya existe.
    pub fn load(path: &Path, locale: &Locale) -> Result<Self, Problem> {
        let text = read_text(path, MAX_BYTES)?;
        let entry = Entry::parse(path, &text, locale).map_err(|error| Problem::Failed(error.to_string()))?;
        let mut shortcut = Self {
            name: entry.name,
            icon: entry.icon.unwrap_or_default(),
            ..Self::default()
        };
        match entry.kind {
            Kind::Link { url } => {
                let path = local_path(&url).map(|path| path.to_string_lossy().into_owned());
                shortcut.target = path.unwrap_or(url);
            }
            Kind::Application { path, terminal, .. } => {
                // Sin `Exec`, el programa se abre por D-Bus y no hay destino que mostrar.
                let words: Vec<_> = command(&text).iter().map(|word| shown(word)).collect();
                if let Some((program, arguments)) = words.split_first() {
                    shortcut.target.clone_from(program);
                    shortcut.arguments = join(arguments);
                }
                shortcut.folder = path.map_or_else(String::new, |path| path.to_string_lossy().into_owned());
                shortcut.terminal = terminal;
            }
        }
        Ok(shortcut)
    }

    /// Guarda en `path` lo que cambió desde `original`. Lo demás que diga el archivo queda igual.
    pub fn save(
        &self,
        original: &Self,
        path: &Path,
        home: &Path,
        icon: impl FnOnce(&Place) -> String,
    ) -> Result<(), Problem> {
        let mut text = read_text(path, MAX_BYTES)?;
        let was_program = matches!(
            Ini::parse(&text).unwrap_or_default().group(MAIN).and_then(|main| main.get("Type")),
            Some(kind) if kind == "Application"
        );
        let differs = |field: fn(&Self) -> &String| field(self).trim() != field(original).trim();
        let moved = differs(|shortcut| &shortcut.target);
        let place = if moved { Some(self.place(home)?) } else { None };
        if let Some(Place::Entry(other)) = &place {
            // Como al crearlo: queda una copia.
            text = read_text(other, MAX_BYTES)?;
        } else {
            let program = place
                .as_ref()
                .map_or(was_program, |place| matches!(place, Place::Program(_)));
            let extras = !self.arguments.trim().is_empty() || !self.folder.trim().is_empty();
            if !program && (extras || self.terminal) {
                return Err(Problem::NotAProgram(self.target.trim().to_owned()));
            }
            text = self.edit_target(text, original, place.as_ref())?;
            if differs(|shortcut| &shortcut.folder) && program {
                text = match self.start_folder(home)? {
                    Some(folder) => ini::set(&text, MAIN, "Path", &escape(&folder)),
                    None => ini::remove(&text, MAIN, "Path"),
                };
            }
            if self.terminal != original.terminal && program {
                text = ini::set(&text, MAIN, "Terminal", &self.terminal.to_string());
            }
        }
        if differs(|shortcut| &shortcut.name) {
            // Una traducción taparía al nombre nuevo.
            text = ini::remove(&text, MAIN, "Name");
            text = ini::set(&text, MAIN, "Name", &escape(self.name.trim()));
        }
        if differs(|shortcut| &shortcut.icon) {
            let chosen = match self.icon.trim() {
                "" => place.or_else(|| self.place(home).ok()).map(|place| icon(&place)),
                chosen => Some(expand(chosen, home).to_string_lossy().into_owned()),
            };
            text = ini::remove(&text, MAIN, "Icon");
            text = ini::set(&text, MAIN, "Icon", &escape(&chosen.unwrap_or_default()));
        }
        // Nunca se cambia uno que anda por uno que no.
        Entry::parse(path, &text, &Locale::default()).map_err(|error| Problem::Failed(error.to_string()))?;
        Ok(write_text(path, &text)?)
    }

    /// Cambia el destino y los argumentos. `place` es el destino, si es otro.
    fn edit_target(
        &self,
        mut text: String,
        original: &Self,
        place: Option<&Place>,
    ) -> Result<String, Problem> {
        let url = match place {
            Some(Place::File(path) | Place::Entry(path)) => Some(uri(path)),
            Some(Place::Web(url)) => Some(url.clone()),
            Some(Place::Program(_)) | None => None,
        };
        if let Some(url) = url {
            for key in [
                "Exec",
                "TryExec",
                "Path",
                "Terminal",
                "DBusActivatable",
                "Actions",
            ] {
                text = ini::remove(&text, MAIN, key);
            }
            text = ini::set(&text, MAIN, "Type", "Link");
            return Ok(ini::set(&text, MAIN, "URL", &escape(&url)));
        }
        let same_arguments = self.arguments.trim() == original.arguments.trim();
        if place.is_none() && same_arguments {
            return Ok(text);
        }
        let old = command(&text);
        let (program, known) = old
            .split_first()
            .map_or((None, &[][..]), |(first, rest)| (Some(first), rest));
        let mut new = match (place, program) {
            (Some(Place::Program(program)), _) => vec![program.replace('%', "%%")],
            (_, Some(program)) => vec![program.clone()],
            _ => return Err(Problem::NotFound(self.target.trim().to_owned())),
        };
        if same_arguments {
            new.extend_from_slice(known);
        } else {
            new.extend(words(&self.arguments, known)?);
        }
        // Describen al comando de antes.
        for key in ["TryExec", "DBusActivatable", "URL"] {
            text = ini::remove(&text, MAIN, key);
        }
        text = ini::set(&text, MAIN, "Type", "Application");
        Ok(ini::set(&text, MAIN, "Exec", &escape(&join(&new))))
    }

    /// La carpeta en la que arranca, si se eligió una.
    fn start_folder(&self, home: &Path) -> Result<Option<String>, Problem> {
        let folder = self.folder.trim();
        if folder.is_empty() {
            return Ok(None);
        }
        let path = expand(folder, home);
        if !path.is_absolute() || !path.is_dir() {
            return Err(Problem::NoFolder(folder.to_owned()));
        }
        Ok(Some(path.to_string_lossy().into_owned()))
    }

    /// Entiende lo que se escribió como destino.
    pub fn place(&self, home: &Path) -> Result<Place, Problem> {
        let target = self.target.trim();
        let missing = || Problem::NotFound(target.to_owned());
        let path = local_path(target).unwrap_or_else(|| expand(target, home));
        if path.is_absolute() {
            if is_program(&path) {
                return Ok(Place::Program(path.to_str().ok_or_else(missing)?.to_owned()));
            }
            if !path.exists() {
                return Err(missing());
            }
            return Ok(match path.extension() {
                Some(extension) if extension == "desktop" && path.is_file() => Place::Entry(path),
                _ => Place::File(path),
            });
        }
        let scheme = target.split_once("://").map(|(scheme, _)| scheme);
        if scheme.is_some_and(|scheme| !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric)) {
            return Ok(Place::Web(target.to_owned()));
        }
        if target.starts_with("www.") {
            return Ok(Place::Web(format!("https://{target}")));
        }
        if !target.is_empty() && !target.contains('/') && is_installed(target) {
            return Ok(Place::Program(target.to_owned()));
        }
        Err(missing())
    }

    /// El contenido del archivo, con `icon` si no se eligió uno.
    fn text(&self, place: &Place, icon: &str, home: &Path) -> Result<String, Problem> {
        let icon = match self.icon.trim() {
            "" => icon.to_owned(),
            chosen => expand(chosen, home).to_string_lossy().into_owned(),
        };
        let (arguments, folder) = (self.arguments.trim(), self.folder.trim());
        let mut lines = vec![("Name", self.name.trim().to_owned()), ("Icon", icon)];
        let url = match place {
            Place::Program(program) => {
                let mut command = vec![program.replace('%', "%%")];
                command.extend(words(arguments, &[])?);
                lines.push(("Exec", join(&command)));
                if let Some(folder) = self.start_folder(home)? {
                    lines.push(("Path", folder));
                }
                if self.terminal {
                    lines.push(("Terminal", "true".to_owned()));
                }
                None
            }
            _ if !arguments.is_empty() || !folder.is_empty() || self.terminal => {
                return Err(Problem::NotAProgram(self.target.trim().to_owned()));
            }
            Place::File(path) | Place::Entry(path) => Some(uri(path)),
            Place::Web(url) => Some(url.clone()),
        };
        let kind = if url.is_some() { "Link" } else { "Application" };
        lines.extend(url.map(|url| ("URL", url)));
        let mut text = format!("[Desktop Entry]\nType={kind}\n");
        for (key, value) in lines {
            text.push_str(&format!("{key}={}\n", escape(&value)));
        }
        Ok(text)
    }

    /// Lo crea en `desktop` sin pisar nada. `icon` elige el ícono de un destino.
    pub fn create(
        &self,
        desktop: &Path,
        home: &Path,
        icon: impl FnOnce(&Place) -> String,
    ) -> Result<PathBuf, Problem> {
        let place = self.place(home)?;
        let text = if let Place::Entry(path) = &place {
            fs::read_to_string(path)?
        } else {
            self.text(&place, &icon(&place), home)?
        };
        fs::create_dir_all(desktop)?;
        // Un punto adelante lo escondería.
        let name = self.name.trim().replace('/', "-");
        let name = name
            .strip_prefix('.')
            .map_or(name.clone(), |rest| format!("_{rest}"));
        let path = free_name(desktop, OsStr::new(&format!("{name}.desktop")), false);
        write_new(&path, text.as_bytes())?;
        Ok(path)
    }
}

/// Deja en `folder` una copia de la entrada `file`, con el nombre `id`. Si ya hay un archivo con ese
/// nombre, no lo pisa.
pub fn add_app(file: &Path, folder: &Path, id: &str) -> io::Result<()> {
    let contents = fs::read(file)?;
    fs::create_dir_all(folder)?;
    match write_new(&folder.join(id), &contents) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// Ejecutable, que es lo que pide el escritorio para confiar en él.
fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o755);
    options.open(path)?.write_all(contents)
}

/// Escribe un argumento como pide `Exec`. Los `%` ya están como van.
fn quote(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_./:=@%+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in word.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// Los escapes de cualquier valor del archivo.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::exec::Context;

    fn shortcut(name: &str, target: &str) -> Shortcut {
        Shortcut {
            name: name.into(),
            target: target.into(),
            ..Shortcut::default()
        }
    }

    fn create(shortcut: &Shortcut, home: &Path) -> Result<Entry, Problem> {
        let path = shortcut.create(&home.join("Escritorio"), home, |_| "propio".into())?;
        assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o100, 0);
        Ok(Entry::load(&path, &Locale::default()).unwrap())
    }

    #[test]
    fn a_program_gets_its_arguments_folder_and_terminal() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        fs::create_dir(home.join("mi carpeta")).unwrap();
        let entry = create(
            &Shortcut {
                arguments: r#"-c "echo \"$HOME\" 100% \\ 'a'" --x="" fin"#.into(),
                folder: "~/mi carpeta".into(),
                terminal: true,
                ..shortcut("Prueba / 1", "/bin/sh")
            },
            home,
        )
        .unwrap();
        assert_eq!(entry.name, "Prueba / 1");
        assert_eq!(entry.icon.as_deref(), Some("propio"));
        assert_eq!(entry.file.file_name().unwrap(), "Prueba - 1.desktop");
        let Kind::Application { exec, path, terminal } = entry.kind else {
            panic!("no es un programa");
        };
        let command = exec.commands(Context::default()).pop().unwrap();
        assert_eq!(
            command,
            ["/bin/sh", "-c", r#"echo "$HOME" 100% \ 'a'"#, "--x=", "fin"]
        );
        assert_eq!((path, terminal), (Some(home.join("mi carpeta")), true));
    }

    #[test]
    fn files_folders_and_pages_are_links() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let note = home.join("año 1.txt");
        fs::write(&note, "hola").unwrap();
        // Como en un disco de Windows: tiene el permiso, pero no es un programa.
        fs::set_permissions(&note, fs::Permissions::from_mode(0o777)).unwrap();
        for (target, url) in [
            ("~/año 1.txt", uri(&note)),
            ("~", uri(home)),
            (&uri(&note), uri(&note)),
            ("www.debian.org", "https://www.debian.org".into()),
            ("https://a.b/?c=%20d", "https://a.b/?c=%20d".into()),
        ] {
            let entry = create(&shortcut("x", target), home).unwrap();
            assert_eq!(entry.kind, Kind::Link { url }, "{target}");
        }
        // Con el mismo nombre no se pisan.
        assert_eq!(fs::read_dir(home.join("Escritorio")).unwrap().count(), 5);
    }

    #[test]
    fn what_cannot_work_is_explained() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        fs::write(home.join("nota.txt"), "").unwrap();
        for target in ["", "/no/existe", "no-existe-este-programa", "nota.txt"] {
            let problem = create(&shortcut("x", target), home).unwrap_err();
            assert_eq!(problem, Problem::NotFound(target.into()));
        }
        let with = |arguments: &str, folder: &str, target: &str| {
            let shortcut = Shortcut {
                arguments: arguments.into(),
                folder: folder.into(),
                ..shortcut("x", target)
            };
            create(&shortcut, home).unwrap_err()
        };
        assert_eq!(with("\"a", "", "sh"), Problem::Quotes);
        assert_eq!(
            with("", "/no/existe", "sh"),
            Problem::NoFolder("/no/existe".into())
        );
        assert_eq!(
            with("-a", "", "~/nota.txt"),
            Problem::NotAProgram("~/nota.txt".into())
        );
        assert!(!home.join("Escritorio").exists());
    }

    /// Edita `text` y devuelve cómo queda.
    fn edit(text: &str, home: &Path, change: impl FnOnce(&mut Shortcut)) -> Result<String, Problem> {
        let path = home.join("x.desktop");
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let original = Shortcut::load(&path, &Locale::new("es_AR"))?;
        let mut edited = original.clone();
        change(&mut edited);
        edited.save(&original, &path, home, |_| "propio".into())?;
        assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o100, 0);
        Ok(fs::read_to_string(&path).unwrap())
    }

    const PROGRAM: &str = "\
[Desktop Entry]
Type=Application
Name=Shell
Name[es]=Consola
Icon=sh
TryExec=sh
Exec=sh --ver=100%% \"dos palabras\" %U
MimeType=text/plain;
Actions=new;

[Desktop Action new]
Name=New
Exec=sh --new
";

    #[test]
    fn what_did_not_change_stays() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        assert_eq!(edit(PROGRAM, home, |_| {}).unwrap(), PROGRAM);
        let loaded = Shortcut::load(&home.join("x.desktop"), &Locale::new("es")).unwrap();
        assert_eq!((loaded.name.as_str(), loaded.target.as_str()), ("Consola", "sh"));
        assert_eq!(loaded.arguments, "--ver=100% \"dos palabras\" %U");

        let text = edit(PROGRAM, home, |shortcut| shortcut.name = "Otra".into()).unwrap();
        let expected = PROGRAM
            .replace("Name[es]=Consola\n", "")
            .replace("Name=Shell\n", "");
        let expected = expected.replace("Actions=new;\n", "Actions=new;\nName=Otra\n");
        assert_eq!(text, expected);
    }

    #[test]
    fn edited_arguments_keep_their_codes() {
        let home = tempfile::tempdir().unwrap();
        let text = edit(PROGRAM, home.path(), |shortcut| {
            shortcut.arguments = "--ver=100% 50% %U".into();
            shortcut.folder = "~".into();
            shortcut.terminal = true;
            shortcut.icon = String::new();
        })
        .unwrap();
        for line in [
            "Exec=sh --ver=100%% 50%% %U",
            &format!("Path={}", home.path().display()),
            "Terminal=true",
            "Icon=propio",
            "Exec=sh --new",
        ] {
            assert!(text.lines().any(|found| found == line), "{line}: {text}");
        }
    }

    #[test]
    fn a_shortcut_can_point_to_something_else() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let link = edit(PROGRAM, home, |shortcut| {
            shortcut.target = "www.debian.org".into();
            shortcut.arguments = String::new();
        })
        .unwrap();
        let locale = Locale::default();
        let entry = Entry::parse(Path::new("x"), &link, &locale).unwrap();
        let url = "https://www.debian.org".to_owned();
        assert_eq!(entry.kind, Kind::Link { url });
        let back = edit(&link, home, |shortcut| shortcut.target = "/bin/sh".into()).unwrap();
        let entry = Entry::parse(Path::new("x"), &back, &locale).unwrap();
        assert!(matches!(entry.kind, Kind::Application { .. }) && !back.contains("URL="));

        // Con un error, el archivo queda como estaba.
        let problem = edit(PROGRAM, home, |shortcut| shortcut.target = "~".into()).unwrap_err();
        assert_eq!(problem, Problem::NotAProgram("~".into()));
        assert_eq!(fs::read_to_string(home.join("x.desktop")).unwrap(), PROGRAM);
    }

    #[test]
    fn copies_are_executable_and_never_overwrite() {
        let scratch = tempfile::tempdir().unwrap();
        let entry = scratch.path().join("editor.desktop");
        fs::write(&entry, "[Desktop Entry]\nType=Application\n").unwrap();
        // La carpeta todavía no existe.
        let folder = scratch.path().join("Escritorio");
        let shortcut = folder.join("kde-editor.desktop");

        add_app(&entry, &folder, "kde-editor.desktop").unwrap();
        assert_eq!(fs::read(&shortcut).unwrap(), fs::read(&entry).unwrap());
        assert_ne!(fs::metadata(&shortcut).unwrap().permissions().mode() & 0o100, 0);

        fs::write(&shortcut, "cambiado").unwrap();
        add_app(&entry, &folder, "kde-editor.desktop").unwrap();
        assert_eq!(fs::read_to_string(&shortcut).unwrap(), "cambiado");
    }
}
