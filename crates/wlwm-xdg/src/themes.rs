//! Qué temas de programas, íconos y cursores están instalados.

use std::path::{Path, PathBuf};

use crate::dirs::Dirs;

/// Vienen dentro de GTK 3.
const BUILTIN_GTK: [&str; 3] = ["Adwaita", "Adwaita-dark", "HighContrast"];

/// Primer tema de GTK 3 de `names` que se puede usar.
pub fn gtk<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    names.iter().map(String::as_str).find(|name| {
        BUILTIN_GTK.contains(name)
            || places(dirs, ".themes", "themes", name).any(|theme| theme.join("gtk-3.0/gtk.css").is_file())
    })
}

/// Primer tema de íconos de `names` instalado.
pub fn icons<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    installed_icons(dirs, names, |theme| theme.join("index.theme").is_file())
}

/// Primer tema de cursores de `names` instalado.
pub fn cursor<'a>(dirs: &Dirs, names: &'a [String]) -> Option<&'a str> {
    installed_icons(dirs, names, |theme| theme.join("cursors").is_dir())
}

fn installed_icons<'a>(dirs: &Dirs, names: &'a [String], usable: fn(&Path) -> bool) -> Option<&'a str> {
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
            gtk(&dirs, &names(&["Falta", "Adwaita-dark"])),
            Some("Adwaita-dark")
        );
        let wanted = names(&["../data/icons/Flechas", "", "Flechas", "Figuras"]);
        assert_eq!(icons(&dirs, &wanted), Some("Figuras"));
        assert_eq!(cursor(&dirs, &wanted), Some("Flechas"));
        assert_eq!(cursor(&dirs, &names(&["Figuras"])), None);
    }
}
