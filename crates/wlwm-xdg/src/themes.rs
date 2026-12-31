//! Qué temas de programas, íconos y cursores están instalados.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use crate::{dirs::Dirs, ini::Ini, locale::Locale, read_text};

/// Vienen dentro de GTK 3. `Adwaita-dark` no: sin instalarlo, GTK muestra el claro.
const BUILTIN_GTK: [&str; 2] = ["Adwaita", "HighContrast"];

/// Tamaño máximo de un `index.theme`. El de un tema grande pasa de 100 KB.
const MAX_BYTES: u64 = 1 << 20;

/// Un tema que se puede elegir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Nombre de su carpeta.
    pub id: String,
    pub name: String,
    /// `None` si viene dentro de GTK.
    pub folder: Option<PathBuf>,
}

/// Los temas de GTK 3 instalados, por nombre.
pub fn installed_gtk(dirs: &Dirs, locale: &Locale) -> Vec<Theme> {
    let mut found = scan(dirs, ".themes", "themes", |folder| {
        folder
            .join("gtk-3.0/gtk.css")
            .is_file()
            .then(|| theme_name(folder, "X-GNOME-Metatheme", locale).flatten())
    });
    for id in BUILTIN_GTK {
        found.entry(id.to_owned()).or_insert_with(|| Theme {
            id: id.to_owned(),
            name: id.to_owned(),
            folder: None,
        });
    }
    sorted(found)
}

/// Los temas de íconos instalados, por nombre. Los que solo traen cursores no figuran.
pub fn installed_icons(dirs: &Dirs, locale: &Locale) -> Vec<Theme> {
    sorted(scan(dirs, ".icons", "icons", |folder| {
        theme_name(folder, "Icon Theme", locale)
    }))
}

fn sorted(found: BTreeMap<String, Theme>) -> Vec<Theme> {
    let mut themes: Vec<Theme> = found.into_values().collect();
    themes.sort_by_key(|theme| theme.name.to_lowercase());
    themes
}

/// `usable` da `None` si la carpeta no es un tema, y adentro el nombre que declara. Gana la
/// primera carpeta que tiene cada tema.
fn scan(
    dirs: &Dirs,
    home: &str,
    data: &str,
    usable: impl Fn(&Path) -> Option<Option<String>>,
) -> BTreeMap<String, Theme> {
    let mut found = BTreeMap::new();
    let folders = dirs.data.iter().map(|folder| folder.join(data));
    for folder in std::iter::once(dirs.home.join(home)).chain(folders) {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        for entry in entries {
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            if id.starts_with('.') || found.contains_key(&id) {
                continue;
            }
            if let Some(name) = usable(&entry.path()) {
                let theme = Theme {
                    name: name.unwrap_or_else(|| id.clone()),
                    folder: Some(entry.path()),
                    id: id.clone(),
                };
                found.insert(id, theme);
            }
        }
    }
    found
}

/// Nombre que declara un `index.theme`. `None` si no se puede elegir: no hay archivo, está
/// oculto o es de íconos y no dice en qué carpetas los tiene.
fn theme_name(folder: &Path, group: &str, locale: &Locale) -> Option<Option<String>> {
    let text = read_text(&folder.join("index.theme"), MAX_BYTES).ok()?;
    let index = Ini::parse(&text).ok()?;
    let main = index.group("Icon Theme");
    if group == "Icon Theme" {
        let main = main?;
        let hidden = main.get("Hidden").is_some_and(|value| value == "true");
        let empty = main
            .get("Directories")
            .is_none_or(|value| value.trim().is_empty());
        // `hicolor` es el respaldo de todos: solo trae los íconos de cada programa.
        if hidden || empty || folder.ends_with("hicolor") {
            return None;
        }
    }
    let section = index.group(group).or_else(|| index.group("Desktop Entry"));
    let name = section.and_then(|section| locale.pick(section, "Name"));
    Some(name.cloned().filter(|name| !name.trim().is_empty()))
}

/// Primer tema de GTK 3 de `names` que se puede usar.
pub fn gtk<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    names.iter().map(String::as_str).find(|name| {
        BUILTIN_GTK.contains(name)
            || places(dirs, ".themes", "themes", name).any(|theme| theme.join("gtk-3.0/gtk.css").is_file())
    })
}

/// El CSS de un tema de GTK 3 sin la variante oscura, como lo elige GTK: el de la versión más
/// nueva. Los que vienen dentro de GTK salen de sus recursos.
pub fn gtk_css(dirs: &Dirs, name: &str) -> Option<String> {
    if BUILTIN_GTK.contains(&name) {
        return Some(format!("resource:///org/gtk/libgtk/theme/{name}/gtk.css"));
    }
    places(dirs, ".themes", "themes", name).find_map(|theme| {
        let versions = (0..=24).rev().step_by(2);
        let css = versions
            .map(|minor| theme.join(format!("gtk-3.{minor}/gtk.css")))
            .find(|css| css.is_file())?;
        css.into_os_string().into_string().ok()
    })
}

/// Primer tema de íconos de `names` instalado. Uno oculto, que solo completa a otro, no cuenta si
/// ese otro falta.
pub fn icons<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    let index = |name: &str| {
        places(dirs, ".icons", "icons", name)
            .map(|theme| theme.join("index.theme"))
            .find(|index| index.is_file())
    };
    names.iter().map(String::as_str).find(|name| {
        let Some(path) = index(name) else {
            return false;
        };
        let text = read_text(&path, MAX_BYTES).unwrap_or_default();
        let parsed = Ini::parse(&text).ok();
        let main = parsed.as_ref().and_then(|parsed| parsed.group("Icon Theme"));
        let Some(main) = main.filter(|main| main.get("Hidden").is_some_and(|value| value == "true")) else {
            return true;
        };
        let completed = main.get("Inherits").and_then(|names| names.split(',').next());
        completed.is_none_or(|name| index(name.trim()).is_some())
    })
}

