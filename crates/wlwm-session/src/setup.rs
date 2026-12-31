//! Entorno de la sesión.

use std::{
    env,
    ffi::OsString,
    fs::{self, DirBuilder, File},
    io::{self, BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::Context;
use wlwm_config::Render;

/// Nombre del escritorio para las normas de freedesktop.org.
pub const DESKTOP: &str = "wlwm";
/// Carpeta temporal propia, si el sistema no dio una.
const OWN_FOLDER: &str = "WLWM_RUNTIME_DIR";
/// Número de proceso del bus de D-Bus propio, si no había uno.
const OWN_BUS: &str = "WLWM_DBUS_PID";

/// Lo que también tienen que conocer los servicios de D-Bus y de systemd.
pub const EXPORTED: [&str; 10] = [
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_ID",
    "XDG_RUNTIME_DIR",
    "DESKTOP_SESSION",
    "ELECTRON_OZONE_PLATFORM_HINT",
    "QT_QPA_PLATFORMTHEME",
];

/// Verdadero si ya hay otro escritorio: la sesión va en una ventana y no toca la de afuera.
pub fn is_nested() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"].into_iter().any(is_set)
}

fn is_set(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Vuelve a ejecutar este programa con el entorno armado.
pub fn restart(config: Option<&Path>, render: Option<Render>) -> anyhow::Error {
    match command(config, render) {
        Ok(mut command) => {
            let error = command.exec();
            clean();
            anyhow::Error::new(error).context("no se pudo iniciar la sesión")
        }
        Err(error) => error,
    }
}

fn command(config: Option<&Path>, render: Option<Render>) -> anyhow::Result<Command> {
    let own = env::current_exe().context("no se encontró wlwm-session")?;
    let mut variables = vec![
        ("XDG_CURRENT_DESKTOP", OsString::from(DESKTOP)),
        ("XDG_SESSION_DESKTOP", DESKTOP.into()),
        ("DESKTOP_SESSION", DESKTOP.into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
    ];
    if !is_set("ELECTRON_OZONE_PLATFORM_HINT") {
        // Sin esto, las versiones viejas de Electron van por X11 aunque puedan ir por Wayland.
        variables.push(("ELECTRON_OZONE_PLATFORM_HINT", "auto".into()));
    }
    if !is_set("QT_QPA_PLATFORMTHEME") {
        // Así Qt toma de GTK el tema de íconos, los colores y la letra, y cambian con la apariencia.
        variables.push(("QT_QPA_PLATFORMTHEME", "gtk3".into()));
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
    if !has_bus || is_nested() {
        match own_bus() {
            Ok((address, pid)) => {
                variables.push(("DBUS_SESSION_BUS_ADDRESS", address.into()));
                variables.push((OWN_BUS, pid.to_string().into()));
            }
            Err(error) => eprintln!("wlwm-session: no se pudo abrir un bus de D-Bus: {error}"),
        }
    }
    let mut command = Command::new(own);
    command.arg(crate::READY).envs(variables);
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    if let Some(render) = render {
        command.args(["--render", render.name()]);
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

/// Abre un bus y devuelve su dirección. Sigue siendo hijo de este proceso después de reemplazarlo:
/// así lo que abre el bus también termina con la sesión.
fn own_bus() -> io::Result<(String, u32)> {
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--nopidfile", "--print-address"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut address = String::new();
    if let Some(output) = bus.stdout.take() {
        BufReader::new(output).read_line(&mut address)?;
    }
    if address.trim().is_empty() {
        return Err(io::Error::other(format!(
            "dbus-daemon terminó con {}",
            bus.wait()?
        )));
    }
    Ok((address.trim().to_owned(), bus.id()))
}

/// El proceso del bus propio, si hubo que abrir uno.
pub fn bus_process() -> Option<i32> {
    env::var(OWN_BUS).ok()?.parse().ok()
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
