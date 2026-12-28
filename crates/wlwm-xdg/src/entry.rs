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
        // `Exec` es optativo si se puede abrir por D-Bus. Cuando está, se usa: así el programa
        // recibe el entorno de quien lo abre y su propio grupo de systemd.
        let bus_name = flag("DBusActivatable").then(|| bus_name(file)).flatten();
        let kind = match main.get("Type").map(String::as_str) {
            Some("Application") => Kind::Application {
                exec: match (text("Exec"), bus_name) {
                    (Some(exec), _) => Exec::parse(&exec)?,
                    (None, Some(name)) => Exec::parse(&format!("wlwmctl activate {name} %U"))?,
                    (None, None) => return Err(Error::Missing("Exec")),
                },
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
                    exec: match (self::text(group, "Exec"), bus_name) {
                        (Some(exec), _) => Exec::parse(&exec).ok()?,
                        (None, Some(name)) if is_plain(&id) => {
                            Exec::parse(&format!("wlwmctl action {name} {id}")).ok()?
                        }
                        _ => return None,
                    },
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

/// Nombre de D-Bus de una aplicación: el de su archivo.
fn bus_name(file: &Path) -> Option<&str> {
    let name = file.file_stem()?.to_str()?;
    (is_plain(name) && name.contains('.')).then_some(name)
}

/// Verdadero si `text` va igual en `Exec`, sin comillas ni escapes.
fn is_plain(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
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
    fn bus_activation_needs_no_exec() {
        let text = "[Desktop Entry]\nType=Application\nName=X\nDBusActivatable=true\nActions=new;\n\
                    [Desktop Action new]\nName=New\n";
        let parse = |path: &str| Entry::parse(Path::new(path), text, &Locale::default());
        let entry = parse("/a/org.x.App.desktop").unwrap();
        let expected = |line: &str| Exec::parse(line).unwrap();
        assert!(matches!(&entry.kind, Kind::Application { exec, .. }
            if *exec == expected("wlwmctl activate org.x.App %U")));
        assert_eq!(entry.actions[0].exec, expected("wlwmctl action org.x.App new"));
        // Sin un nombre de D-Bus válido no hay a quién pedírselo.
        assert!(matches!(parse("/a/x.desktop"), Err(Error::Missing("Exec"))));
        assert!(matches!(parse("/a/org.x y.desktop"), Err(Error::Missing("Exec"))));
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
