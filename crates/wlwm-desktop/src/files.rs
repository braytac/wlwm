//! Lo que se hace con los archivos del escritorio: copiar, mover y renombrar.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use wlwm_xdg::{
    recent::local_path,
    trash::{copy, escape, exists, free_name, move_path},
};

/// Formato de los gestores de archivos de GTK: dice además si se cortó o se copió.
pub const GNOME_FILES: &str = "x-special/gnome-copied-files";
pub const URI_LIST: &str = "text/uri-list";
pub const TEXT: &str = "text/plain;charset=utf-8";

/// Archivos en el portapapeles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    /// Pegarlos los mueve.
    pub cut: bool,
}

/// Escribe una ruta como dirección `file://`.
fn uri(path: &Path) -> String {
    let mut text = String::from("file://");
    text.push_str(&escape(path));
    text
}

impl Clip {
    /// Lo que se entrega a quien pide `mime`.
    pub fn data(&self, mime: &str) -> String {
        let uris = self.paths.iter().map(|path| uri(path));
        match mime {
            GNOME_FILES => {
                let verb = if self.cut { "cut" } else { "copy" };
                std::iter::once(verb.to_owned())
                    .chain(uris)
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            URI_LIST => uris.map(|uri| uri + "\r\n").collect(),
            _ => self
                .paths
                .iter()
                .map(|path| path.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// Lee lo que entregó otro programa.
    pub fn parse(mime: &str, data: &str) -> Self {
        let mut lines = data.lines().map(str::trim);
        let cut = mime == GNOME_FILES && lines.next() == Some("cut");
        let paths = lines
            .filter(|line| !line.starts_with('#'))
            .filter_map(local_path)
            .collect();
        Self { paths, cut }
    }
}

/// Pone en `folder` lo que dice `clip`. Devuelve los nombres de lo que falló.
pub fn paste(folder: &Path, clip: &Clip) -> Vec<(PathBuf, io::Error)> {
    let mut failed = Vec::new();
    for from in &clip.paths {
        if let Err(error) = paste_one(folder, from, clip.cut) {
            failed.push((from.clone(), error));
        }
    }
    failed
}

fn paste_one(folder: &Path, from: &Path, cut: bool) -> io::Result<()> {
    let name = from
        .file_name()
        .ok_or_else(|| io::Error::other("no tiene nombre"))?;
    let directory = from.symlink_metadata()?.is_dir();
    // Cortar y pegar en el mismo lugar no hace nada.
    if cut && from.parent() == Some(folder) {
        return Ok(());
    }
    if directory && folder.canonicalize()?.starts_with(from.canonicalize()?) {
        return Err(io::Error::other(
            "no se puede pegar una carpeta dentro de sí misma",
        ));
    }
    let to = free_name(folder, name, directory);
    if cut {
        move_path(from, &to)
    } else {
        copy(from, &to)
    }
}

/// Cambia el nombre sin pisar nada.
pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return Err(io::Error::other("el nombre no sirve"));
    }
    let to = path.with_file_name(name);
    if to == path {
        return Ok(to);
    }
    if exists(&to) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(path, &to)?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wlwm_xdg::trash::split_name;

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn clipboard_goes_and_comes_back() {
        let clip = Clip {
            paths: vec!["/h/año 100%.txt".into(), "/h/b".into()],
            cut: true,
        };
        assert_eq!(Clip::parse(GNOME_FILES, &clip.data(GNOME_FILES)), clip);
        let copied = Clip::parse(URI_LIST, &clip.data(URI_LIST));
        assert_eq!((copied.paths, copied.cut), (clip.paths.clone(), false));
        assert!(Clip::parse(URI_LIST, "http://x/y\n# nada").paths.is_empty());
    }

    #[test]
    fn pasting_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("de"), dir.path().join("a"));
        fs::create_dir_all(from.join("carpeta/dentro")).unwrap();
        fs::create_dir(&to).unwrap();
        fs::write(from.join("x.txt"), "nuevo").unwrap();
        fs::write(to.join("x.txt"), "viejo").unwrap();
        let clip = Clip {
            paths: vec![from.join("x.txt"), from.join("carpeta")],
            cut: false,
        };
        assert!(paste(&to, &clip).is_empty());
        assert!(paste(&to, &clip).is_empty());
        assert_eq!(read(to.join("x.txt")), "viejo");
        assert_eq!(read(to.join("x (2).txt")), "nuevo");
        assert_eq!(read(to.join("x (3).txt")), "nuevo");
        assert!(to.join("carpeta (2)/dentro").is_dir());

        let cut = Clip {
            paths: vec![from.join("x.txt")],
            cut: true,
        };
        assert!(paste(&from, &cut).is_empty());
        assert!(from.join("x.txt").exists());
        assert!(paste(&to, &cut).is_empty());
        assert!(!from.join("x.txt").exists());
        assert_eq!(paste(&to, &cut).len(), 1, "ya no está");

        let inside = Clip {
            paths: vec![from.join("carpeta")],
            cut: false,
        };
        assert_eq!(paste(&from.join("carpeta/dentro"), &inside).len(), 1);
    }

    #[test]
    fn renaming_keeps_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        fs::write(&a, "a").unwrap();
        fs::write(dir.path().join("b"), "b").unwrap();
        for bad in ["", ".", "..", "x/y", "b"] {
            assert!(rename(&a, bad).is_err(), "{bad:?}");
        }
        assert_eq!(rename(&a, "c").unwrap(), dir.path().join("c"));
        assert_eq!(split_name("a.tar.gz", false), ("a.tar", ".gz"));
        assert_eq!(split_name(".oculto", false), (".oculto", ""));
        assert_eq!(split_name("v1.2", true), ("v1.2", ""));
    }
}
