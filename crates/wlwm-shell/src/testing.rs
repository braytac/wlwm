//! Ayudas para las pruebas.

use std::fs;

use wlwm_xdg::{apps::Apps, dirs::Dirs, locale::Locale};

/// Aplicaciones con estos `.desktop`: nombre de archivo y líneas.
pub fn apps(files: &[(&str, &str)]) -> Apps {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("applications");
    fs::create_dir(&folder).unwrap();
    for (name, lines) in files {
        let text = format!("[Desktop Entry]\nType=Application\n{lines}\n");
        fs::write(folder.join(name), text).unwrap();
    }
    let mut dirs = Dirs::from(|_| None);
    dirs.data = vec![dir.path().to_owned()];
    Apps::scan(&dirs, &Locale::default())
}

pub fn catalog(files: &[(&str, &str)]) -> crate::catalog::Catalog {
    crate::catalog::Catalog::new(apps(files))
}
