//! Programas que arrancan con la sesión, según la especificación de inicio automático.

use std::{collections::BTreeMap, ffi::OsString, fs, io, path::PathBuf};

use crate::{dirs::Dirs, entry::Entry, ini, locale::Locale, read_text, write_text};

const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Nombre del archivo, que lo identifica.
    pub id: OsString,
    pub entry: Entry,
    pub enabled: bool,
}

/// Las del usuario tapan a las del sistema con el mismo nombre. No figuran las que son para otro
/// escritorio ni las de un programa que no está.
pub fn list(dirs: &Dirs, locale: &Locale, desktop: &str) -> Vec<Item> {
    let mut found: BTreeMap<OsString, PathBuf> = BTreeMap::new();
    for folder in folders(dirs) {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = file.path();
            if path.extension().is_some_and(|extension| extension == "desktop") {
                found.entry(file.file_name()).or_insert(path);
            }
        }
    }
    let mut items: Vec<Item> = found
        .into_iter()
        .filter_map(|(id, path)| {
            let text = read_text(&path, MAX_BYTES).ok()?;
            let entry = Entry::parse(&path, &text, locale).ok()?;
            let named = |list: &[String]| list.iter().any(|name| name == desktop);
            let ours =
                (entry.only_show_in.is_empty() || named(&entry.only_show_in)) && !named(&entry.not_show_in);
            let installed = entry.try_exec.as_deref().is_none_or(crate::launch::is_installed);
            let enabled = !entry.hidden;
            (ours && installed).then_some(Item { id, entry, enabled })
        })
        .collect();
    items.sort_by_key(|item| item.entry.name.to_lowercase());
    items
}

fn folders(dirs: &Dirs) -> impl Iterator<Item = PathBuf> {
    std::iter::once(&dirs.config)
        .chain(&dirs.config_system)
        .map(|folder| folder.join("autostart"))
}

/// Activa o desactiva una, en la carpeta del usuario. La del sistema no se toca.
pub fn enable(dirs: &Dirs, item: &Item, enabled: bool) -> io::Result<()> {
    let text = read_text(&item.entry.file, MAX_BYTES)?;
    let text = ini::set(&text, "Desktop Entry", "Hidden", &(!enabled).to_string());
    write_text(&dirs.config.join("autostart").join(&item.id), &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_entry_is_disabled_from_the_user_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = |name: &str| root.path().join(name).into_os_string();
        let dirs = Dirs::from(|name| match name {
            "HOME" => Some(folder("home")),
            "XDG_CONFIG_DIRS" => Some(folder("etc")),
            _ => None,
        });
        let system = root.path().join("etc/autostart");
        fs::create_dir_all(&system).unwrap();
        let entry = "[Desktop Entry]\nType=Application\nName=Reloj\nExec=reloj\n";
        fs::write(system.join("reloj.desktop"), entry).unwrap();
        fs::write(system.join("otro.desktop"), format!("{entry}OnlyShowIn=GNOME;\n")).unwrap();
        let list = || list(&dirs, &Locale::new("es"), "wlwm");
        let items = list();
        assert_eq!((items.len(), items[0].enabled), (1, true));

        enable(&dirs, &items[0], false).unwrap();
        assert_eq!(fs::read_to_string(system.join("reloj.desktop")).unwrap(), entry);
        let items = list();
        assert_eq!((items.len(), items[0].enabled), (1, false));
        enable(&dirs, &items[0], true).unwrap();
        assert!(list()[0].enabled);
    }
}
