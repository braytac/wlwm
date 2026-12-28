//! Entorno de la sesión.

use std::{
    env,
    ffi::OsString,
    fs::{self, DirBuilder, File},
    io,
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::Context;
use wlwm_xdg::launch::is_installed;

/// Nombre del escritorio para las normas de freedesktop.org.
pub const DESKTOP: &str = "wlwm";
/// Carpeta temporal propia, si el sistema no dio una.
const OWN_FOLDER: &str = "WLWM_RUNTIME_DIR";

/// Lo que también tienen que conocer los servicios de D-Bus y de systemd.
pub const EXPORTED: [&str; 8] = [
    "WAYLAND_DISPLAY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_ID",
    "XDG_RUNTIME_DIR",
    "DESKTOP_SESSION",
    "ELECTRON_OZONE_PLATFORM_HINT",
];

/// Verdadero si ya hay otro escritorio: la sesión va en una ventana y no toca la de afuera.
pub fn is_nested() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"].into_iter().any(is_set)
}

fn is_set(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Vuelve a ejecutar este programa con el entorno armado.
pub fn restart(config: Option<&Path>) -> anyhow::Error {
    match command(config) {
        Ok(mut command) => {
            let error = command.exec();
            clean();
            anyhow::Error::new(error).context("no se pudo iniciar la sesión")
        }
        Err(error) => error,
    }
}

fn command(config: Option<&Path>) -> anyhow::Result<Command> {
    let own = env::current_exe().context("no se encontró wlwm-session")?;
    let mut variables = vec![
        ("XDG_CURRENT_DESKTOP", OsString::from(DESKTOP)),
        ("XDG_SESSION_DESKTOP", DESKTOP.into()),
        ("DESKTOP_SESSION", DESKTOP.into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
    ];
    if !is_set("ELECTRON_OZONE_PLATFORM_HINT") {
        // Sin esto, las versiones viejas de Electron buscan X11, que acá no hay.
        variables.push(("ELECTRON_OZONE_PLATFORM_HINT", "auto".into()));
    }
    let mut has_bus = is_set("DBUS_SESSION_BUS_ADDRESS");
    if is_set("XDG_RUNTIME_DIR") {
        let folder = env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
        has_bus |= Path::new(&folder).join("bus").exists();
    } else {
        // Con seatd y sin logind, nadie la crea.
        let folder = runtime_folder().context("no se pudo crear XDG_RUNTIME_DIR")?;
        variables.push(("XDG_RUNTIME_DIR", folder.clone().into()));
        variables.push((OWN_FOLDER, folder.into()));
    }
    // Anidada usa un bus aparte: los servicios del otro escritorio no la conocen.
    let own_bus = (!has_bus || is_nested()) && is_installed("dbus-run-session");
    let mut command = if own_bus {
        let mut command = Command::new("dbus-run-session");
        command.arg("--").arg(own);
        command
    } else {
        Command::new(own)
    };
    command.arg(crate::READY).envs(variables);
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    // Lo que systemd ya guarda en su registro no hace falta en un archivo.
    if !is_nested() && !is_set("JOURNAL_STREAM") {
        match log_file() {
            Ok(file) => drop(command.stdout(file.try_clone()?).stderr(file)),
            Err(error) => eprintln!("wlwm-session: los mensajes no se van a guardar: {error}"),
        }
    }
    Ok(command)
}

fn runtime_folder() -> io::Result<PathBuf> {
    // El nombre no importa: si ya existe es de otro, y no se usa.
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for attempt in 0..100 {
        let folder = env::temp_dir().join(format!("wlwm-{}-{attempt}", std::process::id()));
        match DirBuilder::new().mode(0o700).create(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// El de la sesión anterior queda como `session.old.log`.
fn log_file() -> io::Result<File> {
    let state = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(".local/state")))
        .ok_or(io::ErrorKind::NotFound)?;
    let folder = state.join("wlwm");
    fs::create_dir_all(&folder)?;
    let path = folder.join("session.log");
    // Falla la primera vez, cuando no hay anterior.
    let _ = fs::rename(&path, folder.join("session.old.log"));
    File::create(path)
}

/// Borra la carpeta temporal, si es propia.
pub fn clean() {
    if let Some(folder) = env::var_os(OWN_FOLDER)
        && let Err(error) = fs::remove_dir_all(&folder)
    {
        tracing::warn!(%error, "no se pudo borrar la carpeta temporal");
    }
}
