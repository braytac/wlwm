//! Lo que se hace con los archivos del escritorio: copiar, mover, renombrar y enviar a la papelera.

use std::{
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use wlwm_xdg::recent::local_path;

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

fn escape(path: &Path) -> String {
    let mut text = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            // Escribir en un `String` no falla.
            let _ = write!(text, "%{byte:02X}");
        }
    }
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

/// `informe.txt` → (`informe`, `.txt`). Una carpeta o un archivo oculto no tienen extensión.
pub fn split_name(name: &str, folder: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && !folder => name.split_at(dot),
        _ => (name, ""),
    }
}

fn exists(path: &Path) -> bool {
    // Un enlace roto también ocupa el nombre.
    path.symlink_metadata().is_ok()
}

/// Un nombre libre en `folder`: `name`, o con un número antes de la extensión.
fn free_name(folder: &Path, name: &OsStr, directory: bool) -> PathBuf {
    let path = folder.join(name);
    if !exists(&path) {
        return path;
    }
    let bytes = name.as_bytes();
    let dot = bytes.iter().rposition(|&byte| byte == b'.');
    let split = match dot {
        Some(dot) if dot > 0 && !directory => dot,
        _ => bytes.len(),
    };
    let (stem, extension) = bytes.split_at(split);
    let mut number = 2u32;
    loop {
        let mut name = stem.to_vec();
        name.extend_from_slice(format!(" ({number})").as_bytes());
        name.extend_from_slice(extension);
        let path = folder.join(OsString::from_vec(name));
        if !exists(&path) {
            return path;
        }
        number += 1;
    }
}

/// Copia un archivo, una carpeta o un enlace. `to` no tiene que existir.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let data = from.symlink_metadata()?;
    if data.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)
    } else if data.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, data.permissions())
    } else if data.is_file() {
        fs::copy(from, to).map(|_| ())
    } else {
        Err(io::Error::other("no es un archivo ni una carpeta"))
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Mueve aunque el destino esté en otro disco. `to` no tiene que existir.
fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy(from, to)?;
            remove(from)
        }
        result => result,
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

/// Envía a la papelera del usuario, como describe la especificación de freedesktop.org.
///
/// `data` es `$XDG_DATA_HOME`; `now`, la hora local como `2026-01-31T13:05:00`.
pub fn trash(path: &Path, data: &Path, now: &str) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("no tiene nombre"))?;
    let directory = path.symlink_metadata()?.is_dir();
    let (files, info) = (data.join("Trash/files"), data.join("Trash/info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let mut number = 1u32;
    loop {
        let mut candidate = name.to_owned();
        if number > 1 {
            let (stem, extension) = split_name(name.to_str().unwrap_or("archivo"), directory);
            candidate = format!("{stem} ({number}){extension}").into();
        }
        number += 1;
        let mut record = candidate.clone();
        record.push(".trashinfo");
        let target = files.join(&candidate);
        if exists(&target) {
            continue;
        }
        // Crear la ficha reserva el nombre.
        let file = fs::File::options()
            .write(true)
            .create_new(true)
            .open(info.join(&record));
        let mut file = match file {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let text = format!("[Trash Info]\nPath={}\nDeletionDate={now}\n", escape(path));
        let moved = io::Write::write_all(&mut file, text.as_bytes()).and_then(|()| move_path(path, &target));
        if moved.is_err() {
            let _ = fs::remove_file(info.join(&record));
        }
        return moved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn trash_keeps_where_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let file = dir.path().join("una nota.txt");
        for text in ["1", "2"] {
            fs::write(&file, text).unwrap();
            trash(&file, &data, "2026-01-02T03:04:05").unwrap();
        }
        assert!(!file.exists());
        assert_eq!(read(data.join("Trash/files/una nota (2).txt")), "2");
        let info = read(data.join("Trash/info/una nota.txt.trashinfo"));
        assert!(
            info.contains("una%20nota.txt\nDeletionDate=2026-01-02T03:04:05\n"),
            "{info}"
        );
    }
}
