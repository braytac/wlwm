//! Pantalla de bloqueo: tapa la sesión hasta que se escribe la contraseña.
//!
//! Si este programa se cae, el compositor deja la pantalla bloqueada y lo vuelve a abrir.

mod app;
mod i18n;
mod images;
mod pam;
mod secret;
mod view;

use std::path::PathBuf;

use anyhow::bail;
use tracing::warn;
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
    let mut config = wlwm_config::default_path();
    let mut saver = false;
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
            Some("--saver") => saver = true,
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm_lock=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    if !pam::hide_memory() {
        warn!("un volcado de memoria podría incluir la contraseña");
    }
    let result = app::run(config, saver);
    if result.is_err() {
        // La barra avisa que la pantalla quedó sin bloquear.
        let _ = wlwm_ipc::Client::connect()
            .and_then(|mut client| client.send(&wlwm_ipc::Request::NotOpened("wlwm-lock".into())));
    }
    result
}
