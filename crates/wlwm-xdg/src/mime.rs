//! Tipos de archivo y programas que los abren.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    path::Path,
};

use crate::{
    apps::Apps,
    dirs::Dirs,
    entry::Entry,
    ini::{self, Ini},
    read_text,
};

pub const DIRECTORY: &str = "inode/directory";
const TEXT: &str = "text/plain";
const BINARY: &str = "application/octet-stream";
/// Explorador de archivos de wlwm. Se usa si nadie eligió otro.
pub const FILE_MANAGER: &str = "pcmanfm.desktop";
const MAX_BYTES: u64 = 8 << 20;

/// Regla que reconoce un tipo por el nombre del archivo.
#[derive(Debug)]
struct Glob {
    weight: u32,
    pattern: Vec<char>,
    case_sensitive: bool,
    mime: String,
}

/// Base de tipos instalada (shared-mime-info).
#[derive(Debug, Default)]
pub struct Types {
    /// `*.ext` y nombres completos, que son casi todas las reglas.
    suffixes: HashMap<String, (u32, String)>,
    names: HashMap<String, (u32, String)>,
    globs: Vec<Glob>,
    parents: HashMap<String, Vec<String>>,
    generic_icons: HashMap<String, String>,
}

impl Types {
    pub fn load(dirs: &Dirs) -> Self {
        let mut types = Self::default();
        for folder in &dirs.data {
            let read = |name: &str| read_text(&folder.join("mime").join(name), MAX_BYTES).unwrap_or_default();
            types.add_globs(&read("globs2"));
            for line in read("subclasses").lines() {
                if let Some((child, parent)) = line.split_once(' ') {
                    let parents = types.parents.entry(child.to_owned()).or_default();
                    parents.push(parent.trim().to_owned());
                }
            }
            for line in read("generic-icons").lines() {
                if let Some((mime, icon)) = line.split_once(':') {
                    types
                        .generic_icons
                        .entry(mime.to_owned())
                        .or_insert_with(|| icon.trim().to_owned());
                }
            }
        }
        types
    }

    /// Líneas `peso:tipo:patrón[:opciones]`.
    fn add_globs(&mut self, text: &str) {
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let mut parts = line.splitn(4, ':');
            let (Some(weight), Some(mime), Some(pattern)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let Ok(weight) = weight.parse::<u32>() else {
                continue;
            };
            let case_sensitive = parts
                .next()
                .is_some_and(|flags| flags.split(',').any(|f| f == "cs"));
            let special = |text: &str| text.contains(['*', '?', '[']);
            let simple = pattern.strip_prefix("*.").filter(|suffix| !special(suffix));
            let table = match simple {
                Some(suffix) if !case_sensitive => Some((&mut self.suffixes, suffix)),
                None if !case_sensitive && !special(pattern) => Some((&mut self.names, pattern)),
                _ => None,
            };
            if let Some((table, key)) = table {
                let current = table.entry(key.to_lowercase()).or_insert((0, String::new()));
                if weight > current.0 {
                    *current = (weight, mime.to_owned());
                }
            } else {
                self.globs.push(Glob {
                    weight,
                    pattern: pattern.chars().collect(),
                    case_sensitive,
                    mime: mime.to_owned(),
                });
            }
        }
    }

    /// Tipo según el nombre. `None` si ninguna regla lo reconoce.
    pub fn from_name(&self, name: &str) -> Option<&str> {
        let lower = name.to_lowercase();
        // Gana el mayor peso; a igual peso, el patrón más largo.
        let named = self
            .names
            .get(&lower)
            .map(|(weight, mime)| (*weight, lower.len(), mime));
        let suffixes = lower.match_indices('.').filter_map(|(at, _)| {
            let suffix = &lower[at + 1..];
            let (weight, mime) = self.suffixes.get(suffix)?;
            Some((*weight, suffix.len() + 2, mime))
        });
        let plain: Vec<char> = name.chars().collect();
        let folded: Vec<char> = lower.chars().collect();
        let globs = self.globs.iter().filter_map(|glob| {
            let text = if glob.case_sensitive { &plain } else { &folded };
            matches(&glob.pattern, text).then_some((glob.weight, glob.pattern.len(), &glob.mime))
        });
        named
            .into_iter()
            .chain(suffixes)
            .chain(globs)
            .max_by_key(|(weight, length, _)| (*weight, *length))
            .map(|(_, _, mime)| mime.as_str())
    }

