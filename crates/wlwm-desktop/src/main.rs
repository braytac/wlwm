//! Fondo de pantalla e íconos del escritorio.

mod app;
mod download;
mod files;
mod folder;
mod grid;
mod i18n;
mod icons;
mod menu;
mod places;
mod rename;
mod worker;

use std::path::PathBuf;

use anyhow::bail;
use tracing_subscriber::EnvFilter;
use wlwm_xdg::locale::Locale;

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

fn main() -> anyhow::Result<()> {
    wlwm_ui::memory::return_images();
    let mut config = wlwm_config::default_path();
    let mut wanted = None;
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
            // Lo usa la barra en el primer inicio: descarga ese fondo, pise lo que pise, y sale.
            Some("--download") => match args.next().and_then(|key| key.into_string().ok()) {
                Some(key) => wanted = Some(key),
                None => bail!("--download\n\n{}", help()),
            },
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm_desktop=info,wlwm_xdg=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    if let Some(key) = wanted {
        let failed = |error| tracing::warn!(%error, "se ignora wallpapers.toml");
        // Sin dirección no hay nada que descargar.
        return match wlwm_theme::Wallpaper::find(&key, config.as_deref(), failed) {
            Some(wallpaper) => download::replace(&wallpaper).map_err(anyhow::Error::msg),
            None => Ok(()),
        };
    }
    app::run(config)
}
