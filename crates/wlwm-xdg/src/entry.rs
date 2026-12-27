//! Archivos `.desktop`.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::{
    exec::{self, Exec},
    ini::{self, Group, Ini},
    locale::Locale,
    read_text,
};

const MAX_BYTES: u64 = 1 << 20;
const MAIN: &str = "Desktop Entry";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no se pudo leer: {0}")]
    Read(#[from] io::Error),
    #[error("{0}")]
    Syntax(String),
    #[error("falta {0}")]
    Missing(&'static str),
    #[error("Type={0} no es una aplicación ni un enlace")]
    Type(String),
    #[error(transparent)]
    Exec(#[from] exec::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Application {
        exec: Exec,
        /// Carpeta en la que arranca.
        path: Option<PathBuf>,
        terminal: bool,
    },
    Link {
        url: String,
    },
}

/// Acción extra de una aplicación, como «Ventana nueva».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub exec: Exec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub file: PathBuf,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    pub icon: Option<String>,
    pub kind: Kind,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub actions: Vec<Action>,
    /// No va en los menús, pero puede abrir archivos.
    pub no_display: bool,
    /// Equivale a no existir.
    pub hidden: bool,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
    /// Programa que tiene que existir para mostrarla.
    pub try_exec: Option<String>,
    /// Se puede abrir por D-Bus. Mientras tanto se usa `Exec`.
    pub dbus_activatable: bool,
}

impl Entry {
    pub fn load(file: &Path, locale: &Locale) -> Result<Self, Error> {
        Self::parse(file, &read_text(file, MAX_BYTES)?, locale)
    }

    pub fn parse(file: &Path, text: &str, locale: &Locale) -> Result<Self, Error> {
        let ini = Ini::parse(text).map_err(Error::Syntax)?;
        let main = ini
            .group(MAIN)
            .ok_or(Error::Missing("el grupo [Desktop Entry]"))?;
        let text = |key| self::text(main, key);
        let localized = |key| self::localized(main, key, locale);
        let flag = |key| main.get(key).is_some_and(|value| value == "true");
        let list = |key| main.get(key).map(|value| ini::list(value)).unwrap_or_default();

        let hidden = flag("Hidden");
        let kind = match main.get("Type").map(String::as_str) {
            Some("Application") => Kind::Application {
                exec: Exec::parse(&text("Exec").ok_or(Error::Missing("Exec"))?)?,
                path: text("Path").map(PathBuf::from),
                terminal: flag("Terminal"),
            },
            Some("Link") => Kind::Link {
                url: text("URL").ok_or(Error::Missing("URL"))?,
            },
            Some(other) => return Err(Error::Type(other.to_owned())),
            None => return Err(Error::Missing("Type")),
        };
        // Una acción mal escrita no descarta la aplicación.
        let actions = list("Actions")
            .into_iter()
            .filter_map(|id| {
                let group = ini.group(&format!("Desktop Action {id}"))?;
                Some(Action {
                    name: self::localized(group, "Name", locale)?,
                    icon: self::localized(group, "Icon", locale),
                    exec: Exec::parse(&self::text(group, "Exec")?).ok()?,
                    id,
                })
            })
            .collect();
        Ok(Self {
            file: file.to_owned(),
            name: localized("Name").ok_or(Error::Missing("Name"))?,
            generic_name: localized("GenericName"),
            comment: localized("Comment"),
            keywords: locale
                .pick(main, "Keywords")
                .map(|value| ini::list(value))
                .unwrap_or_default(),
            icon: localized("Icon"),
            kind,
            categories: list("Categories"),
            mime_types: list("MimeType"),
            startup_wm_class: text("StartupWMClass"),
            actions,
            no_display: flag("NoDisplay"),
            hidden,
            only_show_in: list("OnlyShowIn"),
            not_show_in: list("NotShowIn"),
            try_exec: text("TryExec"),
            dbus_activatable: flag("DBusActivatable"),
        })
    }

    /// Verdadero si va en los menús de los escritorios `desktops` (`XDG_CURRENT_DESKTOP`).
    pub fn shown_in(&self, desktops: &[&str]) -> bool {
        let named = |list: &[String]| list.iter().any(|name| desktops.contains(&name.as_str()));
        !self.hidden
            && !self.no_display
            && (self.only_show_in.is_empty() || named(&self.only_show_in))
            && !named(&self.not_show_in)
    }
}

fn text(group: &Group, key: &str) -> Option<String> {
    group
        .get(key)
        .map(|value| ini::unescape(value))
        .filter(|value| !value.is_empty())
}

fn localized(group: &Group, key: &str, locale: &Locale) -> Option<String> {
    locale
        .pick(group, key)
        .map(|value| ini::unescape(value))
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITOR: &str = "\
[Desktop Entry]
Type=Application
Name=Editor
Name[es]=Editor de texto
Name[es_AR]=Editorcito
GenericName[es]=Editor
Comment=Edit\\sfiles
Keywords=text;edit;
Keywords[es]=texto;notas;
Exec=editor %U
Icon=editor
MimeType=text/plain;text/x-log;
Actions=new;rota;falta;
OnlyShowIn=wlwm;XFCE;

[Desktop Action new]
Name=New window
Name[es]=Ventana nueva
Exec=editor --new

[Desktop Action rota]
Name=Rota
Exec=editor \"sin cerrar
";

    fn parse(text: &str, locale: &str) -> Result<Entry, Error> {
        Entry::parse(Path::new("/x/editor.desktop"), text, &Locale::new(locale))
    }

    #[test]
    fn localized_texts() {
        let entry = parse(EDITOR, "es_AR.UTF-8").unwrap();
        assert_eq!(entry.name, "Editorcito");
        assert_eq!(entry.generic_name.as_deref(), Some("Editor"));
        assert_eq!(entry.keywords, ["texto", "notas"]);
        assert_eq!(entry.comment.as_deref(), Some("Edit files"));
        assert_eq!(parse(EDITOR, "es_ES").unwrap().name, "Editor de texto");
        let english = parse(EDITOR, "en_US").unwrap();
        assert_eq!((english.name.as_str(), english.generic_name), ("Editor", None));
    }

    #[test]
    fn broken_actions_are_skipped() {
        let entry = parse(EDITOR, "es").unwrap();
        let names: Vec<_> = entry.actions.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Ventana nueva"]);
    }

    #[test]
    fn visibility() {
        let entry = parse(EDITOR, "").unwrap();
        assert!(entry.shown_in(&["wlwm"]));
        assert!(!entry.shown_in(&["GNOME"]));
        let with = |line: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName=X\nExec=x\n{line}\n");
            parse(&text, "").unwrap().shown_in(&["wlwm"])
        };
        assert!(with(""));
        assert!(!with("NotShowIn=wlwm;"));
        assert!(!with("NoDisplay=true"));
        assert!(!with("Hidden=true"));
    }

    #[test]
    fn invalid_entries_say_why() {
        for (text, expected) in [
            ("", "[Desktop Entry]"),
            ("hola", "línea 1"),
            ("[Desktop Entry]\nName=X", "Type"),
            ("[Desktop Entry]\nType=Application\nName=X", "Exec"),
            ("[Desktop Entry]\nType=Application\nExec=x", "Name"),
            (
                "[Desktop Entry]\nType=Application\nName=X\nExec=x \"y",
                "comillas",
            ),
            ("[Desktop Entry]\nType=Directory\nName=X", "Directory"),
            ("[Desktop Entry]\nType=Link\nName=X", "URL"),
        ] {
            let error = parse(text, "").unwrap_err().to_string();
            assert!(error.contains(expected), "{text:?}: {error}");
        }
    }
}
