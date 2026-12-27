use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use smithay::reexports::calloop::{EventLoop, channel};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;
use wlwm_compositor::{Wlwm, drm};
use wlwm_config::{ColorMode, Config, Watcher};
use wlwm_theme::{Mode, Skin};

const USAGE: &str = "\
Uso: wlwm [--config ARCHIVO] [--socket NOMBRE] [-- PROGRAMA [ARGUMENTOS...]]

Desde una terminal virtual, abre la sesión gráfica. Compilado con dev-winit y desde otro
escritorio, se abre dentro de una ventana.

  --config ARCHIVO  configuración; por defecto, ~/.config/wlwm/config.toml
  --socket NOMBRE   nombre del socket Wayland; por defecto, el primero libre
  -- PROGRAMA       programa que se abre dentro del compositor
  -h, --help        muestra esta ayuda";

#[derive(Debug, Default, PartialEq)]
struct Options {
    help: bool,
    config: Option<PathBuf>,
    socket: Option<String>,
    command: Vec<String>,
}

fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Options> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
            "--config" => match args.next() {
                Some(path) => options.config = Some(path.into()),
                None => bail!("falta el archivo después de --config"),
            },
            "--socket" => match args.next() {
                Some(name) => options.socket = Some(name),
                None => bail!("falta el nombre después de --socket"),
            },
            "--" => {
                options.command = args.collect();
                break;
            }
            other => bail!("opción desconocida: {other}\n\n{USAGE}"),
        }
    }
    Ok(options)
}

fn main() -> anyhow::Result<()> {
    let options = parse(std::env::args().skip(1))?;
    if options.help {
        println!("{USAGE}");
        return Ok(());
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,wlwm=info,wlwm_compositor=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    run(options)
}

fn run(options: Options) -> anyhow::Result<()> {
    let mut event_loop: EventLoop<Wlwm> =
        EventLoop::try_new().context("no se pudo crear el bucle de eventos")?;
    let path = options.config.or_else(wlwm_config::default_path);
    let config = load(path.as_deref());
    let skin = load_skin(&config);
    let mut state = Wlwm::new(&event_loop, config)?;
    if let Some(skin) = skin {
        state.set_skin(skin);
    }
    init_backend(&event_loop, &mut state)?;
    let _watcher = path.and_then(|path| watch(&event_loop, path));
    state.listen(options.socket.as_deref())?;
    state.spawn(&options.command);
    state.run(&mut event_loop)
}

/// Verdadero si otro escritorio lanzó este proceso.
fn inside_desktop() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

#[cfg(feature = "dev-winit")]
fn init_backend(event_loop: &EventLoop<'static, Wlwm>, state: &mut Wlwm) -> anyhow::Result<()> {
    if inside_desktop() {
        return wlwm_compositor::winit::init(event_loop, state);
    }
    drm::init(event_loop, state)
}

#[cfg(not(feature = "dev-winit"))]
fn init_backend(event_loop: &EventLoop<'static, Wlwm>, state: &mut Wlwm) -> anyhow::Result<()> {
    if inside_desktop() {
        bail!(
            "ya hay otro escritorio abierto: corré wlwm desde una terminal virtual, \
             o compilalo con --features dev-winit para abrirlo en una ventana"
        );
    }
    drm::init(event_loop, state)
}

/// Un archivo inválido no impide arrancar: se avisa y se usan los valores por defecto.
fn load(path: Option<&Path>) -> Config {
    let Some(path) = path else {
        return Config::default();
    };
    Config::load(path).unwrap_or_else(|error| {
        error!(%error, "configuración inválida; se usan los valores por defecto");
        Config::default()
    })
}

/// Skin elegida. Si no se puede usar, se avisa y sigue la que estaba: al arrancar, la incluida.
fn load_skin(config: &Config) -> Option<Skin> {
    let mode = match config.appearance.mode {
        ColorMode::Light => Mode::Light,
        ColorMode::Dark => Mode::Dark,
    };
    Skin::load(&config.appearance.skin, mode, &wlwm_theme::folders())
        .inspect_err(|error| error!(%error, "no se pudo usar la skin; sigue la anterior"))
        .ok()
}

/// Vuelve a leer la configuración cuando cambia. Si quedó inválida, sigue la anterior.
fn watch(event_loop: &EventLoop<'static, Wlwm>, path: PathBuf) -> Option<Watcher> {
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch(&path, move || {
        // Solo falla si el compositor ya está cerrando.
        let _ = sender.send(());
    });
    let watcher = watcher
        .inspect_err(|error| warn!(%error, "los cambios de configuración van a pedir un reinicio"))
        .ok()?;
    let source = event_loop
        .handle()
        .insert_source(receiver, move |event, _, state| {
            if let channel::Event::Msg(()) = event {
                match Config::load(&path) {
                    Ok(config) if config == *state.config() => {}
                    Ok(config) => {
                        info!("se aplicó la configuración nueva");
                        if config.appearance != state.config().appearance
                            && let Some(skin) = load_skin(&config)
                        {
                            state.set_skin(skin);
                        }
                        state.apply_config(config);
                    }
                    Err(error) => error!(%error, "configuración inválida; sigue la anterior"),
                }
            }
        });
    source
        .inspect_err(|error| warn!(%error, "no se pudo vigilar la configuración"))
        .ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(args: &[&str]) -> anyhow::Result<Options> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn options_and_command() {
        let options = parse_all(&["--socket", "wlwm-0", "--", "foot", "--help"]).unwrap();
        assert_eq!(options.socket.as_deref(), Some("wlwm-0"));
        assert_eq!(options.command, ["foot", "--help"]);
        assert!(!options.help);
    }

    #[test]
    fn bad_options_are_rejected() {
        assert!(parse_all(&["--socket"]).is_err());
        assert!(parse_all(&["--config"]).is_err());
        assert!(parse_all(&["foot"]).is_err());
    }
}