    /// Tipo de un archivo. Si el nombre no alcanza, mira si el comienzo parece texto.
    pub fn of(&self, path: &Path) -> String {
        let Ok(data) = fs::metadata(path) else {
            return BINARY.to_owned();
        };
        if data.is_dir() {
            return DIRECTORY.to_owned();
        }
        let name = path.file_name().map(|name| name.to_string_lossy());
        if let Some(mime) = name.and_then(|name| self.from_name(&name).map(str::to_owned)) {
            return mime;
        }
        // Abrir una tubería o un dispositivo puede no volver nunca.
        if !data.is_file() {
            return BINARY.to_owned();
        }
        let mut start = Vec::new();
        let read = fs::File::open(path).and_then(|file| file.take(1024).read_to_end(&mut start));
        let text = match std::str::from_utf8(&start) {
            Ok(_) => true,
            // Un carácter cortado al final también es texto.
            Err(error) => error.error_len().is_none(),
        };
        let printable = |byte: &u8| *byte >= 32 || matches!(byte, b'\n' | b'\r' | b'\t' | 0x0c | 0x1b);
        if read.is_ok() && text && start.iter().all(printable) {
            TEXT.to_owned()
        } else {
            BINARY.to_owned()
        }
    }

    /// El tipo y los más generales que lo incluyen, del más cercano al más lejano.
    pub fn with_parents(&self, mime: &str) -> Vec<String> {
        let mut all = vec![mime.to_owned()];
        let mut index = 0;
        while index < all.len() {
            for parent in self.parents.get(&all[index]).into_iter().flatten() {
                if !all.contains(parent) {
                    all.push(parent.clone());
                }
            }
            index += 1;
        }
        // Todo texto se puede abrir como texto común, aunque la base no lo diga.
        if mime.starts_with("text/") && !all.iter().any(|m| m == TEXT) {
            all.push(TEXT.to_owned());
        }
        all
    }

    /// Nombres de ícono para un tipo, del más específico al más general.
    pub fn icon_names(&self, mime: &str) -> Vec<String> {
        let mut names = vec![mime.replace('/', "-")];
        if mime == DIRECTORY {
            names.push("folder".into());
        }
        names.extend(self.generic_icons.get(mime).cloned());
        if let Some((media, _)) = mime.split_once('/') {
            names.push(format!("{media}-x-generic"));
        }
        names.extend(["text-x-generic".into(), "unknown".into()]);
        names
    }
}

/// Comparación con `*`, `?` y `[...]`, sin recursión.
fn matches(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p, t));
            p += 1;
        } else if let Some(next) = one(pattern, p, text[t]) {
            p = next;
            t += 1;
        } else if let Some((at, from)) = star {
            // El último `*` se queda con un carácter más.
            star = Some((at, from + 1));
            (p, t) = (at + 1, from + 1);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Si el elemento del patrón en `p` acepta `c`, dónde empieza el siguiente.
fn one(pattern: &[char], p: usize, c: char) -> Option<usize> {
    match *pattern.get(p)? {
        '?' => Some(p + 1),
        '[' => {
            let end = p + 1 + pattern[p + 1..].iter().position(|c| *c == ']')?;
            let set = &pattern[p + 1..end];
            let (negated, set) = match set {
                ['!' | '^', rest @ ..] => (true, rest),
                set => (false, set),
            };
            let mut inside = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    inside |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3;
                } else {
                    inside |= set[i] == c;
                    i += 1;
                }
            }
            (inside != negated).then_some(end + 1)
        }
        literal => (literal == c).then_some(p + 1),
    }
}

/// Programas elegidos para cada tipo, de todos los `mimeapps.list`.
#[derive(Debug, Default)]
pub struct Defaults {
    /// De mayor a menor prioridad.
    lists: Vec<Ini>,
}

