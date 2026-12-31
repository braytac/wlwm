//! Mantiene asociados los AppImage de Craft mientras dura la sesión.

use std::{mem::MaybeUninit, path::Path, thread::sleep, time::Duration};

use rustix::{
    fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags},
    io::Errno,
};
use tracing::warn;
use wlwm_xdg::{appimage, dirs::Dirs, locale::Locale};

/// Lo que se espera a que terminen de copiar antes de mirar.
const SETTLE: Duration = Duration::from_secs(2);

/// No vuelve. Va en su propio hilo.
pub fn watch() {
    follow(&Dirs::from_env(), &Locale::from_env());
}

fn follow(dirs: &Dirs, locale: &Locale) {
    let folder = appimage::folder(dirs);
    loop {
        // Primero se mira y después se asocia, para no perder lo que llegue en el medio.
        let watched = folder.is_dir();
        let events = match watch_on(if watched { &folder } else { &dirs.home }) {
            Ok(events) => events,
            Err(error) => {
                warn!(%error, "no se van a ver los AppImage nuevos");
                appimage::associate(dirs, locale);
                return;
            }
        };
        appimage::associate(dirs, locale);
        if let Err(error) = wait(&events, (!watched).then_some(&folder)) {
            warn!(%error, "no se van a ver los AppImage nuevos");
            return;
        }
        sleep(SETTLE);
    }
}

fn watch_on(folder: &Path) -> Result<rustix::fd::OwnedFd, Errno> {
    let events = inotify::init(CreateFlags::CLOEXEC)?;
    let changes = WatchFlags::CREATE
        | WatchFlags::MOVED_TO
        | WatchFlags::MOVED_FROM
        | WatchFlags::DELETE
        | WatchFlags::DELETE_SELF
        | WatchFlags::CLOSE_WRITE
        | WatchFlags::ATTRIB;
    inotify::add_watch(&events, folder, changes)?;
    Ok(events)
}

/// Espera un cambio. Con `missing`, solo sirve que aparezca esa carpeta.
fn wait(events: &rustix::fd::OwnedFd, missing: Option<&std::path::PathBuf>) -> Result<(), Errno> {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(events, &mut buffer);
    loop {
        let event = match reader.next() {
            Ok(event) => event,
            Err(Errno::INTR) => continue,
            Err(error) => return Err(error),
        };
        let name = event.file_name().map(|name| name.to_bytes());
        let wanted =
            missing.is_none_or(|folder| folder.file_name().map(|name| name.as_encoded_bytes()) == name);
        if wanted || event.events().contains(ReadFlags::QUEUE_OVERFLOW) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, thread, time::Instant};

    use super::*;

    #[test]
    fn sees_an_appimage_that_arrives_later() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().to_path_buf();
        let dirs = Dirs::from(|name| match name {
            "HOME" => Some(home.clone().into_os_string()),
            "XDG_DATA_DIRS" => Some(home.join("system").into_os_string()),
            _ => None,
        });
        let link = dirs.data[0].join("wlwm/craft/photocraft");
        let folder = appimage::folder(&dirs);
        thread::spawn(move || follow(&dirs, &Locale::new("es")));
        thread::sleep(Duration::from_millis(200));
        // Ni la carpeta existía. Como el lanzador: se arma aparte y se mueve adentro.
        fs::create_dir(&folder).unwrap();
        let partial = home.join("parte");
        let script = "#!/bin/sh\nmkdir -p \"squashfs-root/${2%/*}\"\nprintf '[Desktop Entry]\\nType=Application\\n\
                      Name=P\\nExec=p\\nMimeType=image/x-psd;\\n' >\"squashfs-root/${2%/*}/p.${2##*.}\"\n";
        fs::write(&partial, script).unwrap();
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&partial, folder.join("photocraft-1.0.AppImage")).unwrap();
        let start = Instant::now();
        while fs::symlink_metadata(&link).is_err() {
            assert!(start.elapsed() < Duration::from_secs(20), "no se asoció");
            thread::sleep(Duration::from_millis(50));
        }
    }
}
