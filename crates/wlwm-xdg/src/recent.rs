//! Archivos abiertos hace poco, según la especificación «Desktop Bookmarks».

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::PathBuf,
};

use roxmltree::Document;

use crate::{dirs::Dirs, read_text};

/// GTK guarda el historial entero: puede ser grande.
const MAX_BYTES: u64 = 16 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    pub mime: String,
    /// Última vez que se abrió o se guardó, en segundos desde 1970.
    pub used: i64,
}

/// Dónde los anotan los programas.
pub fn file(dirs: &Dirs) -> Option<PathBuf> {
    Some(dirs.data.first()?.join("recently-used.xbel"))
}

/// Hasta `most` archivos que todavía existen, del más nuevo al más viejo. Sin historial, ninguno.
pub fn load(dirs: &Dirs, most: usize) -> Vec<Recent> {
    let Some(path) = file(dirs) else {
        return Vec::new();
    };
    let mut found = match read_text(&path, MAX_BYTES).map(|text| parse(&text)) {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => {
            tracing::warn!(path = %path.display(), %error, "no se pudieron leer los archivos recientes");
            Vec::new()
        }
        // No existe hasta que un programa anota el primero.
        Err(_) => Vec::new(),
    };
    found.sort_by_key(|recent| std::cmp::Reverse(recent.used));
    found
        .into_iter()
        .filter(|recent| recent.path.is_file())
        .take(most)
        .collect()
}

/// Un historial sin nada, como el que crea GTK.
const EMPTY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info"
></xbel>
"#;

/// Olvida los archivos recientes, también para los demás programas. Los archivos no se tocan.
pub fn clear(dirs: &Dirs) -> io::Result<()> {
    let Some(path) = file(dirs).filter(|path| path.exists()) else {
        return Ok(());
    };
    // El nombre de un archivo abierto es privado, y el historial también.
    let temporary = path.with_extension(format!("xbel.{}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let written = options
        .open(&temporary)
        .and_then(|mut file| file.write_all(EMPTY.as_bytes()))
        .and_then(|()| fs::rename(&temporary, &path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn parse(text: &str) -> Result<Vec<Recent>, roxmltree::Error> {
    let document = Document::parse(text)?;
    let bookmarks = document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("bookmark"));
    Ok(bookmarks
        .filter_map(|bookmark| {
            let path = local_path(bookmark.attribute("href")?)?;
            // Lo que un programa marca como privado es solo para él.
            let named = |name| bookmark.descendants().find(|node| node.tag_name().name() == name);
            if named("private").is_some() {
                return None;
            }
            let used = ["visited", "modified", "added"]
                .iter()
                .filter_map(|name| bookmark.attribute(*name)?.parse::<jiff::Timestamp>().ok())
                .max()?;
            Some(Recent {
                path,
                mime: named("mime-type")?.attribute("type")?.to_owned(),
                used: used.as_second(),
            })
        })
        .collect())
}

/// Ruta de una dirección `file://` de este equipo.
pub fn local_path(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?;
    if !encoded.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first != b'%' {
            bytes.push(*first);
            continue;
        }
        let digit = |byte: Option<&u8>| char::from(*byte?).to_digit(16);
        let value = digit(tail.first())? * 16 + digit(tail.get(1))?;
        bytes.push(value as u8);
        rest = tail.get(2..)?;
    }
    (!bytes.contains(&0)).then(|| OsString::from_vec(bytes).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_and_only_what_exists() {
        let dir = tempfile::tempdir().unwrap();
        let mut dirs = Dirs::from(|_| None);
        dirs.data = vec![dir.path().to_owned()];
        assert_eq!(load(&dirs, 9), []);

        for name in ["año 1.txt", "b.png", "privado.txt"] {
            fs::write(dir.path().join(name), "").unwrap();
        }
        let entry = |name: &str, day: u32, extra: &str| {
            format!(
                r#"<bookmark href="file://{}/{name}" added="2026-01-01T00:00:00Z" modified="2026-01-0{day}T00:00:00.123456Z" visited="2026-01-01T00:00:00Z">
                <info><metadata owner="http://freedesktop.org"><mime:mime-type type="text/plain"/>{extra}</metadata></info></bookmark>"#,
                dir.path().display()
            )
        };
        let text = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <xbel version="1.0" xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
              xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info">{}{}{}{}
            <bookmark href="https://a.b/" modified="2026-01-09T00:00:00Z"/></xbel>"#,
            entry("a%C3%B1o%201.txt", 2, ""),
            entry("b.png", 3, ""),
            entry("borrado.txt", 4, ""),
            entry("privado.txt", 5, "<bookmark:private/>"),
        );
        let file = file(&dirs).unwrap();
        fs::write(&file, &text).unwrap();
        let names = |most| -> Vec<String> {
            load(&dirs, most)
                .iter()
                .map(|recent| recent.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(9), ["b.png", "año 1.txt"]);
        assert_eq!(names(1), ["b.png"]);

        clear(&dirs).unwrap();
        assert_eq!(load(&dirs, 9), []);
        assert_eq!(parse(&fs::read_to_string(&file).unwrap()), Ok(Vec::new()));
        assert!(dir.path().join("b.png").exists());

        fs::write(&file, &text[..text.len() - 9]).unwrap();
        assert_eq!(load(&dirs, 9), []);
        fs::write(&file, "<a>".repeat(50_000)).unwrap();
        assert_eq!(load(&dirs, 9), []);
    }

    #[test]
    fn only_local_files() {
        assert_eq!(local_path("file:///a%20b"), Some("/a b".into()));
        for uri in [
            "file://otro/a",
            "http://a/",
            "file:///%",
            "file:///%2",
            "file:///%zz",
            "file:///%00",
        ] {
            assert_eq!(local_path(uri), None, "{uri}");
        }
    }
}
