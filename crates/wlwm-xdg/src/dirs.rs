//! Carpetas de la especificación de directorios base y las del usuario.

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

use crate::read_text;

const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    pub home: PathBuf,
    pub config: PathBuf,
    /// Datos del usuario y después los del sistema, en orden de prioridad.
    pub data: Vec<PathBuf>,
    /// Configuración del sistema, en orden de prioridad.
    pub config_system: Vec<PathBuf>,
}

impl Dirs {
    pub fn from_env() -> Self {
        Self::from(|name| env::var_os(name))
    }

    /// Una ruta relativa no vale: la especificación pide ignorarla.
    pub fn from(var: impl Fn(&str) -> Option<OsString>) -> Self {
        let path = |name: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let list = |name: &str, default: &str| {
            let value = var(name).filter(|value| !value.is_empty());
            env::split_paths(&value.unwrap_or_else(|| default.into()))
                .filter(|path| path.is_absolute())
                .collect::<Vec<_>>()
        };
        let home = path("HOME").unwrap_or_else(|| "/".into());
        let mut data = vec![path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"))];
        data.extend(list("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
        // Flatpak y Snap publican sus aplicaciones acá. Al iniciar sesión sin su integración, estas
        // carpetas no figuran en la variable.
        data.extend([
            home.join(".local/share/flatpak/exports/share"),
            "/var/lib/flatpak/exports/share".into(),
            "/var/lib/snapd/desktop".into(),
        ]);
        let mut seen = Vec::new();
        data.retain(|path| {
            let new = !seen.contains(path);
            seen.push(path.clone());
            new
        });
        Self {
            config: path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            config_system: list("XDG_CONFIG_DIRS", "/etc/xdg"),
            home,
            data,
        }
    }

    /// Carpeta Escritorio, según `user-dirs.dirs`. `None` si apunta a la carpeta personal, que es
    /// como se indica que no hay.
    pub fn desktop(&self) -> Option<PathBuf> {
        self.user("DESKTOP", "Desktop")
    }

    /// Otra carpeta del usuario, como `DOCUMENTS`. Sin configurar, es `default`.
    pub fn user(&self, name: &str, default: &str) -> Option<PathBuf> {
        let configured = read_text(&self.config.join("user-dirs.dirs"), MAX_BYTES)
            .ok()
            .and_then(|text| user_dir(&text, &format!("XDG_{name}_DIR"), &self.home));
        let path = configured.unwrap_or_else(|| self.home.join(default));
        (path != self.home).then_some(path)
    }
}

/// Busca `name="$HOME/algo"` o `name="/algo"`.
fn user_dir(text: &str, name: &str, home: &Path) -> Option<PathBuf> {
    text.lines().rev().find_map(|line| {
        let value = line.trim().strip_prefix(name)?.trim_start().strip_prefix('=')?;
        let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
        let mut plain = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            plain.extend(if c == '\\' { chars.next() } else { Some(c) });
        }
        match plain.strip_prefix("$HOME") {
            Some("") => Some(home.to_owned()),
            Some(rest) => Some(home.join(rest.strip_prefix('/')?.trim_end_matches('/'))),
            None => Some(PathBuf::from(plain)).filter(|path| path.is_absolute()),
        }
        .map(|path| {
            if path == home.join("") {
                home.to_owned()
            } else {
                path
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_relative_paths() {
        let dirs = Dirs::from(|name| match name {
            "HOME" => Some("/h".into()),
            "XDG_CONFIG_HOME" => Some("relativa".into()),
            "XDG_DATA_DIRS" => Some("/a:b:/c:/a".into()),
            _ => None,
        });
        assert_eq!(dirs.config, Path::new("/h/.config"));
        assert_eq!(
            dirs.data[..3],
            [PathBuf::from("/h/.local/share"), "/a".into(), "/c".into()]
        );
        assert_eq!(dirs.data.len(), 6);
        assert_eq!(dirs.config_system, [Path::new("/etc/xdg")]);
    }

    #[test]
    fn desktop_folder() {
        let home = Path::new("/h");
        let dir = |line: &str| user_dir(line, "XDG_DESKTOP_DIR", home);
        assert_eq!(
            dir("XDG_DESKTOP_DIR=\"$HOME/Escritorio\""),
            Some("/h/Escritorio".into())
        );
        assert_eq!(dir("XDG_DESKTOP_DIR=\"/otro lado\""), Some("/otro lado".into()));
        assert_eq!(dir("XDG_DESKTOP_DIR=\"$HOME/\""), Some("/h".into()));
        assert_eq!(dir("XDG_DESKTOP_DIR=\"$HOME\""), Some("/h".into()));
        assert_eq!(dir("# XDG_DESKTOP_DIR=\"$HOME/x\""), None);
        assert_eq!(dir("XDG_DESKTOP_DIR=\"relativa\""), None);
    }
}
