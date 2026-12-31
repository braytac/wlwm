//! Búsqueda de íconos según la Icon Theme Specification.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{
    dirs::Dirs,
    ini::{Group, Ini},
    read_text,
};

const MAX_INDEX: u64 = 4 << 20;
/// Tema en el que las aplicaciones instalan su ícono.
const FALLBACK: &str = "hicolor";
const EXTENSIONS: [&str; 2] = ["png", "svg"];
/// Temas de íconos de las apariencias de Windows.
const WINDOWS: [&str; 8] = [
    "wlwm-win10",
    "Windows-10-Icons",
    "Win11",
    "Win11-dark",
    "Windows-7",
    "Win7",
    "Windows-XP",
    "WindowsXP",
];
/// Íconos propios de otros gestores de archivos. Con esos temas, que no los traen, se muestran con el
/// de `FILE_MANAGER_ICON`, como pcmanfm.
const OTHER_FILE_MANAGERS: [&str; 3] = ["pcmanfm-qt", "org.xfce.thunar", "org.kde.dolphin"];
const FILE_MANAGER_ICON: &str = "system-file-manager";

/// Los de Craft, con el ícono del programa de Windows al que se parecen: los nombres que se buscan
/// en el tema elegido y, si no lo trae, los otros temas descargados que sí.
const CRAFT: [(&str, &[&str], &[&str]); 3] = [
    (
        "wordcraft",
        &[
            "ms-word",
            "application-vnd.openxmlformats-officedocument.wordprocessingml.document",
            "x-office-document",
        ],
        &["Win11"],
    ),
    (
        "gridcraft",
        &[
            "ms-excel",
            "application-vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "x-office-spreadsheet",
        ],
        &["Win11"],
    ),
    (
        "photocraft",
        &["application-photoshop", "image-x-psd"],
        &["Win11", "Windows-7"],
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sizing {
    Fixed,
    Scalable { min: u32, max: u32 },
    Threshold(u32),
}

/// Subcarpeta de un tema con íconos de un tamaño.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder {
    path: String,
    size: u32,
    scale: u32,
    sizing: Sizing,
}

impl Folder {
    fn new(path: &str, group: &Group) -> Option<Self> {
        let number = |key: &str| group.get(key).and_then(|value| value.parse::<u32>().ok());
        let size = number("Size").filter(|size| *size > 0)?;
        let sizing = match group.get("Type").map(String::as_str) {
            Some("Fixed") => Sizing::Fixed,
            Some("Scalable") => Sizing::Scalable {
                min: number("MinSize").unwrap_or(size),
                max: number("MaxSize").unwrap_or(size),
            },
            _ => Sizing::Threshold(number("Threshold").unwrap_or(2)),
        };
        Some(Self {
            path: path.to_owned(),
            size,
            scale: number("Scale").unwrap_or(1).max(1),
            sizing,
        })
    }

    /// Píxeles que hay entre lo que ofrece la carpeta y lo pedido. Cero: sirve tal cual.
    fn distance(&self, size: u32, scale: u32) -> u32 {
        let wanted = size.saturating_mul(scale);
        let (min, max) = match self.sizing {
            Sizing::Fixed => (self.size, self.size),
            Sizing::Scalable { min, max } => (min, max),
            Sizing::Threshold(margin) => (self.size.saturating_sub(margin), self.size.saturating_add(margin)),
        };
        let (min, max) = (min.saturating_mul(self.scale), max.saturating_mul(self.scale));
        if wanted < min {
            min - wanted
        } else {
            wanted.saturating_sub(max)
        }
    }
}

struct Theme {
    /// Carpetas en las que está instalado; puede haber parte en la del usuario.
    roots: Vec<PathBuf>,
    folders: Vec<Folder>,
}

impl Theme {
    /// El archivo del tamaño más cercano, con alguna de esas extensiones.
    fn find(
        &self,
        listed: &mut HashMap<PathBuf, HashSet<String>>,
        name: &str,
        extensions: &[&str],
        size: u32,
        scale: u32,
    ) -> Option<PathBuf> {
        let mut folders: Vec<_> = self
            .folders
            .iter()
            .map(|folder| (folder.distance(size, scale), folder))
            .collect();
        // El orden de igual distancia es el del archivo del tema.
        folders.sort_by_key(|(distance, _)| *distance);
        folders.into_iter().find_map(|(_, folder)| {
            let mut roots = self.roots.iter();
            roots.find_map(|root| pick(listed, &root.join(&folder.path), name, extensions))
        })
    }
}

/// El primero de `preferred`, que es el elegido o el de la apariencia, es de Windows.
pub fn is_windows_look(preferred: &[String]) -> bool {
    preferred
        .first()
        .is_some_and(|name| WINDOWS.contains(&name.as_str()))
}

/// Temas de íconos instalados, con lo ya buscado en memoria.
pub struct Icons {
    bases: Vec<PathBuf>,
    pixmaps: Vec<PathBuf>,
    /// Temas elegidos, cada uno con sus padres, y `hicolor`.
    themes: Vec<Theme>,
    /// El tema elegido, o el de la apariencia si no se eligió, es de Windows.
    windows: bool,
    /// Archivos de cada carpeta leída.
    listed: HashMap<PathBuf, HashSet<String>>,
    found: HashMap<(String, u32, u32), Option<PathBuf>>,
}

impl Icons {
    /// Busca en los temas de `preferred` que estén instalados, en ese orden.
    pub fn new(dirs: &Dirs, preferred: &[String]) -> Self {
        let mut bases = vec![dirs.home.join(".icons")];
        bases.extend(dirs.data.iter().map(|folder| folder.join("icons")));
        let mut pixmaps: Vec<_> = dirs.data.iter().map(|folder| folder.join("pixmaps")).collect();
        pixmaps.push("/usr/share/pixmaps".into());
        let mut icons = Self {
            bases,
            pixmaps,
            themes: Vec::new(),
            windows: is_windows_look(preferred),
            listed: HashMap::new(),
            found: HashMap::new(),
        };
        let mut seen = HashSet::new();
        for name in preferred {
            icons.add_theme(name, &mut seen);
        }
        icons.add_theme(FALLBACK, &mut seen);
        icons
    }

    /// Carpetas de los temas en uso y cuándo cambiaron. Si es igual a la de antes, los íconos que
    /// se muestran son los mismos, aunque se haya instalado otro tema.
    pub fn stamp(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let roots = self.themes.iter().flat_map(|theme| &theme.roots);
        roots
            .map(|root| {
                (
                    root.clone(),
                    fs::metadata(root).and_then(|data| data.modified()).ok(),
                )
            })
            .collect()
    }

    /// Suma un tema y después a sus padres, en el orden en que los declara.
    fn add_theme(&mut self, name: &str, seen: &mut HashSet<String>) {
        // El nombre viene de un archivo y termina en una ruta.
        if name.is_empty() || name.contains('/') || name.starts_with('.') || !seen.insert(name.to_owned()) {
            return;
        }
        let roots: Vec<_> = self
            .bases
            .iter()
            .map(|base| base.join(name))
            .filter(|root| root.is_dir())
            .collect();
        let index = roots
            .iter()
            .find_map(|root| read_text(&root.join("index.theme"), MAX_INDEX).ok())
            .and_then(|text| Ini::parse(&text).ok());
        let Some((index, main)) = index
            .as_ref()
            .and_then(|index| Some((index, index.group("Icon Theme")?)))
        else {
            return;
        };
        let names = |key: &str| {
            main.get(key)
                .map(String::as_str)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
        };
        let folders = names("Directories")
            .chain(names("ScaledDirectories"))
            .filter_map(|path| Folder::new(path, index.group(path)?))
            .collect();
        self.themes.push(Theme { roots, folders });
        for parent in names("Inherits").filter(|parent| *parent != FALLBACK) {
            self.add_theme(parent, seen);
        }
    }

    /// Archivo del ícono `name`, que también puede ser una ruta absoluta.
    ///
    /// `size` es lógico y `scale`, la del monitor redondeada hacia arriba.
    pub fn find(&mut self, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        if name.starts_with('/') {
            return Some(PathBuf::from(name)).filter(|path| path.is_file());
        }
        if name.is_empty() || name.contains('/') {
            return None;
        }
        let key = (name.to_owned(), size, scale);
        if let Some(found) = self.found.get(&key) {
            return found.clone();
        }
        let found = self.search(name, size, scale);
        self.found.insert(key, found.clone());
        found
    }

    /// El primero de `names` que exista.
    pub fn find_any(&mut self, names: &[String], size: u32, scale: u32) -> Option<PathBuf> {
        names.iter().find_map(|name| self.find(name, size, scale))
    }

    fn search(&mut self, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        // Hay aplicaciones que ponen la extensión, aunque no corresponde.
        let name = [".png", ".svg", ".xpm"]
            .iter()
            .find_map(|extension| name.strip_suffix(extension))
            .unwrap_or(name);
        if self.windows
            && OTHER_FILE_MANAGERS.contains(&name)
            && let Some(path) = self.search(FILE_MANAGER_ICON, size, scale)
        {
            return Some(path);
        }
        if self.windows
            && let Some(path) = self.craft(name, size, scale)
        {
            return Some(path);
        }
        let (themes, listed) = (&self.themes, &mut self.listed);
        themes
            .iter()
            .find_map(|theme| theme.find(listed, name, &EXTENSIONS, size, scale))
            .or_else(|| {
                let mut folders = self.bases.iter().chain(&self.pixmaps);
                folders.find_map(|folder| pick(listed, folder, name, &EXTENSIONS))
            })
    }
}

impl Icons {
    /// El ícono de [`CRAFT`] que le toca a `name`, si es uno de esos programas.
    fn craft(&mut self, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        let app = name.strip_prefix("ai.storyteller.").unwrap_or(name);
        let (_, names, others) = CRAFT.into_iter().find(|(craft, ..)| *craft == app)?;
        // Solo el tema de la apariencia, sin sus padres.
        let own = self.themes.first().and_then(|theme| {
            let mut names = names.iter();
            names.find_map(|name| theme.find(&mut self.listed, name, &EXTENSIONS, size, scale))
        });
        own.or_else(|| {
            others.iter().find_map(|other| {
                let loaded = self.themes.len();
                self.add_theme(other, &mut HashSet::new());
                let added = self.themes.split_off(loaded);
                let theme = added.first()?;
                let mut names = names.iter();
                names.find_map(|name| theme.find(&mut self.listed, name, &EXTENSIONS, size, scale))
            })
        })
    }
}

/// El PNG de un ícono que trae el propio tema `theme`, sin buscar en sus padres ni en `hicolor`.
pub fn own_png(dirs: &Dirs, theme: &str, name: &str, size: u32) -> Option<PathBuf> {
    let mut icons = Icons::new(dirs, &[]);
    icons.themes.clear();
    icons.add_theme(theme, &mut HashSet::new());
    // Los demás son los padres.
    let own = icons.themes.first()?;
    own.find(&mut icons.listed, name, &["png"], size, 1)
}

/// Busca en la carpeta que trae un programa: suelto o con la forma de un tema `hicolor`.
pub fn find_in(folder: &Path, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
    let mut icons = Icons {
        bases: vec![folder.to_owned()],
        pixmaps: Vec::new(),
        themes: Vec::new(),
        windows: false,
        listed: HashMap::new(),
        found: HashMap::new(),
    };
    icons.add_theme(FALLBACK, &mut HashSet::new());
    if icons.themes.is_empty() {
        // Lo más común: sin `index.theme`, porque se instala sobre el del sistema.
        let sides = [16, 22, 24, 32, 48, 64, 128, 256];
        let folders = sides.iter().map(|side| Folder {
            path: format!("{side}x{side}/apps"),
            size: *side,
            scale: 1,
            sizing: Sizing::Fixed,
        });
        let scalable = Folder {
            path: "scalable/apps".into(),
            size,
            scale,
            sizing: Sizing::Fixed,
        };
        icons.themes.push(Theme {
            roots: vec![folder.join(FALLBACK)],
            folders: std::iter::once(scalable).chain(folders).collect(),
        });
    }
    icons.find(name, size, scale)
}

/// Busca `name` con alguna de esas extensiones en `folder`, que se lee una sola vez.
fn pick(
    listed: &mut HashMap<PathBuf, HashSet<String>>,
    folder: &Path,
    name: &str,
    extensions: &[&str],
) -> Option<PathBuf> {
    if !listed.contains_key(folder) {
        let files = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        listed.insert(folder.to_owned(), files);
    }
    let files = listed.get(folder)?;
    extensions
        .iter()
        .map(|extension| format!("{name}.{extension}"))
        .find(|file| files.contains(file))
        .map(|file| folder.join(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        root: tempfile::TempDir,
        dirs: Dirs,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let mut dirs = Dirs::from(|_| None);
            dirs.home = root.path().join("home");
            dirs.data = vec![root.path().join("user"), root.path().join("system")];
            Self { root, dirs }
        }

        fn theme(&self, base: &str, name: &str, inherits: &str, folders: &[(&str, &str)]) {
            let list: Vec<_> = folders.iter().map(|(path, _)| *path).collect();
            let mut text = format!(
                "[Icon Theme]\nName={name}\nInherits={inherits}\nDirectories={}\n",
                list.join(",")
            );
            for (path, keys) in folders {
                text.push_str(&format!("[{path}]\n{keys}\n"));
            }
            self.file(&format!("{base}/icons/{name}/index.theme"), &text);
        }

        fn file(&self, path: &str, text: &str) {
            let path = self.root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn find(&self, theme: &str, name: &str, size: u32, scale: u32) -> Option<String> {
            Icons::new(&self.dirs, &[theme.to_owned()])
                .find(name, size, scale)
                .map(|path| {
                    path.strip_prefix(self.root.path())
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned()
                })
        }
    }

    #[test]
    fn only_the_themes_in_use_change_the_stamp() {
        let f = Fixture::new();
        let used = ["Win10".to_owned()];
        let stamp = || Icons::new(&f.dirs, &used).stamp();
        let before = stamp();
        f.theme("user", "Windows-XP", "", &[]);
        assert_eq!(stamp(), before);
        f.theme("user", "Win10", "", &[]);
        assert_ne!(stamp(), before);
    }

    #[test]
    fn closest_size_wins() {
        let f = Fixture::new();
        f.theme(
            "system",
            "T",
            "",
            &[
                ("16", "Size=16\nType=Fixed"),
                ("48", "Size=48\nType=Threshold"),
                ("48@2", "Size=48\nScale=2\nType=Fixed"),
                ("any", "Size=128\nType=Scalable\nMinSize=100\nMaxSize=512"),
            ],
        );
        for folder in ["16", "48", "48@2"] {
            f.file(&format!("system/icons/T/{folder}/a.png"), "");
        }
        f.file("system/icons/T/any/a.svg", "");
        let find = |size, scale| f.find("T", "a", size, scale).unwrap();
        assert_eq!(find(16, 1), "system/icons/T/16/a.png");
        assert_eq!(find(20, 1), "system/icons/T/16/a.png");
        assert_eq!(find(46, 1), "system/icons/T/48/a.png");
        assert_eq!(find(48, 2), "system/icons/T/48@2/a.png");
        assert_eq!(find(256, 1), "system/icons/T/any/a.svg");
        assert_eq!(find(1000, 1), "system/icons/T/any/a.svg");
    }

    #[test]
    fn parents_then_hicolor_then_pixmaps() {
        let f = Fixture::new();
        let folder = [("48", "Size=48")];
        f.theme("system", "Hijo", "Padre", &folder);
        f.theme("system", "Padre", "Hijo,../../etc", &folder);
        f.theme("system", "hicolor", "", &folder);
        f.file("system/icons/Padre/48/a.png", "");
        f.file("system/icons/hicolor/48/a.png", "");
        f.file("system/icons/hicolor/48/b.png", "");
        f.file("user/icons/hicolor/48/c.svg", "");
        f.file("system/pixmaps/d.png", "");
        let find = |name| f.find("Hijo", name, 48, 1);
        assert_eq!(find("a").unwrap(), "system/icons/Padre/48/a.png");
        assert_eq!(find("b").unwrap(), "system/icons/hicolor/48/b.png");
        // Una aplicación del usuario suma íconos al tema del sistema.
        assert_eq!(find("c").unwrap(), "user/icons/hicolor/48/c.svg");
        assert_eq!(find("d").unwrap(), "system/pixmaps/d.png");
        assert_eq!(find("d.png").unwrap(), "system/pixmaps/d.png");
        assert_eq!(find("e"), None);
        assert_eq!(find("../48/a"), None);
        assert_eq!(
            f.find("No instalado", "b", 48, 1).unwrap(),
            "system/icons/hicolor/48/b.png"
        );
    }

    #[test]
    fn own_png_ignores_parents_and_drawings() {
        let f = Fixture::new();
        let folders = [("16", "Size=16"), ("48", "Size=48")];
        f.theme("system", "Hijo", "Padre", &folders);
        f.theme("system", "Padre", "", &folders);
        f.file("system/icons/Hijo/16/a.svg", "");
        f.file("system/icons/Hijo/48/a.png", "");
        f.file("system/icons/Hijo/16/b.svg", "");
        f.file("system/icons/Padre/16/b.png", "");
        f.file("system/icons/Padre/16/c.png", "");
        let find = |theme, name| own_png(&f.dirs, theme, name, 16);
        let expected = f.root.path().join("system/icons/Hijo/48/a.png");
        assert_eq!(find("Hijo", "a"), Some(expected));
        assert_eq!(find("Hijo", "b"), None);
        assert_eq!(find("Hijo", "c"), None);
        assert_eq!(find("No instalado", "a"), None);
    }

    #[test]
    fn broken_themes_are_ignored() {
        let f = Fixture::new();
        f.file("system/icons/Roto/index.theme", "[Icon Theme\nbasura");
        f.theme(
            "system",
            "Raro",
            "Raro",
            &[("0", "Size=0"), ("x", "Size=grande"), ("sin", "")],
        );
        assert_eq!(f.find("Roto", "a", 48, 1), None);
        assert_eq!(f.find("Raro", "a", u32::MAX, u32::MAX), None);
    }

    #[test]
    fn absolute_paths() {
        let f = Fixture::new();
        f.file("foto.png", "");
        let path = f.root.path().join("foto.png");
        let mut icons = Icons::new(&f.dirs, &[]);
        assert_eq!(icons.find(path.to_str().unwrap(), 48, 1), Some(path));
        assert_eq!(icons.find("/no/existe.png", 48, 1), None);
    }

    #[test]
    fn programs_bring_their_own_folder() {
        let fixture = Fixture::new();
        fixture.file("app/suelto.png", "");
        fixture.file("app/hicolor/22x22/apps/tema.png", "");
        fixture.file("app/hicolor/48x48/apps/tema.png", "");
        let folder = fixture.root.path().join("app");
        let find = |name, size| {
            let found = find_in(&folder, name, size, 1)?;
            Some(found.strip_prefix(&folder).unwrap().to_owned())
        };
        assert_eq!(find("suelto", 16), Some("suelto.png".into()));
        assert_eq!(find("tema", 24), Some("hicolor/22x22/apps/tema.png".into()));
        assert_eq!(find("tema", 64), Some("hicolor/48x48/apps/tema.png".into()));
        assert_eq!(find("nada", 16), None);
    }

    #[test]
    fn craft_apps_look_like_the_windows_ones() {
        let root = tempfile::tempdir().unwrap();
        let icons = root.path().join("data/icons");
        let theme = |name: &str, files: &[&str]| {
            let folder = icons.join(name);
            fs::create_dir_all(folder.join("apps")).unwrap();
            let index = "[Icon Theme]\nName=t\nDirectories=apps\n[apps]\nSize=48\n";
            fs::write(folder.join("index.theme"), index).unwrap();
            for file in files {
                fs::write(folder.join(format!("apps/{file}.png")), "x").unwrap();
            }
        };
        theme("Windows-10-Icons", &["x-office-document"]);
        theme("Win11", &["application-photoshop", "ms-word"]);
        theme("hicolor", &["ai.storyteller.wordcraft"]);
        let dirs = Dirs {
            home: root.path().to_owned(),
            config: root.path().join("config"),
            data: vec![root.path().join("data")],
            config_system: Vec::new(),
        };
        let found = |preferred: &str, name: &str| {
            let mut icons = Icons::new(&dirs, &[preferred.to_owned()]);
            let path = icons.find(name, 48, 1)?;
            let theme = path.parent()?.parent()?.file_name()?.to_str()?;
            Some(format!("{theme}/{}", path.file_stem()?.to_str()?))
        };
        let is = |path: &str| Some(path.to_owned());
        let word = "ai.storyteller.wordcraft";
        assert_eq!(
            found("Windows-10-Icons", word),
            is("Windows-10-Icons/x-office-document")
        );
        assert_eq!(found("Win11", word), is("Win11/ms-word"));
        assert_eq!(
            found("Windows-10-Icons", "ai.storyteller.photocraft"),
            is("Win11/application-photoshop")
        );
        // Con otro aspecto queda el propio.
        assert_eq!(found("hicolor", word), is("hicolor/ai.storyteller.wordcraft"));
    }

    #[test]
    fn other_file_managers_look_like_pcmanfm_with_windows_icons() {
        let f = Fixture::new();
        let apps = &[("apps", "Size=48")];
        for theme in ["Windows-7", "Papirus"] {
            f.theme("system", theme, "", apps);
            f.file(&format!("system/icons/{theme}/apps/system-file-manager.png"), "");
        }
        f.theme("system", "hicolor", "", apps);
        for name in ["pcmanfm-qt", "org.xfce.thunar", "org.kde.dolphin", "otro"] {
            f.file(&format!("system/icons/hicolor/apps/{name}.png"), "");
        }
        let found = |preferred: &[&str], name: &str| {
            let preferred: Vec<_> = preferred.iter().map(|theme| theme.to_string()).collect();
            let path = Icons::new(&f.dirs, &preferred).find(name, 48, 1).unwrap();
            path.file_stem().unwrap().to_string_lossy().into_owned()
        };
        for name in ["pcmanfm-qt", "org.xfce.thunar", "org.kde.dolphin"] {
            assert_eq!(found(&["Windows-7"], name), "system-file-manager");
            // Con un tema elegido que no es de Windows, cada uno muestra el suyo.
            assert_eq!(found(&["Papirus", "Windows-7"], name), name);
        }
        assert_eq!(found(&["Windows-7"], "otro"), "otro");
        // Si ningún tema trae el del gestor de archivos, queda el propio.
        assert_eq!(found(&["Win11"], "pcmanfm-qt"), "pcmanfm-qt");
    }
}
