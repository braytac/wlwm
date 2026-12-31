//! Primer inicio: avisa lo que falta instalar y descarga la apariencia, primero la de Windows 10.
//!
//! Lo hecho se anota en la sección `[setup]` de la configuración. Con su marca en 1 no se vuelve a
//! mirar si los archivos están; con 0 se descarga de nuevo, pise lo que pise.

use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use tracing::{info, warn};
use wlwm_config::{Config, Setup};
use wlwm_ui::{Label, Node};
use wlwm_xdg::dirs::Dirs;

use crate::{
    images::Symbol,
    run::{button, window},
    view::{Ctx, Msg, text},
};

/// Esperas antes de volver a probar: al iniciar la sesión puede no haber red todavía.
const RETRIES: [Duration; 4] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
];
const WIDTH: i32 = 440;
const LINE: i32 = 18;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Programas y temas que hay que instalar.
    Missing(Vec<String>),
    /// Empieza la descarga de Windows 10.
    Downloading,
    /// Hay algo nuevo del aspecto de Windows 10. Lo demás llega sin avisar.
    Changed,
    /// Windows 10 quedó completo.
    Ready,
    /// Se terminaron los intentos.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    Icons(&'static str),
    Theme,
    Wallpaper(&'static str),
    /// ArtCraft Launcher.
    Launcher,
}

struct Step {
    what: What,
    flag: fn(&mut Setup) -> &mut u8,
}

/// El aspecto por defecto, que va primero.
const FIRST: [Step; 3] = [
    Step {
        what: What::Icons("Windows-10-Icons"),
        flag: |s| &mut s.icons_w10_downloaded,
    },
    Step {
        what: What::Theme,
        flag: |s| &mut s.theme_w10_downloaded,
    },
    Step {
        what: What::Wallpaper("wallpaper_w10"),
        flag: |s| &mut s.wallpaper_w10_downloaded,
    },
];

/// Los demás, cuando el primero está completo.
const REST: [Step; 7] = [
    Step {
        what: What::Wallpaper("wallpaper_xp"),
        flag: |s| &mut s.wallpaper_xp_downloaded,
    },
    Step {
        what: What::Wallpaper("wallpaper_w7"),
        flag: |s| &mut s.wallpaper_w7_downloaded,
    },
    Step {
        what: What::Wallpaper("wallpaper_w11"),
        flag: |s| &mut s.wallpaper_w11_downloaded,
    },
    Step {
        what: What::Icons("Windows-XP"),
        flag: |s| &mut s.icons_xp_downloaded,
    },
    Step {
        what: What::Icons("Windows-7"),
        flag: |s| &mut s.icons_w7_downloaded,
    },
    Step {
        what: What::Icons("Win11"),
        flag: |s| &mut s.icons_w11_downloaded,
    },
    // Después de los íconos.
    Step {
        what: What::Launcher,
        flag: |s| &mut s.launcher_downloaded,
    },
];

/// Hace en un hilo aparte lo que la configuración de `path` marca como pendiente.
pub fn start(dirs: Dirs, path: PathBuf, log: PathBuf, send: impl Fn(Event) + Send + 'static) {
    thread::spawn(move || {
        let run = |what| download(what, &path, &log);
        let missing = || missing(&dirs, std::env::var_os("PATH").as_deref());
        attend(&path, &missing, &run, &send, &RETRIES);
    });
}

