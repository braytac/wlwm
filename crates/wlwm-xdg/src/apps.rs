//! Aplicaciones instaladas.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use tracing::warn;

use crate::{dirs::Dirs, entry::Entry, locale::Locale};

/// Subcarpetas dentro de subcarpetas que se recorren como máximo.
const MAX_DEPTH: usize = 8;

/// Aplicaciones por ID, como `org.gnome.Calculator.desktop`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Apps(BTreeMap<String, Entry>);

impl Apps {
    /// Recorre las carpetas de aplicaciones. El primer archivo con un ID tapa a los demás, y uno
    /// defectuoso se omite con un aviso.
    pub fn scan(dirs: &Dirs, locale: &Locale) -> Self {
        let mut apps = BTreeMap::new();
        let mut seen = HashSet::new();
        for folder in &dirs.data {
            let mut files = Vec::new();
            collect(&folder.join("applications"), "", 0, &mut files);
            for (id, path) in files {
                if !seen.insert(id.clone()) {
                    continue;
                }
                match Entry::load(&path, locale) {
                    Ok(entry) if entry.hidden => {}
                    Ok(entry) => {
                        apps.insert(id, entry);
                    }
                    Err(error) => warn!(path = %path.display(), %error, "se omite una aplicación"),
                }
            }
        }
        Self(apps)
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.0.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.0.iter().map(|(id, entry)| (id.as_str(), entry))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Junta los `.desktop` de `folder`. El ID de `kde/app.desktop` es `kde-app.desktop`.
fn collect(folder: &Path, prefix: &str, depth: usize, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if path.is_dir() {
            if depth < MAX_DEPTH {
                collect(&path, &format!("{prefix}{name}-"), depth + 1, files);
            }
        } else if name.ends_with(".desktop") {
            files.push((format!("{prefix}{name}"), path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, name: &str, extra: &str) {
        let path = root.join("applications").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=x\n{extra}");
        fs::write(path, text).unwrap();
    }

    #[test]
    fn first_folder_wins_and_broken_files_are_skipped() {
        let (user, system) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(user.path(), "a.desktop", "Mía", "");
        write(system.path(), "a.desktop", "Del sistema", "");
        write(system.path(), "kde/b.desktop", "B", "");
        write(user.path(), "borrada.desktop", "Borrada", "Hidden=true\n");
        write(system.path(), "borrada.desktop", "Borrada", "");
        write(system.path(), "rota.desktop", "Rota", "basura");
        write(system.path(), "nota.txt", "No es", "");
        // Un enlace a su propia carpeta no cuelga la búsqueda.
        std::os::unix::fs::symlink(".", system.path().join("applications/vuelta")).unwrap();
        fs::write(
            system.path().join("applications/binaria.desktop"),
            [0xff, 0xfe, 0],
        )
        .unwrap();

        let mut dirs = Dirs::from(|_| None);
        dirs.data = vec![
            user.path().to_owned(),
            "/no-existe".into(),
            system.path().to_owned(),
        ];
        let apps = Apps::scan(&dirs, &Locale::default());
        assert_eq!(apps.get("a.desktop").unwrap().name, "Mía");
        assert_eq!(apps.get("kde-b.desktop").unwrap().name, "B");
        for missing in ["borrada.desktop", "rota.desktop", "binaria.desktop", "nota.txt"] {
            assert!(apps.get(missing).is_none(), "{missing}");
        }
    }
}
