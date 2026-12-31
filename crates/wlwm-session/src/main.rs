//! Abre una sesión de wlwm, la vigila y la cierra ordenadamente.
//!
//! Primero arma el entorno y se vuelve a ejecutar con él: así llega completo a todo lo que abre,
//! también al bus de D-Bus si hay que crear uno.

mod agent;
mod bus;
mod craft;
mod processes;
mod setup;
mod supervisor;

use std::{path::PathBuf, process::ExitCode};

use anyhow::bail;
use tracing_subscriber::EnvFilter;
use wlwm_xdg::locale::Locale;

/// Argumento interno: el entorno ya está armado.
const READY: &str = "--ready";

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

fn main() -> anyhow::Result<ExitCode> {
    let mut config = None;
    let mut render = None;
    let mut ready = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                print!("{}", help());
                return Ok(ExitCode::SUCCESS);
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => bail!("--config\n\n{}", help()),
            },
            Some("--render") => match args.next().and_then(|name| name.to_str()?.parse().ok()) {
                Some(mode) => render = Some(mode),
                None => bail!("--render\n\n{}", help()),
            },
            Some(READY) => ready = true,
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    if !ready {
        // Solo vuelve si falló.
        return Err(setup::restart(config.as_deref(), render));
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,wlwm_session=info,wlwm_xdg=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let ended_well = supervisor::run(config, render);
    setup::clean();
    Ok(if ended_well? {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
