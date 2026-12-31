//! La papelera del usuario, como describe la especificación de freedesktop.org.
//!
//! Solo la de `$XDG_DATA_HOME`: lo que otros programas tiraron en la de un disco externo no aparece.
//! `data` es esa carpeta en todas las funciones.

use std::{
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf},
};

use crate::recent::local_path;

/// Algo que está en la papelera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Su nombre dentro de la papelera, que es el que identifica.
    pub name: OsString,
    /// Dónde estaba. `None` si no tiene ficha o no se entiende.
    pub original: Option<PathBuf>,
    /// Cuándo se tiró, como `2026-01-31T13:05:00`; vacío si no se sabe.
    pub deleted: String,
    pub directory: bool,
}

/// Carpeta donde queda lo tirado.
pub fn files(data: &Path) -> PathBuf {
    data.join("Trash/files")
}

fn infos(data: &Path) -> PathBuf {
    data.join("Trash/info")
}

fn record(data: &Path, name: &OsStr) -> PathBuf {
    let mut record = name.to_owned();
    record.push(".trashinfo");
    infos(data).join(record)
}

pub fn is_empty(data: &Path) -> bool {
    fs::read_dir(files(data)).map_or(true, |mut entries| entries.next().is_none())
}

/// Lo que hay, lo último que se tiró primero.
pub fn list(data: &Path) -> io::Result<Vec<Item>> {
    let entries = match fs::read_dir(files(data)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut items = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let info = crate::read_text(&record(data, &name), 64 * 1024).unwrap_or_default();
        let value = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        items.push(Item {
            original: value("Path=").and_then(|path| local_path(&format!("file://{path}"))),
            deleted: value("DeletionDate=").unwrap_or_default().to_owned(),
            directory: entry.file_type()?.is_dir(),
            name,
        });
    }
    items.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.name.cmp(&b.name)));
    Ok(items)
}

/// Un nombre que no se salga de la papelera.
fn inside(data: &Path, name: &OsStr) -> io::Result<PathBuf> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(part)), None) if part == name => Ok(files(data).join(name)),
        _ => Err(io::Error::other("el nombre no sirve")),
    }
}

/// Devuelve algo a donde estaba, sin pisar nada: si el nombre se ocupó, agrega un número.
pub fn restore(data: &Path, name: &OsStr) -> io::Result<PathBuf> {
    let from = inside(data, name)?;
    let original = list(data)?
        .into_iter()
        .find(|item| item.name == name)
        .and_then(|item| item.original)
        .ok_or_else(|| io::Error::other("no se sabe dónde estaba"))?;
    let (folder, own) = original
        .parent()
        .zip(original.file_name())
        .ok_or_else(|| io::Error::other("no se sabe dónde estaba"))?;
    fs::create_dir_all(folder)?;
    let directory = from.symlink_metadata()?.is_dir();
    let to = free_name(folder, own, directory);
    move_path(&from, &to)?;
    let _ = fs::remove_file(record(data, name));
    Ok(to)
}

/// Borra para siempre. Un enlace se borra sin tocar a dónde apunta.
pub fn delete(data: &Path, name: &OsStr) -> io::Result<()> {
    remove(&inside(data, name)?)?;
    let _ = fs::remove_file(record(data, name));
    Ok(())
}

/// Borra para siempre todo lo que se pueda. Devuelve el primer error.
pub fn empty(data: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for item in list(data)? {
        result = result.and(delete(data, &item.name));
    }
    if result.is_ok() {
        // Fichas sueltas y los tamaños que anota otro gestor de archivos.
        if let Ok(entries) = fs::read_dir(infos(data)) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_file(data.join("Trash/directorysizes"));
    }
    result
}

/// Escribe una ruta con `%XX` en lo que no puede ir en una dirección.
pub fn escape(path: &Path) -> String {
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

/// `informe.txt` → (`informe`, `.txt`). Una carpeta o un archivo oculto no tienen extensión.
pub fn split_name(name: &str, folder: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && !folder => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Copia un archivo, una carpeta o un enlace. `to` no tiene que existir.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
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

pub fn remove(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Mueve aunque el destino esté en otro disco. `to` no tiene que existir.
pub fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy(from, to)?;
            remove(from)
        }
        result => result,
    }
}

pub fn exists(path: &Path) -> bool {
    // Un enlace roto también ocupa el nombre.
    path.symlink_metadata().is_ok()
}

/// Un nombre libre en `folder`: `name`, o con un número antes de la extensión.
pub fn free_name(folder: &Path, name: &OsStr, directory: bool) -> PathBuf {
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

/// Envía a la papelera del usuario, como describe la especificación de freedesktop.org.
///
/// `data` es `$XDG_DATA_HOME`; `now`, la hora local como `2026-01-31T13:05:00`.
pub fn put(path: &Path, data: &Path, now: &str) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("no tiene nombre"))?;
    let directory = path.symlink_metadata()?.is_dir();
    let (files, info) = (files(data), infos(data));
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

    const NOW: &str = "2026-01-02T03:04:05";

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn what_is_thrown_away_comes_back_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let file = dir.path().join("carpeta/una nota.txt");
        fs::create_dir(dir.path().join("carpeta")).unwrap();
        for text in ["1", "2"] {
            fs::write(&file, text).unwrap();
            put(&file, &data, NOW).unwrap();
        }
        assert!(!file.exists() && !is_empty(&data));
        assert_eq!(read(data.join("Trash/files/una nota (2).txt")), "2");
        let info = read(data.join("Trash/info/una nota.txt.trashinfo"));
        assert!(
            info.contains("una%20nota.txt\nDeletionDate=2026-01-02T03:04:05\n"),
            "{info}"
        );
        let items = list(&data).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.original.as_ref() == Some(&file)));

        // La carpeta ya no está y el nombre se ocupa después de la primera.
        fs::remove_dir(dir.path().join("carpeta")).unwrap();
        assert_eq!(restore(&data, OsStr::new("una nota.txt")).unwrap(), file);
        let second = restore(&data, OsStr::new("una nota (2).txt")).unwrap();
        assert_eq!(second, dir.path().join("carpeta/una nota (2).txt"));
        assert_eq!((read(file), read(second)), ("1".into(), "2".into()));
        assert!(is_empty(&data) && list(&data).unwrap().is_empty());
    }

    #[test]
    fn emptying_does_not_follow_links_or_leave_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        assert!(is_empty(&data) && empty(&data).is_ok());
        let kept = dir.path().join("queda");
        fs::create_dir(&kept).unwrap();
        fs::write(kept.join("x"), "").unwrap();
        let link = dir.path().join("enlace");
        std::os::unix::fs::symlink(&kept, &link).unwrap();
        put(&link, &data, NOW).unwrap();
        for name in ["..", "../../queda", "a/b", ""] {
            assert!(delete(&data, OsStr::new(name)).is_err(), "{name}");
        }
        empty(&data).unwrap();
        assert!(is_empty(&data) && kept.join("x").exists());
    }
}