impl Defaults {
    /// `desktop` es el nombre en minúsculas: sus listas van antes que las generales.
    pub fn load(dirs: &Dirs, desktop: &str) -> Self {
        let config = std::iter::once(dirs.config.clone()).chain(dirs.config_system.iter().cloned());
        let data = dirs.data.iter().map(|folder| folder.join("applications"));
        let lists = config
            .chain(data)
            .flat_map(|folder| {
                [
                    folder.join(format!("{desktop}-mimeapps.list")),
                    folder.join("mimeapps.list"),
                ]
            })
            .filter_map(|path| Ini::parse(&read_text(&path, MAX_BYTES).ok()?).ok())
            .collect();
        Self { lists }
    }

    /// Elige `app` para `mimes`, en el archivo del usuario.
    pub fn choose(dirs: &Dirs, mimes: &[&str], app: &str) -> io::Result<()> {
        let path = dirs.config.join("mimeapps.list");
        let mut text = match read_text(&path, MAX_BYTES) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        for mime in mimes {
            text = ini::set(&text, "Default Applications", mime, &format!("{app};"));
        }
        crate::write_text(&path, &text)
    }

    fn ids(list: &Ini, group: &str, mime: &str) -> Vec<String> {
        list.group(group)
            .and_then(|group| group.get(mime))
            .map(|value| ini::list(value))
            .unwrap_or_default()
    }

    /// ID del programa que abre `mime`, entre los instalados.
    pub fn app_for(&self, mime: &str, types: &Types, apps: &Apps) -> Option<String> {
        let all = types.with_parents(mime);
        all.iter()
            .find_map(|mime| self.chosen(mime, apps))
            .or_else(|| {
                (mime == DIRECTORY && apps.get(FILE_MANAGER).is_some()).then(|| FILE_MANAGER.to_owned())
            })
            .or_else(|| all.iter().find_map(|mime| self.associated(mime, apps)))
    }

    fn chosen(&self, mime: &str, apps: &Apps) -> Option<String> {
        self.lists
            .iter()
            .flat_map(|list| Self::ids(list, "Default Applications", mime))
            .find(|id| apps.get(id).is_some())
    }

