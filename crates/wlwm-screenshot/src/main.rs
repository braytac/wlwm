//! Capturas de pantalla: todo, una zona, o elegir qué monitor compartir.

mod app;
mod i18n;
mod shot;
mod view;

use std::{
    fs::File,
    io::{Write, stdout},
    path::PathBuf,
};

use anyhow::{Context, bail};
use tracing::warn;
use tracing_subscriber::EnvFilter;
use wlwm_xdg::{dirs::Dirs, locale::Locale};

use app::{App, Pick};

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

/// Falso si otra captura está a medio elegir: esta saldría con sus controles encima.
fn is_alone() -> Option<File> {
    let path = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("wlwm-screenshot.lock");
    let file = File::create(path).ok()?;
    file.try_lock().ok().map(|()| file)
}

fn main() -> anyhow::Result<()> {
    let mut config = wlwm_config::default_path();
    let mut pick = None;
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
            Some("--region") => pick = Some(Pick::Region),
            Some("--choose-monitor") => pick = Some(Pick::Monitor),
            _ => bail!("{}\n\n{}", arg.to_string_lossy(), help()),
        }
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,usvg=error,wlwm_screenshot=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let Some(turn) = is_alone() else {
        bail!("ya hay otra captura en curso");
    };

    let (mut app, mut queue) = App::connect(config)?;
    if pick == Some(Pick::Monitor) {
        // El portal entiende que no se eligió nada si no se escribe ningún nombre.
        if let Some(name) = app.choose_monitor(&mut queue)? {
            writeln!(stdout(), "{name}")?;
        }
        return Ok(());
    }
    app.capture(&mut queue)?;
    let area = match pick {
        Some(_) => app.choose_area(&mut queue)?,
        None => Some(app.everything()),
    };
    let Some(picture) = area.and_then(|area| app.picture(area)) else {
        return Ok(());
    };
    drop(turn);
    let data = picture.png().context("no se pudo armar la imagen")?;
    drop(picture);

    let texts = app.texts();
    let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H%M%S");
    let pictures = Dirs::from_env()
        .user("PICTURES", "Pictures")
        .context("no hay una carpeta de imágenes")?;
    let path = shot::save(
        &pictures.join(&texts.folder),
        &format!("{} {now}", texts.file),
        &data,
    )
    .context("no se pudo guardar la captura")?;
    // Que no se pueda escribir la ruta no arruina la captura.
    let _ = writeln!(stdout(), "{}", path.display());
    let told =
        wlwm_ipc::Client::connect().and_then(|mut client| client.send(&wlwm_ipc::Request::Captured(path)));
    if let Err(error) = told {
        warn!(%error, "la barra no se va a enterar de la captura");
    }
    app.offer(&mut queue, data)
}
