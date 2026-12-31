//! Entorno de la sesión.

use std::{
    env,
    ffi::OsString,
    fs::{self, DirBuilder, File},
    io::{self, BufRead, BufReader},
    os::{
        linux::net::SocketAddrExt,
        unix::{
            fs::DirBuilderExt,
            net::{SocketAddr, UnixStream},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::Context;
use wlwm_config::Render;
use wlwm_xdg::dirs::Dirs;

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
    // Anidada: ajustes de GTK propios, para vestir a sus programas sin vestir a los de afuera.
    let mut profile = None;
    if is_nested() && !is_set("DCONF_PROFILE") && !is_set("GSETTINGS_BACKEND") {
        let system = fs::read_to_string("/etc/dconf/profile/user").unwrap_or_default();
        match own_settings(&Dirs::from_env().config, &system) {
            Ok(path) => {
                variables.push(("DCONF_PROFILE", path.clone().into()));
                variables.push((wlwm_ipc::OWN_SETTINGS, "1".into()));
                profile = Some(path);
            }
            Err(error) => eprintln!("wlwm-session: los programas GTK van a verse como afuera: {error}"),
        }
    }
    // Lo que haya puesto el escritorio de afuera no seguiría a los ajustes propios.
    if profile.is_some() || !is_set("QT_QPA_PLATFORMTHEME") {
        // Así Qt toma de GTK el tema de íconos, los colores y la letra, y cambian con la apariencia.
        variables.push(("QT_QPA_PLATFORMTHEME", "gtk3".into()));
    }
    let given = env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    let mut has_bus = bus_answers(&given);
    if is_set("XDG_RUNTIME_DIR") {
        let folder = env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
        has_bus |= given.is_empty() && Path::new(&folder).join("bus").exists();
    } else {
        // Con seatd y sin logind, nadie la crea.
        let folder = runtime_folder().context("no se pudo crear XDG_RUNTIME_DIR")?;
        variables.push(("XDG_RUNTIME_DIR", folder.clone().into()));
        variables.push((OWN_FOLDER, folder.into()));
    }
    // Anidada usa un bus aparte: los servicios del otro escritorio no la conocen.
    if !has_bus || is_nested() {
        match own_bus(profile.as_deref()) {
            Ok((address, pid)) => {
                variables.push(("DBUS_SESSION_BUS_ADDRESS", address.into()));
                variables.push((OWN_BUS, pid.to_string().into()));
            }
            Err(error) => eprintln!("wlwm-session: no se pudo abrir un bus de D-Bus: {error}"),
        }
    }
    let mut command = Command::new(own);
    command.arg(crate::READY).envs(variables);
    // Fijaría el tema de todos los programas, sin importar la apariencia.
    if profile.is_some() {
        command.env_remove("GTK_THEME");
    }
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

/// Falso si no hay dirección o si nadie atiende en ella: en Debian sin systemd, el arranque de sesión
/// de X11 deja la de un bus que se cierra enseguida porque no hay servidor X.
fn bus_answers(addresses: &str) -> bool {
    addresses
        .split(';')
        .filter(|address| !address.is_empty())
        .any(|address| {
            let Some(options) = address.strip_prefix("unix:") else {
                return true;
            };
            let place = options.split(',').find_map(|option| {
                let (kind, name) = option.split_once('=')?;
                match kind {
                    "path" => SocketAddr::from_pathname(name).ok(),
                    "abstract" => SocketAddr::from_abstract_name(name).ok(),
                    _ => None,
                }
            });
            // Lo que no se sabe leer (con `%`, por ejemplo) se da por bueno.
            match place {
                Some(place) if !options.contains('%') => UnixStream::connect_addr(&place).is_ok(),
                _ => true,
            }
        })
}

/// Abre un bus y devuelve su dirección. Sigue siendo hijo de este proceso después de reemplazarlo:
/// así lo que abre el bus también termina con la sesión.
fn own_bus(profile: Option<&Path>) -> io::Result<(String, u32)> {
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--nopidfile", "--print-address"])
        // Para lo que se abra por D-Bus, como el portal que informa el aspecto.
        .envs(profile.map(|path| ("DCONF_PROFILE", path)))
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

/// Copia la base de dconf del escritorio de afuera a una propia de la sesión anidada, y devuelve el
/// perfil que hace usar la copia. `system` es el perfil del sistema, del que quedan las demás bases.
fn own_settings(config: &Path, system: &str) -> io::Result<PathBuf> {
    let folder = config.join("dconf");
    fs::create_dir_all(&folder)?;
    // Sin guiones: el nombre va en una ruta de D-Bus, que no los admite.
    let copy = folder.join("wlwm_nested");
    // Por un archivo aparte: otra sesión anidada puede tener abierta la copia anterior.
    let partial = folder.join(format!(".wlwm_nested.{}", std::process::id()));
    match fs::copy(folder.join("user"), &partial) {
        Ok(_) => fs::rename(&partial, &copy)?,
        // Todavía no hay ajustes que copiar.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut profile = String::from("user-db:wlwm_nested\n");
    for line in system.lines().map(str::trim) {
        if line.starts_with("system-db:") || line.starts_with("file-db:") {
            profile.push_str(line);
            profile.push('\n');
        }
    }
    let path = folder.join("wlwm_nested.profile");
    fs::write(&path, profile)?;
    Ok(path)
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

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn nested_settings_are_a_copy() {
        let config = env::temp_dir().join(format!("wlwm-ajustes-{}", std::process::id()));
        let dconf = config.join("dconf");
        fs::create_dir_all(&dconf).unwrap();
        fs::write(dconf.join("user"), "de afuera").unwrap();
        let profile = own_settings(&config, "user-db:user\nsystem-db:local\n# nada\n").unwrap();
        assert_eq!(
            fs::read_to_string(profile).unwrap(),
            "user-db:wlwm_nested\nsystem-db:local\n"
        );
        assert_eq!(
            fs::read_to_string(dconf.join("wlwm_nested")).unwrap(),
            "de afuera"
        );
        assert_eq!(fs::read_to_string(dconf.join("user")).unwrap(), "de afuera");
        fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn a_dead_bus_does_not_count() {
        let path = env::temp_dir().join(format!("wlwm-bus-{}", std::process::id()));
        let address = format!("unix:path={},guid=0", path.display());
        assert!(!bus_answers(""));
        assert!(!bus_answers(&address));
        let listener = UnixListener::bind(&path).unwrap();
        assert!(bus_answers(&address));
        assert!(bus_answers(&format!("unix:abstract=wlwm-nadie;{address}")));
        // Cerrado, el archivo sigue estando pero no atiende nadie.
        drop(listener);
        assert!(!bus_answers(&address));
        fs::remove_file(&path).unwrap();
        assert!(bus_answers("tcp:host=localhost,port=1"));
    }
}