    /// Uno que declare el tipo, salvo que lo hayan quitado.
    fn associated(&self, mime: &str, apps: &Apps) -> Option<String> {
        let mut removed = HashSet::new();
        for list in &self.lists {
            let added = Self::ids(list, "Added Associations", mime)
                .into_iter()
                .find(|id| !removed.contains(id) && apps.get(id).is_some());
            if added.is_some() {
                return added;
            }
            removed.extend(Self::ids(list, "Removed Associations", mime));
        }
        let declares =
            |id: &str, app: &Entry| !removed.contains(id) && app.mime_types.iter().any(|m| m == mime);
        // Los de Craft declaran muchos tipos comunes: van solo si no hay otro.
        apps.iter()
            .filter(|(id, app)| declares(id, app))
            .min_by_key(|(id, _)| crate::appimage::is_craft(id))
            .map(|(id, _)| id.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Locale;

    fn types() -> Types {
        let mut types = Types::default();
        types.add_globs(
            "# nota\n50:image/png:*.png\n50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n\
             50:text/x-makefile:makefile\n50:text/x-csrc:*.c:cs\n50:text/x-c++src:*.C:cs\n\
             10:text/x-readme:readme*\n50:application/x-troff:*.[1-9]\nbasura\nx:y:z\n",
        );
        types.parents.insert(
            "application/x-compressed-tar".into(),
            vec!["application/gzip".into()],
        );
        types
    }

    #[test]
    fn names() {
        let types = types();
        for (name, mime) in [
            ("foto.PNG", Some("image/png")),
            ("a.tar.gz", Some("application/x-compressed-tar")),
            ("a.b.gz", Some("application/gzip")),
            ("Makefile", Some("text/x-makefile")),
            ("a.c", Some("text/x-csrc")),
            ("a.C", Some("text/x-c++src")),
            ("README.png", Some("image/png")),
            ("README", Some("text/x-readme")),
            ("wlwm.1", Some("application/x-troff")),
            ("wlwm.0", None),
            ("png", None),
            ("", None),
        ] {
            assert_eq!(types.from_name(name), mime, "{name}");
        }
    }

    #[test]
    fn patterns_do_not_blow_up() {
        let pattern: Vec<char> = "*a".repeat(30).chars().collect();
        let text = vec!['a'; 5000];
        assert!(matches(&pattern, &text));
        let end: Vec<char> = ("*a".repeat(30) + "b").chars().collect();
        assert!(!matches(&end, &text));
        assert!(!matches(&['[', 'a'], &['a']));
    }

    #[test]
    fn contents_decide_without_an_extension() {
        let dir = tempfile::tempdir().unwrap();
        let types = types();
        let of = |name: &str, data: &[u8]| {
            let path = dir.path().join(name);
            fs::write(&path, data).unwrap();
            types.of(&path)
        };
        assert_eq!(of("nota", "Año\n".as_bytes()), TEXT);
        assert_eq!(of("vacio", b""), TEXT);
        assert_eq!(of("bin", &[0x7f, b'E', b'L', b'F', 0, 1]), BINARY);
        let mut cut = vec![b'a'; 1023];
        cut.extend("ñ".as_bytes());
        assert_eq!(of("largo", &cut), TEXT);
        assert_eq!(types.of(dir.path()), DIRECTORY);
        assert_eq!(types.of(&dir.path().join("no-existe")), BINARY);
    }

    fn setup(lists: &[(&str, &str)]) -> (tempfile::TempDir, Apps, Defaults) {
        let root = tempfile::tempdir().unwrap();
        let mut dirs = Dirs::from(|_| None);
        dirs.config = root.path().join("config");
        dirs.config_system = Vec::new();
        dirs.data = vec![root.path().join("data")];
        let apps = root.path().join("data/applications");
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(&dirs.config).unwrap();
        for (id, types) in [
            ("editor", "text/plain;"),
            ("visor", "image/png;"),
            ("zip", "application/gzip;"),
            ("otro", "inode/directory;"),
            ("pcmanfm", "inode/directory;"),
        ] {
            let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec=x %f\nMimeType={types}\n");
            fs::write(apps.join(format!("{id}.desktop")), text).unwrap();
        }
        for (path, text) in lists {
            fs::write(root.path().join(path), text).unwrap();
        }
        let found = Apps::scan(&dirs, &Locale::default());
        let defaults = Defaults::load(&dirs, "wlwm");
        (root, found, defaults)
    }

    #[test]
    fn programs() {
        let types = types();
        let app = |lists: &[(&str, &str)], mime: &str| {
            let (_root, apps, defaults) = setup(lists);
            defaults
                .app_for(mime, &types, &apps)
                .map(|id| id.trim_end_matches(".desktop").to_owned())
        };
        let is = |id: &str| Some(id.to_owned());
        assert_eq!(app(&[], "image/png"), is("visor"));
        assert_eq!(app(&[], "text/x-csrc"), is("editor"));
        assert_eq!(app(&[], "application/x-compressed-tar"), is("zip"));
        assert_eq!(app(&[], "video/mp4"), None);
        assert_eq!(app(&[], DIRECTORY), is("pcmanfm"));

        let user =
            "[Default Applications]\nimage/png=falta.desktop;editor.desktop;\ninode/directory=otro.desktop\n";
        assert_eq!(app(&[("config/mimeapps.list", user)], "image/png"), is("editor"));
        assert_eq!(app(&[("config/mimeapps.list", user)], DIRECTORY), is("otro"));
        let ours = "[Default Applications]\nimage/png=visor.desktop\n";
        let both = [
            ("config/mimeapps.list", user),
            ("config/wlwm-mimeapps.list", ours),
        ];
        assert_eq!(app(&both, "image/png"), is("visor"));
        let removed = "[Removed Associations]\nimage/png=visor.desktop\n";
        assert_eq!(app(&[("config/mimeapps.list", removed)], "image/png"), None);
    }

    #[test]
    fn icon_names_go_from_specific_to_general() {
        assert_eq!(types().icon_names(DIRECTORY)[..2], ["inode-directory", "folder"]);
        assert_eq!(
            types().icon_names("image/png")[..2],
            ["image-png", "image-x-generic"]
        );
    }
}
