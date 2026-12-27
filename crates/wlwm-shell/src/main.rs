//! Barra de tareas y menú inicio.

mod app;
mod bar;
mod catalog;
mod field;
mod i18n;
mod images;
mod matching;
mod menu;
mod power;
mod preview;
mod run;
mod search;
mod start;
mod store;
mod tasks;
#[cfg(test)]
mod testing;
mod toplevels;
mod view;
mod worker;

use std::path::PathBuf;

use anyhow::bail;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "\
Uso: wlwm-shell [--config ARCHIVO]

Muestra la barra de tareas y el menú inicio.

  --config ARCHIVO  configuración; por defecto, ~/.config/wlwm/config.toml
  -h, --help        muestra esta ayuda";

fn main() -> anyhow::Result<()> {
    let mut config = wlwm_config::default_path();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => bail!("falta el archivo después de --config"),
            },
            _ => bail!("opción desconocida: {}\n\n{USAGE}", arg.to_string_lossy()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,wlwm_shell=info,wlwm_xdg=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    app::run(config)
}
