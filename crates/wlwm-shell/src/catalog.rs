//! Aplicaciones instaladas y cuáles van en el menú.

use wlwm_xdg::{apps::Apps, entry::Entry, launch};

use crate::search::plain;

/// `XDG_CURRENT_DESKTOP` de la sesión.
pub const DESKTOP: &str = "wlwm";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub apps: Apps,
    /// Las que van en el menú, por orden alfabético.
    menu: Vec<String>,
}

impl Catalog {
    /// Busca los programas de `TryExec`, así que va en el hilo de E/S.
    pub fn new(apps: Apps) -> Self {
        let installed = |entry: &Entry| entry.try_exec.as_deref().is_none_or(launch::is_installed);
        let mut menu: Vec<_> = apps
            .iter()
            .filter(|(_, entry)| entry.shown_in(&[DESKTOP]) && installed(entry))
            .map(|(id, entry)| (plain(&entry.name), id.to_owned()))
            .collect();
        menu.sort();
        Self {
            menu: menu.into_iter().map(|(_, id)| id).collect(),
            apps,
        }
    }

    /// Aplicaciones del menú, en orden.
    pub fn shown(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.menu
            .iter()
            .filter_map(|id| Some((id.as_str(), self.apps.get(id)?)))
    }

    /// Letra bajo la que va un nombre: `A` a `Z`, `#` para números y signos.
    pub fn letter(name: &str) -> char {
        match plain(name).chars().next() {
            Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or(c),
            _ => '#',
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::catalog;

    #[test]
    fn only_what_belongs_in_the_menu() {
        let catalog = catalog(&[
            ("b.desktop", "Name=écran\nExec=x"),
            ("a.desktop", "Name=Zorro\nExec=x\nTryExec=sh"),
            ("c.desktop", "Name=7 días\nExec=x"),
            ("d.desktop", "Name=Falta\nExec=x\nTryExec=/no/existe"),
            ("e.desktop", "Name=Oculta\nExec=x\nNoDisplay=true"),
            ("f.desktop", "Name=Otra\nExec=x\nNotShowIn=wlwm;"),
        ]);
        let names: Vec<_> = catalog.shown().map(|(_, entry)| entry.name.as_str()).collect();
        assert_eq!(names, ["7 días", "écran", "Zorro"]);
        let letters: String = names.iter().map(|name| Catalog::letter(name)).collect();
        assert_eq!(letters, "#EZ");
    }
}
