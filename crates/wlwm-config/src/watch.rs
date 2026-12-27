//! Aviso de cambios en el archivo de configuración.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher as _};

/// Un editor guarda en varios pasos: se espera a que pase este tiempo sin cambios.
const QUIET: Duration = Duration::from_millis(100);

/// Deja de vigilar al soltarse.
pub struct Watcher {
    _watcher: RecommendedWatcher,
}

/// Llama a `changed` desde otro hilo cuando `path` puede haber cambiado.
///
/// Vigila la carpeta y no el archivo, porque muchos editores lo reemplazan por uno nuevo. Si es
/// un enlace, también la carpeta del archivo real. Crea la carpeta si no existe.
///
/// También avisa si cambia algo en `skins`, con sus subcarpetas. La primera es la del usuario y se
/// crea si falta; las demás, si no están, no se vigilan.
pub fn watch(path: &Path, skins: &[PathBuf], changed: impl Fn() + Send + 'static) -> notify::Result<Watcher> {
    let real = fs::canonicalize(path).ok();
    let mut folders: Vec<_> = [Some(path), real.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(Path::parent)
        .collect();
    folders.dedup();
    for folder in &folders {
        fs::create_dir_all(folder)?;
    }
    if let Some(user) = skins.first() {
        fs::create_dir_all(user)?;
    }
    let single = folders
        .into_iter()
        .map(|folder| (folder, RecursiveMode::NonRecursive));
    let trees = skins.iter().filter(|folder| folder.is_dir());
    let trees = trees.map(|folder| (folder.as_path(), RecursiveMode::Recursive));
    start(single.chain(trees), QUIET, changed)
}

/// Llama a `changed` desde otro hilo cuando cambia algo de `folders`, sin sus subcarpetas, y
/// pasa `quiet` sin que cambie nada más.
pub fn watch_folders(
    folders: &[&Path],
    quiet: Duration,
    changed: impl Fn() + Send + 'static,
) -> notify::Result<Watcher> {
    let folders = folders
        .iter()
        .map(|folder| (*folder, RecursiveMode::NonRecursive));
    start(folders, quiet, changed)
}

fn start<'a>(
    folders: impl Iterator<Item = (&'a Path, RecursiveMode)>,
    quiet: Duration,
    changed: impl Fn() + Send + 'static,
) -> notify::Result<Watcher> {
    let (sender, receiver) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // Leer el archivo también genera eventos.
        if event.is_ok_and(|event| !event.kind.is_access()) {
            // Solo falla si el hilo terminó, y entonces ya no hay a quién avisar.
            let _ = sender.send(());
        }
    })?;

    for (folder, mode) in folders {
        watcher.watch(folder, mode)?;
    }

    thread::spawn(move || {
        while receiver.recv().is_ok() {
            loop {
                match receiver.recv_timeout(quiet) {
                    Ok(()) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            changed();
        }
    });
    Ok(Watcher { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(5);

    #[test]
    fn notices_new_replaced_and_linked_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wlwm/config.toml");
        let (sender, receiver) = mpsc::channel();
        let notify = move || sender.send(()).unwrap();
        let watcher = watch(&path, &[], notify.clone()).unwrap();
        fs::write(&path, "version = 1").unwrap();
        receiver.recv_timeout(LIMIT).unwrap();

        // Leerlo no cuenta como cambio.
        fs::read(&path).unwrap();
        assert!(receiver.recv_timeout(QUIET * 4).is_err());

        let new = path.with_extension("nuevo");
        fs::write(&new, "").unwrap();
        fs::rename(&new, &path).unwrap();
        receiver.recv_timeout(LIMIT).unwrap();
        drop(watcher);

        let real = dir.path().join("real.toml");
        fs::write(&real, "").unwrap();
        fs::remove_file(&path).unwrap();
        symlink(&real, &path).unwrap();
        let skins = [dir.path().join("skins"), dir.path().join("no está")];
        let _watcher = watch(&path, &skins, notify).unwrap();
        fs::write(&real, "version = 1").unwrap();
        receiver.recv_timeout(LIMIT).unwrap();

        // Una skin nueva, y después un cambio en ella.
        fs::create_dir(skins[0].join("mía")).unwrap();
        receiver.recv_timeout(LIMIT).unwrap();
        fs::write(skins[0].join("mía/skin.toml"), "").unwrap();
        receiver.recv_timeout(LIMIT).unwrap();
    }
}
