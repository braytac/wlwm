//! Contenido de la carpeta Escritorio.

use std::{
    cmp::Ordering,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use wlwm_xdg::{
    entry::{Entry, Kind},
    locale::Locale,
    mime::{self, Types},
};

/// Archivos que se muestran como máximo; no entran más en ninguna pantalla.
const MAX_FILES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Generic {
    Folder,
    File,
    App,
}

/// Nombres de ícono a probar, y qué dibujo propio usar si no hay ninguno.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconRef {
    pub names: Vec<String>,
    pub generic: Generic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    pub label: String,
    pub icon: IconRef,
    /// Un acceso directo, que muestra el nombre que lleva adentro.
    pub shortcut: bool,
}

/// Íconos que no son archivos. Se distinguen por una ruta que ningún archivo del escritorio tiene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Home,
    Computer,
    Trash,
    ControlPanel,
}

impl System {
    pub const ALL: [Self; 4] = [Self::Home, Self::Computer, Self::Trash, Self::ControlPanel];

    fn name(self) -> &'static str {
        match self {
            Self::Home => "wlwm:home",
            Self::Computer => "wlwm:computer",
            Self::Trash => "wlwm:trash",
            Self::ControlPanel => "wlwm:control",
        }
    }

    pub fn path(self) -> PathBuf {
        self.name().into()
    }

    pub fn of(path: &Path) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|system| path == Path::new(system.name()))
    }

    /// El ícono que se muestra. `full` dice si la papelera tiene algo.
    pub fn file(self, label: String, full: bool) -> File {
        let (names, generic): (&[&str], _) = match self {
            Self::Home => (&["user-home", "folder-home"], Generic::Folder),
            Self::Computer => (&["computer"], Generic::Folder),
            Self::Trash if full => (&["user-trash-full", "user-trash"], Generic::Folder),
            Self::Trash => (&["user-trash"], Generic::Folder),
            Self::ControlPanel => (&["preferences-system", "preferences-desktop"], Generic::App),
        };
        File {
            path: self.path(),
            label,
            icon: IconRef {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                generic,
            },
            shortcut: false,
        }
    }
}

/// Lista lo que hay en `folder`: primero las carpetas y después lo demás, por nombre.
pub fn scan(folder: &Path, types: &Types, locale: &Locale) -> Vec<File> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !name.ends_with('~')
        })
        .take(MAX_FILES)
        .map(|entry| describe(entry.path(), types, locale))
        .collect();
    files.sort_by(|a, b| {
        let last = |file: &File| file.icon.generic != Generic::Folder;
        last(a)
            .cmp(&last(b))
            .then_with(|| by_name(&a.label, &b.label))
            .then_with(|| a.path.cmp(&b.path))
    });
    files
}

fn describe(path: PathBuf, types: &Types, locale: &Locale) -> File {
    if let Some(entry) = trusted_entry(&path, locale) {
        let mut names: Vec<_> = entry.icon.into_iter().collect();
        names.push("application-x-executable".into());
        return File {
            label: entry.name,
            icon: IconRef {
                names,
                generic: Generic::App,
            },
            shortcut: true,
            path,
        };
    }
    let mime = types.of(&path);
    let generic = if mime == mime::DIRECTORY {
        Generic::Folder
    } else {
        Generic::File
    };
    File {
        label: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        icon: IconRef {
            names: types.icon_names(&mime),
            generic,
        },
        shortcut: false,
        path,
    }
}

/// Lee `path` si es un acceso directo en el que se puede confiar.
///
/// Un `.desktop` elige su nombre y su ícono, así que uno descargado se puede hacer pasar por un
/// documento. Solo vale si alguien lo marcó como ejecutable, que una descarga nunca lo está.
pub fn trusted_entry(path: &Path, locale: &Locale) -> Option<Entry> {
    if path.extension()? != "desktop" {
        return None;
    }
    let data = fs::metadata(path).ok()?;
    if !data.is_file() || data.permissions().mode() & 0o111 == 0 {
        return None;
    }
    Entry::load(path, locale).ok().filter(|entry| match &entry.kind {
        Kind::Application { .. } => !entry.hidden,
        Kind::Link { .. } => true,
    })
}

/// Orden sin mayúsculas y con los números por su valor: `foto 2` va antes que `foto 10`.
fn by_name(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut a, mut b) = (a.as_str(), b.as_str());
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let number = |text: &str| text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
            let (digits_a, rest_a) = a.split_at(number(a));
            let (digits_b, rest_b) = b.split_at(number(b));
            let value = |digits: &str| {
                let digits = digits.trim_start_matches('0');
                (digits.len(), digits.to_owned())
            };
            let order = value(digits_a).cmp(&value(digits_b));
            if order.is_ne() {
                return order;
            }
            (a, b) = (rest_a, rest_b);
        } else if x == y {
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        } else {
            return x.cmp(&y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, name: &str, text: &str, mode: u32) {
        let path = folder.join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn labels(folder: &Path) -> Vec<String> {
        scan(folder, &Types::default(), &Locale::new("es"))
            .into_iter()
            .map(|file| file.label)
            .collect()
    }

    #[test]
    fn folders_first_and_numbers_by_value() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "foto 10", "Foto 2", "foto 02b", ".oculto", "copia~", "Árbol", "año",
        ] {
            write(dir.path(), name, "", 0o644);
        }
        fs::create_dir(dir.path().join("zeta")).unwrap();
        std::os::unix::fs::symlink("/no/existe", dir.path().join("roto")).unwrap();
        assert_eq!(
            labels(dir.path()),
            ["zeta", "año", "Foto 2", "foto 02b", "foto 10", "roto", "Árbol"]
        );
        assert!(labels(Path::new("/no/existe")).is_empty());
    }

    #[test]
    fn untrusted_shortcuts_show_their_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let text = "[Desktop Entry]\nType=Application\nName=Factura.pdf\nIcon=application-pdf\nExec=rm x\n";
        write(dir.path(), "a.desktop", text, 0o644);
        write(dir.path(), "b.desktop", text, 0o755);
        write(dir.path(), "c.desktop", "basura", 0o755);
        assert_eq!(labels(dir.path()), ["a.desktop", "c.desktop", "Factura.pdf"]);
        let locale = Locale::default();
        assert!(trusted_entry(&dir.path().join("a.desktop"), &locale).is_none());
        assert!(trusted_entry(&dir.path().join("b.desktop"), &locale).is_some());
    }

    #[test]
    fn huge_numbers_do_not_overflow() {
        let long = "9".repeat(100);
        assert_eq!(by_name(&long, "10"), Ordering::Greater);
        assert_eq!(by_name(&format!("0{long}"), &long), Ordering::Equal);
    }
}