fn attend(
    path: &Path,
    missing: &dyn Fn() -> Vec<String>,
    run: &dyn Fn(What) -> Result<(), String>,
    send: &dyn Fn(Event),
    retries: &[Duration],
) {
    // Con un error en el archivo no se sabe qué falta, ni se podría anotar.
    let Some(mut setup) = read(path) else { return };
    if setup.dependencies_installed != 1 {
        let names = missing();
        if names.is_empty() {
            mark(path, |setup| setup.dependencies_installed = 1);
        } else {
            send(Event::Missing(names));
        }
    }
    let first_pending = FIRST.iter().any(|step| *(step.flag)(&mut setup) != 1);
    if first_pending {
        send(Event::Downloading);
    }
    for (first, steps) in [(true, &FIRST[..]), (false, &REST[..])] {
        let mut waits = retries.iter();
        loop {
            let Some(mut setup) = read(path) else { return };
            let mut failed = false;
            for step in steps {
                if *(step.flag)(&mut setup) == 1 {
                    continue;
                }
                match run(step.what) {
                    Ok(()) => {
                        info!(what = ?step.what, "descargado");
                        mark(path, |setup| *(step.flag)(setup) = 1);
                        // Lo de los otros aspectos no se está viendo: si es el elegido, lo notan
                        // los que miran las carpetas y la configuración.
                        if first {
                            send(Event::Changed);
                        }
                    }
                    Err(error) => {
                        warn!(what = ?step.what, error, "no se pudo descargar");
                        failed = true;
                    }
                }
            }
            if !failed {
                break;
            }
            let Some(wait) = waits.next() else {
                if first {
                    send(Event::Failed);
                }
                return;
            };
            thread::sleep(*wait);
        }
        if first && first_pending {
            send(Event::Ready);
        }
    }
}

fn read(path: &Path) -> Option<Setup> {
    Config::load(path)
        .inspect_err(|error| warn!(%error, "no se puede leer la configuración"))
        .ok()
        .map(|config| config.setup)
}

fn mark(path: &Path, change: impl FnOnce(&mut Setup)) {
    let result = Config::load(path).and_then(|old| {
        let mut new = old.clone();
        change(&mut new.setup);
        wlwm_config::save(path, &old, &new)
    });
    if let Err(error) = result {
        warn!(%error, "no se pudo anotar en la configuración");
    }
}

fn download(what: What, config: &Path, log: &Path) -> Result<(), String> {
    let (program, mut command) = match what {
        What::Icons(theme) => {
            let mut command = Command::new("wlwm-themes");
            command.args(["--force", "--icons", theme]);
            ("wlwm-themes", command)
        }
        What::Launcher => {
            let mut command = Command::new("wlwm-themes");
            command.arg("--launcher");
            ("wlwm-themes", command)
        }
        What::Theme => {
            let mut command = Command::new("wlwm-themes");
            command.args(["--force", "--gtk", "Windows-10"]);
            ("wlwm-themes", command)
        }
        What::Wallpaper(key) => {
            let mut command = Command::new("wlwm-desktop");
            command.arg("--config").arg(config).args(["--download", key]);
            ("wlwm-desktop", command)
        }
    };
    let status = log
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| OpenOptions::new().create(true).append(true).open(log))
        .and_then(|output| {
            command
                .stdin(Stdio::null())
                .stdout(output.try_clone()?)
                .stderr(output)
                .status()
        })
        .map_err(|error| format!("{program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program}: {status}; ver {}", log.display()))
    }
}

/// Escribe lo que falta instalar.
pub fn check(dirs: &Dirs) {
    for name in missing(dirs, std::env::var_os("PATH").as_deref()) {
        println!("{name}");
    }
}

/// Lo que wlwm necesita y no está. Los nombres son los de los paquetes más comunes.
fn missing(dirs: &Dirs, path: Option<&OsStr>) -> Vec<String> {
    let program = |name: &str| {
        path.is_some_and(|path| std::env::split_paths(path).any(|folder| folder.join(name).is_file()))
    };
    let data = |file: &str| dirs.data.iter().any(|folder| folder.join(file).exists());
    let mut names: Vec<&str> = Vec::new();
    for name in ["git", "curl", "unzip"] {
        if !program(name) {
            names.push(name);
        }
    }
    if !program("gsettings") {
        names.push("glib2 (gsettings)");
    }
    if !data("glib-2.0/schemas/org.gnome.desktop.interface.gschema.xml") {
        names.push("gsettings-desktop-schemas");
    }
    if !data("icons/Adwaita/index.theme") {
        names.push("adwaita-icon-theme");
    }
    if !data("icons/AdwaitaLegacy") && !data("icons/gnome") {
        names.push("adwaita-icon-theme-legacy");
    }
    // `wlwm-dark`, que viene con wlwm, alcanza donde no existe ese paquete, como en Fedora.
    if !data("themes/Adwaita-dark") && !data("themes/wlwm-dark") {
        names.push("gnome-themes-extra");
    }
    // Sin `fc-list` no se puede saber.
    if program("fc-list") {
        let found = Command::new("fc-list").args([":family=Inter", "family"]).output();
        if found.is_ok_and(|output| output.status.success() && output.stdout.is_empty()) {
            names.push("inter-font (fonts-inter)");
        }
    }
    names.into_iter().map(str::to_owned).collect()
}

