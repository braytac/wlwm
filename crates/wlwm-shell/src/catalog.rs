//! Aplicaciones instaladas y cuáles van en el menú.

use wlwm_xdg::{apps::Apps, entry::Entry, launch};

use crate::search::plain;

/// `XDG_CURRENT_DESKTOP` de la sesión.
pub const DESKTOP: &str = "wlwm";

/// Los que se ponen en el menú inicio apenas están instalados.
const FEATURED: [&str; 4] = ["artcraft-launcher", "wordcraft", "gridcraft", "photocraft"];

/// Grupo del menú, según las categorías principales de freedesktop.org.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Accessories,
    Development,
    Education,
    Games,
    Graphics,
    Internet,
    Multimedia,
    Office,
    Science,
    Settings,
    System,
    /// Los que no declaran ninguna.
    Other,
}

impl Category {
    pub const ALL: [Self; 12] = [
        Self::Accessories,
        Self::Development,
        Self::Education,
        Self::Games,
        Self::Graphics,
        Self::Internet,
        Self::Multimedia,
        Self::Office,
        Self::Science,
        Self::Settings,
        Self::System,
        Self::Other,
    ];

    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Utility" => Self::Accessories,
            "Development" => Self::Development,
            "Education" => Self::Education,
            "Game" => Self::Games,
            "Graphics" => Self::Graphics,
            "Network" => Self::Internet,
            "AudioVideo" | "Audio" | "Video" => Self::Multimedia,
            "Office" => Self::Office,
            "Science" => Self::Science,
            "Settings" => Self::Settings,
            "System" => Self::System,
            _ => return None,
        })
    }

    /// Un programa va en todas las categorías que declara.
    pub fn holds(self, entry: &Entry) -> bool {
        let mut named = entry.categories.iter().filter_map(|name| Self::named(name));
        match self {
            Self::Other => named.next().is_none(),
            category => named.any(|other| other == category),
        }
    }
}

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
            // La entrada de wlwm para un AppImage sobra si el programa ya tiene la suya.
            .filter(|(id, _)| {
                id.strip_prefix("wlwm-craft-")
                    .is_none_or(|rest| apps.get(&format!("ai.storyteller.{rest}")).is_none())
            })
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

    /// Los de [`FEATURED`] que están en el menú, con su id.
    pub fn featured(&self) -> Vec<(&'static str, String)> {
        FEATURED
            .into_iter()
            .filter_map(|name| {
                let ids = [
                    format!("ai.storyteller.{name}.desktop"),
                    format!("wlwm-craft-{name}.desktop"),
                ];
                let id = ids.into_iter().find(|id| self.menu.contains(id))?;
                Some((name, id))
            })
            .collect()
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
    fn categories_come_from_the_desktop_files() {
        let catalog = catalog(&[
            (
                "a.desktop",
                "Name=a\nExec=x\nCategories=GTK;Office;Graphics;Viewer;",
            ),
            ("b.desktop", "Name=b\nExec=x\nCategories=Audio;AudioVideo;"),
            ("c.desktop", "Name=c\nExec=x\nCategories=X-Propia;"),
            ("d.desktop", "Name=d\nExec=x"),
        ]);
        let of = |id: &str| {
            let entry = catalog.apps.get(id).unwrap();
            let all = Category::ALL.into_iter();
            all.filter(|category| category.holds(entry)).collect::<Vec<_>>()
        };
        assert_eq!(of("a.desktop"), [Category::Graphics, Category::Office]);
        assert_eq!(of("b.desktop"), [Category::Multimedia]);
        assert_eq!(of("c.desktop"), [Category::Other]);
        assert_eq!(of("d.desktop"), [Category::Other]);
    }

    #[test]
    fn craft_apps_go_once_and_first_in_their_own_entry() {
        let catalog = catalog(&[
            ("ai.storyteller.wordcraft.desktop", "Name=WordCraft\nExec=x"),
            ("wlwm-craft-wordcraft.desktop", "Name=WordCraft\nExec=x"),
            ("wlwm-craft-gridcraft.desktop", "Name=GridCraft\nExec=x"),
            ("ai.storyteller.filmcraft.desktop", "Name=FilmCraft\nExec=x"),
        ]);
        assert_eq!(catalog.shown().count(), 3);
        let featured = catalog.featured();
        assert_eq!(
            featured,
            [
                ("wordcraft", "ai.storyteller.wordcraft.desktop".to_owned()),
                ("gridcraft", "wlwm-craft-gridcraft.desktop".to_owned()),
            ]
        );
    }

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
