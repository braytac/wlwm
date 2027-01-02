//! Panel de control, siempre con la apariencia de Windows XP.

mod app;
mod applets;
mod art;
mod catalog;
mod control;
mod data;
mod desktop;
mod dialogs;
mod frame;
mod i18n;
mod icons;
mod order;
mod packages;
mod panel;
#[cfg(test)]
mod pictures;
mod screens;
mod services;
mod shortcut;
#[cfg(test)]
mod stage;
mod toolkit;
mod unit_file;
mod unit_items;
mod units;
mod view;
mod worker;

use std::path::PathBuf;

use anyhow::bail;
use tracing_subscriber::EnvFilter;
use wlwm_xdg::locale::Locale;

use app::Start;

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

fn main() -> anyhow::Result<()> {
    let mut config = wlwm_config::default_path();
    let mut start = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                print!("{}", help());
                return Ok(());
            }
            Some("--config") => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => bail!("--config\n\n{}", help()),
            },
            Some("shortcut") if start.is_none() => match args.next() {
                Some(path) => start = Some(Start::Shortcut(PathBuf::from(path))),
                None => bail!("shortcut\n\n{}", help()),
            },
            Some(name) if start.is_none() && Start::named(name).is_some() => {
                start = Start::named(name);
            }
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm_control=info,wlwm_xdg=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    app::run(config, start)
}