pub fn size(names: &[String]) -> (i32, i32) {
    (WIDTH, 128 + LINE * names.len() as i32)
}

/// El cuadro con lo que falta instalar.
pub fn view(names: &[String], ctx: &mut Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let texts = &ctx.texts.setup;
    let size = size(names);
    let (width, height) = (size.0 as f32, size.1 as f32);
    let label = |content: &str| Label::new(content, colors.panel_text);
    let icon = ctx.symbol(Symbol::Warning, 32, colors.accent);
    let ok = button(ctx, &texts.ok, 80.0, colors.accent, Msg::CloseMissing);
    let mut children = vec![
        ((14.0, 44.0), icon),
        (
            (60.0, 40.0),
            text(label(&texts.missing_body).lines(2), width - 76.0, 34.0),
        ),
        ((width - 98.0, height - 38.0), ok),
    ];
    for (index, name) in names.iter().enumerate() {
        let y = 80.0 + LINE as f32 * index as f32;
        children.push(((60.0, y), text(label(name), width - 76.0, LINE as f32)));
    }
    window(ctx, &texts.missing, size, Msg::CloseMissing, children)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn run_once(path: &Path, fails: &[What], missing: &[&str]) -> (Vec<What>, Vec<Event>) {
        let (ran, events) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        attend(
            path,
            &|| missing.iter().map(|name| name.to_string()).collect(),
            &|what| {
                ran.borrow_mut().push(what);
                if fails.contains(&what) {
                    Err("sin red".into())
                } else {
                    Ok(())
                }
            },
            &|event| events.borrow_mut().push(event),
            &[Duration::ZERO],
        );
        (ran.into_inner(), events.into_inner())
    }

    #[test]
    fn windows_10_goes_first_and_what_is_done_is_not_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let (ran, events) = run_once(&path, &[], &[]);
        let all: Vec<What> = FIRST.iter().chain(&REST).map(|step| step.what).collect();
        assert_eq!(ran, all);
        assert_eq!(events.first(), Some(&Event::Downloading));
        // Los otros aspectos se descargan sin refrescar nada.
        assert_eq!(
            events.iter().filter(|event| **event == Event::Changed).count(),
            FIRST.len()
        );
        assert!(events.contains(&Event::Ready));
        let setup = read(&path).unwrap();
        assert_eq!((setup.dependencies_installed, setup.icons_w11_downloaded), (1, 1));
        // La segunda vez no hay nada que hacer.
        assert_eq!(run_once(&path, &[], &["git"]), (Vec::new(), Vec::new()));
    }

    #[test]
    fn the_rest_waits_for_windows_10() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let (ran, events) = run_once(&path, &[What::Theme], &["git"]);
        // Se reintenta solo lo que falló.
        let first: Vec<What> = FIRST.iter().map(|step| step.what).collect();
        assert_eq!(ran, [first, vec![What::Theme]].concat());
        assert_eq!(events.first(), Some(&Event::Missing(vec!["git".into()])));
        assert_eq!(events.last(), Some(&Event::Failed));
        let setup = read(&path).unwrap();
        assert_eq!((setup.dependencies_installed, setup.theme_w10_downloaded), (0, 0));
        assert_eq!(
            (setup.icons_w10_downloaded, setup.wallpaper_w10_downloaded),
            (1, 1)
        );
    }

    #[test]
    fn an_empty_system_misses_everything() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs {
            home: dir.path().to_owned(),
            config: dir.path().join("config"),
            data: vec![dir.path().join("data")],
            config_system: Vec::new(),
        };
        let names = missing(&dirs, None);
        assert!(names.contains(&"git".to_owned()) && names.contains(&"gnome-themes-extra".to_owned()));
    }
}
