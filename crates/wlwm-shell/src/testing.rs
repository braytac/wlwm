//! Ayudas para las pruebas.

use std::fs;

use wlwm_xdg::{apps::Apps, dirs::Dirs, locale::Locale};

use crate::bus::{
    notify::{Notice, Urgency},
    tray::{Icon, Item, Status},
};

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

pub fn tray_item(id: &str) -> Item {
    Item {
        key: format!(":1.1/{id}"),
        id: id.to_owned(),
        title: id.to_owned(),
        status: Status::Active,
        icon: Icon::Name {
            name: id.to_owned(),
            folder: None,
        },
        tip: id.to_owned(),
        is_menu: false,
        menu: None,
    }
}

pub fn notice(id: u32, title: &str) -> Notice {
    Notice {
        id,
        app: "Correo".into(),
        entry: None,
        title: title.to_owned(),
        body: String::new(),
        icon: Icon::None,
        picture: Icon::None,
        urgency: Urgency::Normal,
        actions: Vec::new(),
        clickable: false,
        resident: false,
        transient: false,
        timeout: None,
        file: None,
    }
}