/// Primer tema de íconos de `names` instalado que se puede elegir: saltea los que solo completan a otro.
pub fn main_icons<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    first_icons(dirs, names, |theme| {
        theme_name(theme, "Icon Theme", &Locale::default()).is_some()
    })
}

/// Primer tema de cursores de `names` instalado.
pub fn cursor<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    first_icons(dirs, names, |theme| theme.join("cursors").is_dir())
}

fn first_icons<'a>(dirs: &Dirs, names: &'a [String], usable: fn(&Path) -> bool) -> Option<&'a str> {
    let mut names = names.iter().map(String::as_str);
    names.find(|name| places(dirs, ".icons", "icons", name).any(|theme| usable(&theme)))
}

/// Dónde puede estar un tema. Un nombre con barras no es un tema.
fn places(dirs: &Dirs, home: &str, data: &str, name: &str) -> impl Iterator<Item = PathBuf> {
    let valid = !name.is_empty() && !name.starts_with('.') && !name.contains('/');
    let folders = dirs.data.iter().map(|folder| folder.join(data));
    std::iter::once(dirs.home.join(home))
        .chain(folders)
        .filter(move |_| valid)
        .map(|folder| folder.join(name))
        .collect::<Vec<_>>()
        .into_iter()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_first_installed_theme_wins() {
        let home = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            home: home.path().to_owned(),
            config: home.path().join("config"),
            data: vec![home.path().join("data")],
            config_system: Vec::new(),
        };
        let names = |list: &[&str]| list.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let write = |path: &str| {
            let path = home.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        };
        write(".themes/Viejo/gtk-2.0/gtkrc");
        write("data/themes/Nuevo/gtk-3.0/gtk.css");
        write(".icons/Figuras/index.theme");
        write("data/icons/Flechas/cursors/default");

        let wanted = names(&["Falta", "Viejo", "Nuevo", "Adwaita"]);
        assert_eq!(gtk(&dirs, &wanted), Some("Nuevo"));
        assert_eq!(
            gtk(&dirs, &names(&["Adwaita-dark", "HighContrast"])),
            Some("HighContrast")
        );
        let wanted = names(&["../data/icons/Flechas", "", "Flechas", "Figuras"]);
        assert_eq!(icons(&dirs, &wanted), Some("Figuras"));
        assert_eq!(cursor(&dirs, &wanted), Some("Flechas"));
        assert_eq!(cursor(&dirs, &names(&["Figuras"])), None);

        // Uno oculto espera al que completa.
        write("data/icons/extra/index.theme");
        let index = "[Icon Theme]\nHidden=true\nInherits=Completo,hicolor\n";
        fs::write(home.path().join("data/icons/extra/index.theme"), index).unwrap();
        let wanted = names(&["extra", "Figuras"]);
        assert_eq!(icons(&dirs, &wanted), Some("Figuras"));
        write("data/icons/Completo/index.theme");
        assert_eq!(icons(&dirs, &wanted), Some("extra"));
    }

    #[test]
    fn only_themes_that_can_be_chosen_are_listed() {
        let home = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            home: home.path().to_owned(),
            config: home.path().join("config"),
            data: vec![home.path().join("data")],
            config_system: Vec::new(),
        };
        let write = |path: &str, text: &str| {
            let path = home.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let icons = "[Icon Theme]\nName=Uno\nName[es]=Primero\nDirectories=16x16\n";
        write(".icons/uno/index.theme", icons);
        write("data/icons/uno/index.theme", &icons.replace("Primero", "Tapado"));
        write("data/icons/dos/index.theme", "[Icon Theme]\nDirectories=16x16\n");
        write("data/icons/flechas/index.theme", "[Icon Theme]\nName=Flechas\n");
        write(
            "data/icons/oculto/index.theme",
            &(icons.to_owned() + "Hidden=true\n"),
        );
        write("data/icons/hicolor/index.theme", icons);
        write("data/icons/roto/index.theme", "no es un tema");
        write("data/themes/Nuevo/gtk-3.0/gtk.css", "");
        write("data/themes/Viejo/gtk-2.0/gtkrc", "");
        write("data/themes/Adwaita/index.theme", "");

        let wanted = ["oculto", "flechas", "dos", "uno"].map(String::from);
        assert_eq!(super::icons(&dirs, &wanted), Some("oculto"));
        assert_eq!(main_icons(&dirs, &wanted), Some("dos"));

        let names = |themes: Vec<Theme>| -> Vec<(String, String)> {
            themes.into_iter().map(|theme| (theme.id, theme.name)).collect()
        };
        let pair = |id: &str, name: &str| (id.to_owned(), name.to_owned());
        let locale = Locale::new("es_AR.UTF-8");
        assert_eq!(
            names(installed_icons(&dirs, &locale)),
            [pair("dos", "dos"), pair("uno", "Primero")]
        );
        assert_eq!(
            names(installed_gtk(&dirs, &locale)),
            BUILTIN_GTK
                .into_iter()
                .chain(["Nuevo"])
                .map(|id| pair(id, id))
                .collect::<Vec<_>>()
        );
    }
}
