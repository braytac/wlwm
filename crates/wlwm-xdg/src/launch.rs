//! Abre aplicaciones y archivos.

use std::{
    ffi::OsString,
    io,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
};

use crate::{
    entry::{Action, Entry, Kind},
    exec::{Context, Target},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no hay un programa para abrir {0}")]
    NoApp(String),
    #[error("{0} es un enlace, no una aplicación")]
    NotAnApp(String),
    #[error("no se pudo abrir `{program}`: {source}")]
    Spawn { program: String, source: io::Error },
}

/// Con qué se abre un programa.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct How {
    /// Comando que recibe a los programas de consola.
    pub terminal: Vec<String>,
    /// Permiso de `xdg-activation`: deja que una ventana ya abierta pase al frente.
    pub token: Option<String>,
}

/// Abre `entry` con `targets`.
pub fn open(entry: &Entry, targets: &[Target], how: &How) -> Result<(), Error> {
    for command in commands(entry, targets, &how.terminal)? {
        spawn(&command.0, command.1, how.token.as_deref())?;
    }
    Ok(())
}

/// Ejecuta una de las acciones extra de `entry`, como «Ventana nueva».
pub fn open_action(entry: &Entry, action: &Action, how: &How) -> Result<(), Error> {
    let mut variant = entry.clone();
    if let Kind::Application { exec, .. } = &mut variant.kind {
        exec.clone_from(&action.exec);
    }
    open(&variant, &[], how)
}

type Prepared<'a> = (Vec<OsString>, Option<&'a Path>);

fn commands<'a>(
    entry: &'a Entry,
    targets: &[Target],
    terminal: &[String],
) -> Result<Vec<Prepared<'a>>, Error> {
    let Kind::Application {
        exec,
        path,
        terminal: in_terminal,
    } = &entry.kind
    else {
        return Err(Error::NotAnApp(entry.name.clone()));
    };
    let context = Context {
        targets,
        name: &entry.name,
        icon: entry.icon.as_deref(),
        entry: Some(&entry.file),
    };
    let prefix = if *in_terminal { terminal } else { &[] };
    Ok(exec
        .commands(context)
        .into_iter()
        .map(|command| {
            let all = prefix.iter().map(OsString::from).chain(command).collect();
            (all, path.as_deref())
        })
        .collect())
}

/// Ejecuta un comando directo, sin shell, en `folder` o en la carpeta personal. No espera a que
/// termine.
pub fn spawn(command: &[OsString], folder: Option<&Path>, token: Option<&str>) -> Result<(), Error> {
    let Some((program, arguments)) = command.split_first() else {
        return Ok(());
    };
    let mut process = Command::new(program);
    process
        .args(arguments)
        .stdin(Stdio::null())
        // Grupo propio: cortar a quien lo abrió no lo corta a él.
        .process_group(0);
    // GTK 3 todavía lee la segunda. Una heredada sería de otro programa.
    for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
        match token {
            Some(token) => process.env(name, token),
            None => process.env_remove(name),
        };
    }
    // Sin carpeta propia arranca en la del usuario, no en la de quien lo abre.
    let home = std::env::home_dir();
    if let Some(folder) = folder.or(home.as_deref()).filter(|folder| folder.is_dir()) {
        process.current_dir(folder);
    }
    match process.spawn() {
        Ok(mut child) => {
            // Alguien tiene que esperarlo, o al terminar queda como proceso zombi.
            std::thread::spawn(move || child.wait());
            Ok(())
        }
        Err(source) => Err(Error::Spawn {
            program: program.to_string_lossy().into_owned(),
            source,
        }),
    }
}

/// Verdadero si `program` existe y se puede ejecutar, en una ruta o en `$PATH`.
pub fn is_installed(program: &str) -> bool {
    let executable = |path: &Path| {
        path.metadata()
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return executable(Path::new(program));
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&paths).any(|folder| executable(&folder.join(program)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Locale;

    fn entry(lines: &str) -> Entry {
        let text = format!("[Desktop Entry]\nType=Application\nName=X\n{lines}\n");
        Entry::parse(Path::new("/x.desktop"), &text, &Locale::default()).unwrap()
    }

    #[test]
    fn console_programs_go_in_the_terminal() {
        let entry = entry("Exec=vim %f\nTerminal=true\nPath=/tmp");
        let commands = commands(
            &entry,
            &[Target::File("/a b".into())],
            &["foot".into(), "-e".into()],
        )
        .unwrap();
        assert_eq!(
            commands,
            [(
                ["foot", "-e", "vim", "/a b"].map(OsString::from).to_vec(),
                Some(Path::new("/tmp"))
            )]
        );
    }

    #[test]
    fn a_file_name_cannot_run_anything() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("salida");
        let trap = dir.path().join("trampa");
        let file = Target::File(format!("$(touch {0}); touch {0} `touch {0}`", trap.display()).into());
        let entry = entry(&format!("Exec=cp /etc/hostname {} %f", output.display()));
        // `cp` recibe el nombre raro como un solo argumento y falla, sin ejecutar nada.
        open(&entry, &[file], &How::default()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!trap.exists());
    }

    #[test]
    fn missing_programs_are_errors() {
        let error = open(&entry("Exec=/no/existe"), &[], &How::default()).unwrap_err();
        assert!(error.to_string().contains("/no/existe"), "{error}");
        assert!(is_installed("sh") && is_installed("/bin/sh"));
        assert!(!is_installed("no-existe-xyz") && !is_installed("/etc/passwd"));
    }
}
