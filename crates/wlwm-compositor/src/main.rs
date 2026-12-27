use anyhow::bail;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "\
Uso: wlwm [--socket NOMBRE] [-- PROGRAMA [ARGUMENTOS...]]

Abre el compositor dentro de una ventana del escritorio actual.

  --socket NOMBRE   nombre del socket Wayland; por defecto, el primero libre
  -- PROGRAMA       programa que se abre dentro del compositor
  -h, --help        muestra esta ayuda";

#[derive(Debug, Default, PartialEq)]
struct Options {
    help: bool,
    socket: Option<String>,
    command: Vec<String>,
}

fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Options> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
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

#[cfg(feature = "dev-winit")]
fn run(options: Options) -> anyhow::Result<()> {
    use anyhow::Context;
    use smithay::reexports::calloop::EventLoop;
    use wlwm_compositor::{Wlwm, winit};

    let mut event_loop: EventLoop<Wlwm> =
        EventLoop::try_new().context("no se pudo crear el bucle de eventos")?;
    let mut state = winit::init(&event_loop)?;
    let socket = state.listen(options.socket.as_deref())?;
    spawn(&options.command, &socket);
    state.run(&mut event_loop)
}

#[cfg(not(feature = "dev-winit"))]
fn run(_options: Options) -> anyhow::Result<()> {
    bail!("esta compilación no incluye ningún backend; el de hardware real llega en la Fase 2")
}

/// Abre un programa dentro del compositor.
#[cfg(feature = "dev-winit")]
fn spawn(command: &[String], socket: &std::ffi::OsStr) {
    let Some((program, args)) = command.split_first() else {
        return;
    };
    let child = std::process::Command::new(program)
        .args(args)
        .env("WAYLAND_DISPLAY", socket)
        .env_remove("DISPLAY")
        .spawn();
    match child {
        // Se espera en un hilo aparte para no dejar un proceso zombi.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => tracing::error!(%error, program, "no se pudo abrir el programa"),
    }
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
        assert!(parse_all(&["foot"]).is_err());
    }
}
