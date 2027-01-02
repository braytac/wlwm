//! Lo que wlwm usa de las especificaciones de freedesktop.org.
//!
//! No depende de Wayland. Todo lee del disco: va fuera del hilo que dibuja.

pub mod appimage;
pub mod apps;
pub mod autostart;
pub mod dirs;
pub mod entry;
pub mod exec;
pub mod icons;
mod ini;
pub mod launch;
pub mod locale;
pub mod matching;
pub mod mime;
pub mod polkit;
pub mod recent;
pub mod shortcut;
pub mod themes;
pub mod trash;
pub mod typed;

use std::{
    fs, io,
    io::{Read, Write},
    path::Path,
};

/// Lee un archivo de texto de hasta `limit` bytes. Rechaza lo que no sea un archivo común: leer
/// una tubería no termina nunca.
fn read_text(path: &Path, limit: u64) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("no es un archivo"));
    }
    let mut text = Vec::new();
    fs::File::open(path)?.take(limit + 1).read_to_end(&mut text)?;
    if text.len() as u64 > limit {
        return Err(io::Error::other("el archivo es demasiado grande"));
    }
    String::from_utf8(text).map_err(|_| io::Error::other("no está en UTF-8"))
}

/// Escribe un archivo del usuario: queda el de antes o el nuevo, nunca uno a medias.
fn write_text(path: &Path, text: &str) -> io::Result<()> {
    // Si es un enlace, se cambia el archivo al que apunta.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = folder.join(format!(".{name}.{}", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        if let Ok(data) = fs::metadata(&path) {
            file.set_permissions(data.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}
