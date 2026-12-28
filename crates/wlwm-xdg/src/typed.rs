//! Lo que se escribe en Ejecutar o en una barra de dirección.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use crate::{
    exec::{Context, Exec, Target},
    launch,
};

#[derive(Debug, PartialEq)]
pub enum Typed {
    Target(Target),
    Command(Vec<OsString>),
}

/// Qué quiso abrir quien escribió `text`: un archivo, una dirección o un comando.
pub fn interpret(text: &str, home: &Path) -> Option<Typed> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    };
    let program = || launch::is_installed(&path.to_string_lossy());
    if path.is_absolute() && path.exists() && (path.is_dir() || !program()) {
        return Some(Typed::Target(Target::File(path)));
    }
    let scheme = text.split_once("://").map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric)) {
        return Some(Typed::Target(Target::Uri(text.to_owned())));
    }
    if text.starts_with("www.") {
        return Some(Typed::Target(Target::Uri(format!("https://{text}"))));
    }
    // Las comillas funcionan como en un `.desktop`, y `%` no es especial.
    let exec = Exec::parse(&text.replace('%', "%%")).ok()?;
    let mut command = exec.commands(Context::default()).pop()?;
    if let Some(rest) = command.first()?.to_str()?.strip_prefix("~/") {
        command[0] = home.join(rest).into();
    }
    Some(Typed::Command(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("nota.txt"), "").unwrap();
        let typed = |text: &str| interpret(text, home.path());
        let command = |parts: &[&str]| Some(Typed::Command(parts.iter().map(OsString::from).collect()));
        assert_eq!(
            typed("foot -T \"dos palabras\""),
            command(&["foot", "-T", "dos palabras"])
        );
        assert_eq!(typed(" date +%H "), command(&["date", "+%H"]));
        assert_eq!(typed("/bin/sh"), command(&["/bin/sh"]));
        assert_eq!(
            typed("~/nota.txt"),
            Some(Typed::Target(Target::File(home.path().join("nota.txt"))))
        );
        assert_eq!(typed("~"), Some(Typed::Target(Target::File(home.path().into()))));
        assert_eq!(typed("/tmp"), Some(Typed::Target(Target::File("/tmp".into()))));
        assert_eq!(
            typed("www.debian.org"),
            Some(Typed::Target(Target::Uri("https://www.debian.org".into())))
        );
        assert_eq!(
            typed("https://a.b/%20"),
            Some(Typed::Target(Target::Uri("https://a.b/%20".into())))
        );
        // Nada de esto llega a una shell.
        assert_eq!(typed("echo $(id); ls"), command(&["echo", "$(id);", "ls"]));
        assert_eq!(typed("\"sin cerrar"), None);
        assert_eq!(typed("  "), None);
    }
}
