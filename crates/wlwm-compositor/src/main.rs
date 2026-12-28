use std::{
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use smithay::reexports::calloop::{EventLoop, channel};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;
use wlwm_compositor::{Wlwm, drm};
use wlwm_config::{Config, Render, Watcher};
use wlwm_theme::{Look, Skin};
use wlwm_xdg::locale::Locale;

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

#[derive(Debug, Default, PartialEq)]
struct Options {
    help: bool,
    config: Option<PathBuf>,
    socket: Option<String>,
    print_socket: bool,
    render: Option<Render>,
    command: Vec<String>,
}

fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Options> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
            "--config" => match args.next() {
                Some(path) => options.config = Some(path.into()),
                None => bail!("{arg}\n\n{}", help()),
            },
            "--socket" => match args.next() {
                Some(name) => options.socket = Some(name),
                None => bail!("{arg}\n\n{}", help()),
            },
            "--render" => match args.next().and_then(|name| name.parse().ok()) {
                Some(render) => options.render = Some(render),
                None => bail!("{arg}\n\n{}", help()),
            },
            "--print-socket" => options.print_socket = true,
            "--" => {
                options.command = args.collect();
                break;
            }
            other => bail!("{other}\n\n{}", help()),
        }
    }
    Ok(options)
}

fn main() -> anyhow::Result<()> {
    let options = parse(std::env::args().skip(1))?;
    if options.help {
        print!("{}", help());
        return Ok(());
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm=info,wlwm_compositor=info"));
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
    let render = options.render.unwrap_or(config.render);
    let mut state = Wlwm::new(&event_loop, config)?;
    if let Some(skin) = skin {
        state.set_skin(skin);
    }
    // SAFETY: todavía no se abrió ningún otro hilo.
    unsafe { state.choose_render(render) };
    init_backend(&event_loop, &mut state)?;
    let _watcher = path.and_then(|path| watch(&event_loop, path));
    let socket = state.listen(options.socket.as_deref())?;
    state.start_xwayland();
    if options.print_socket {
        // El socket y, si hay Xwayland, lo que va en DISPLAY.
        let mut line = socket.to_string_lossy().into_owned();
        if let Some(display) = state.x11_display() {
            line = format!("{line}\t{display}");
        }
        writeln!(std::io::stdout(), "{line}").context("no se pudo contar el nombre del socket")?;
    }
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
    let look = Look::from(&config.appearance);
    Skin::load(&config.appearance.skin, look, &wlwm_theme::folders())
        .inspect_err(|error| error!(%error, "no se pudo usar la skin; sigue la anterior"))
        .ok()
}

/// Vuelve a leer la configuración cuando cambia. Si quedó inválida, sigue la anterior.
fn watch(event_loop: &EventLoop<'static, Wlwm>, path: PathBuf) -> Option<Watcher> {
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch(&path, &wlwm_theme::folders(), move || {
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
                    Ok(config) => {
                        // Pudo cambiar el archivo de la skin y no este.
                        if let Some(skin) = load_skin(&config) {
                            state.set_skin(skin);
                        }
                        if config != *state.config() {
                            info!("se aplicó la configuración nueva");
                            if config.render != state.config().render {
                                info!("el modo de dibujo cambia al volver a iniciar sesión");
                            }
                            state.apply_config(config);
                        }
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
        let options = parse_all(&["--socket", "wlwm-0", "--render", "cpu", "--", "foot", "--help"]).unwrap();
        assert_eq!(options.socket.as_deref(), Some("wlwm-0"));
        assert_eq!(options.render, Some(Render::Cpu));
        assert_eq!(options.command, ["foot", "--help"]);
        assert!(!options.help);
    }

    #[test]
    fn bad_options_are_rejected() {
        assert!(parse_all(&["--socket"]).is_err());
        assert!(parse_all(&["--config"]).is_err());
        assert!(parse_all(&["--render"]).is_err());
        assert!(parse_all(&["--render", "placa"]).is_err());
        assert!(parse_all(&["foot"]).is_err());
    }
}
