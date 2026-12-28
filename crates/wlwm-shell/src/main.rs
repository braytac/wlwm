//! Barra de tareas y menú inicio.

mod app;
mod bar;
mod bus;
mod catalog;
mod flyout;
mod gtk;
mod i18n;
mod images;
mod menu;
mod notices;
#[cfg(test)]
mod pictures;
mod preview;
mod recent;
mod run;
mod search;
mod setup;
mod start;
mod store;
mod system;
mod tasks;
#[cfg(test)]
mod testing;
mod toplevels;
mod tray;
mod view;
mod worker;

use std::path::PathBuf;

use anyhow::bail;
use tracing_subscriber::EnvFilter;
use wlwm_system::audio;
use wlwm_ui::field;
use wlwm_xdg::locale::Locale;

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

fn main() -> anyhow::Result<()> {
    let mut config = wlwm_config::default_path();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                print!("{}", help());
                return Ok(());
            }
            // Lo que falta instalar, una línea por cada cosa. Lo usa la prueba de los paquetes.
            Some("--check") => {
                setup::check(&wlwm_xdg::dirs::Dirs::from_env());
                return Ok(());
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => bail!("--config\n\n{}", help()),
            },
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm_shell=info,wlwm_xdg=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    app::run(config)
}
