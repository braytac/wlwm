//! Compara las ventanas con imágenes guardadas, como lo hace wlwm-shell.
//!
//! Van sin textos, que cambian con las fuentes instaladas, y con un cuadrado como ícono. Si el
//! cambio es a propósito, `WLWM_UPDATE_IMAGES=1 cargo test -p wlwm-control` las vuelve a guardar.

use std::path::Path;

use wlwm_system::network::{Network, Wifi};

use crate::{
    applets::Applet,
    data::{Data, Found},
    dialogs::KeepScreens,
    i18n::Texts,
    panel::Panel,
    stage::Stage,
    view::View,
};

/// Diferencia aceptada por canal: el redondeo de la CPU puede cambiar.
const TOLERANCE: u8 = 2;

fn compare(name: &str, stage: &mut Stage) {
    let (pixels, (width, height)) = stage.draw();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let path = folder.join(format!("{name}.png"));
    let save = |path: &Path| {
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8).unwrap();
    };
    if std::env::var_os("WLWM_UPDATE_IMAGES").is_some() {
        std::fs::create_dir_all(&folder).unwrap();
        save(&path);
        return;
    }
    let saved = image::open(&path).unwrap().into_rgba8();
    assert_eq!(saved.dimensions(), (width, height), "{name}");
    let wrong = saved
        .as_raw()
        .iter()
        .zip(&pixels)
        .position(|(a, b)| a.abs_diff(*b) > TOLERANCE);
    if let Some(index) = wrong {
        let actual = std::env::temp_dir().join(format!("wlwm-{name}.png"));
        save(&actual);
        let (x, y) = (index / 4 % width as usize, index / 4 / width as usize);
        panic!("{name} cambió en ({x}, {y}); quedó en {}", actual.display());
    }
}

fn blank(view: impl View + 'static) -> Stage {
    Stage::new(Box::new(view), Data::default(), Texts::blank())
}

#[test]
fn main_window() {
    for (name, classic) in [("categories", false), ("classic", true)] {
        compare(name, &mut blank(Panel::new(classic, &Texts::blank())));
    }
}

#[test]
fn applets() {
    let data = Data {
        network: Found::Ready(Network {
            wired: None,
            wifi: Some(Wifi {
                enabled: true,
                // La señal se escribe con números.
                points: Vec::new(),
            }),
            limited: false,
        }),
        ..Data::default()
    };
    compare(
        "network",
        &mut Stage::applet(Applet::Network, data, Texts::blank()),
    );
    let mut mouse = Stage::applet(Applet::Mouse, Data::default(), Texts::blank());
    compare("mouse", &mut mouse);
    let mut taskbar = Stage::applet(Applet::Taskbar, Data::default(), Texts::blank());
    compare("taskbar", &mut taskbar);
}

#[test]
fn question() {
    compare("question", &mut blank(KeepScreens::new()));
}
