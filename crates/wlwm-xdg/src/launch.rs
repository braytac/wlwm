//! Abre aplicaciones y archivos.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
};

use crate::{
    appimage::is_craft,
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
    /// Variables que se suman a las de quien lo abre.
    pub env: Vec<(&'static str, OsString)>,
}

/// Abre `entry` con `targets`.
pub fn open(entry: &Entry, targets: &[Target], how: &How) -> Result<(), Error> {
    for command in commands(entry, targets, &how.terminal)? {
        let id = entry.file.file_stem().unwrap_or(OsStr::new(&entry.name));
        start(&command.0, command.1, how, &id.to_string_lossy())?;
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
    let name = command.first().and_then(|program| Path::new(program).file_name());
    let how = How {
        token: token.map(str::to_owned),
        ..How::default()
    };
    start(command, folder, &how, &name.unwrap_or_default().to_string_lossy())
}

/// Le dice a Mesa que dibuje con la CPU.
const SOFTWARE: &str = "LIBGL_ALWAYS_SOFTWARE";

/// Verdadero si `id` tiene que dibujar con la CPU: con la aceleración 3D de VirtualBox, los programas
/// de Craft quedan en negro. `machine` es el nombre del equipo según DMI.
fn needs_software_rendering(id: &str, machine: &str) -> bool {
    is_craft(id) && machine.trim() == "VirtualBox"
}

/// `id` identifica a la aplicación ante systemd.
fn start(command: &[OsString], folder: Option<&Path>, how: &How, id: &str) -> Result<(), Error> {
    let Some((program, arguments)) = command.split_first() else {
        return Ok(());
    };
    // `systemd-run` no avisa si el programa falta: en ese caso se intenta sin él, y se sabe.
    let scoped = has_systemd() && is_installed(&program.to_string_lossy());
    let mut process = if scoped {
        let mut process = Command::new("systemd-run");
        process
            .args(["--user", "--scope", "--quiet", "--collect", "--slice=app.slice"])
            .arg(format!("--unit={}", scope_name(id)))
            .arg("--")
            .arg(program);
        process
    } else {
        Command::new(program)
    };
    process
        .args(arguments)
        .envs(how.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        // Grupo propio: cortar a quien lo abrió no lo corta a él.
        .process_group(0);
    // Si la variable ya viene puesta, manda lo que eligió el usuario: con 0 usa la aceleración.
    let machine = fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default();
    if std::env::var_os(SOFTWARE).is_none() && needs_software_rendering(id, &machine) {
        process.env(SOFTWARE, "1");
    }
    // GTK 3 todavía lee la segunda. Una heredada sería de otro programa.
    for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
        match &how.token {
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

/// Verdadero si hay un systemd de usuario. Cada programa va entonces en su propio grupo, y el
/// sistema puede medirlo o cortarlo sin tocar a los demás.
fn has_systemd() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR")
        .is_some_and(|folder| Path::new(&folder).join("systemd/private").exists())
        && is_installed("systemd-run")
}

/// Nombre que piden las normas de systemd para escritorios, distinto en cada llamada.
fn scope_name(id: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    // systemd no acepta nombres de más de 255 bytes, y cada uno puede ocupar cuatro.
    let id: String = id
        .bytes()
        .take(48)
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' => char::from(byte).to_string(),
            _ => format!("\\x{byte:02x}"),
        })
        .collect();
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("app-wlwm-{id}-{}.{next}.scope", std::process::id())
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
    fn scopes_have_valid_and_different_names() {
        let name = scope_name("org.x-y é");
        assert!(name.starts_with(r"app-wlwm-org.x\x2dy\x20\xc3\xa9-"), "{name}");
        assert!(name.ends_with(".scope"));
        assert_ne!(name, scope_name("org.x-y é"));
        assert!(scope_name(&"-".repeat(500)).len() < 255);
    }

    #[test]
    fn craft_apps_draw_with_the_cpu_only_in_virtualbox() {
        for id in ["ai.storyteller.artcraft-launcher", "wlwm-craft-photocraft"] {
            assert!(needs_software_rendering(id, "VirtualBox\n"), "{id}");
            assert!(!needs_software_rendering(id, "VMware Virtual Platform\n"), "{id}");
            assert!(!needs_software_rendering(id, ""), "{id}");
        }
        assert!(!needs_software_rendering("firefox-esr", "VirtualBox\n"));
    }

    #[test]
    fn missing_programs_are_errors() {
        let error = open(&entry("Exec=/no/existe"), &[], &How::default()).unwrap_err();
        assert!(error.to_string().contains("/no/existe"), "{error}");
        assert!(is_installed("sh") && is_installed("/bin/sh"));
        assert!(!is_installed("no-existe-xyz") && !is_installed("/etc/passwd"));
    }
}
