//! Lo que wlwm usa de las especificaciones de freedesktop.org.
//!
//! No depende de Wayland. Todo lee del disco: va fuera del hilo que dibuja.

pub mod apps;
pub mod dirs;
pub mod entry;
pub mod exec;
pub mod icons;
mod ini;
pub mod launch;
pub mod locale;
pub mod matching;
pub mod mime;
pub mod recent;
pub mod themes;

use std::{fs, io, io::Read, path::Path};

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
