//! Fondo de pantalla, imagen del usuario y símbolos. Se leen en un hilo aparte.

use std::path::{Path, PathBuf};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use tracing::warn;
use wlwm_config::Desktop;
use wlwm_theme::{Color, Skin, Wallpaper};
use wlwm_ui::{
    Image,
    image::{self, Fit},
};

use crate::pam::User;

const ARROW: &[u8] = include_bytes!("../assets/arrow.svg");
const USER: &[u8] = include_bytes!("../assets/user.svg");

/// Lo que se dibuja en un monitor.
pub struct Set {
    /// Para qué tamaño en píxeles es.
    pub pixels: (u32, u32),
    pub wallpaper: Option<Image>,
    pub picture: Option<Image>,
    pub arrow: Option<Image>,
}

/// Lee lo que hace falta para una pantalla de `pixels` y lo manda.
pub fn load(
    user: &User,
    desktop: &Desktop,
    config: Option<PathBuf>,
    skin: &Skin,
    pixels: (u32, u32),
    scale: f64,
    to: Sender<Set>,
) {
    let side = |side: i32| (f64::from(side) * scale).round().max(1.0) as u32;
    let (picture, arrow) = (side(skin.lock_screen.picture), side(16));
    let (user, ink) = (user.clone(), skin.colors.panel_text);
    let (mut path, fit) = (desktop.wallpaper.clone(), desktop.fit);
    let default = skin.wallpaper.clone();
    std::thread::spawn(move || {
        if path.as_os_str().is_empty() {
            path = Wallpaper::downloaded(&default, config.as_deref(), |error| {
                warn!(%error, "se usan los fondos por defecto de wlwm");
            });
        }
        let fit = match fit {
            wlwm_config::Fit::Fill => Fit::Fill,
            wlwm_config::Fit::Contain => Fit::Contain,
            wlwm_config::Fit::Stretch => Fit::Stretch,
            wlwm_config::Fit::Center => Fit::Center,
        };
        let set = Set {
            pixels,
            wallpaper: image::wallpaper(&path, pixels, fit, |error| {
                warn!(%error, "no se pudo usar el fondo elegido; queda el de wlwm");
            }),
            picture: portrait(&user, picture),
            arrow: symbol(ARROW, arrow, ink),
        };
        // Solo falla si el programa ya está cerrando.
        let _ = to.send(set);
    });
}

fn symbol(data: &[u8], side: u32, color: Color) -> Option<Image> {
    let image = image::decode(data, side, side, Fit::Contain);
    image.ok().map(|image| image.tinted(color))
}

/// La que eligió el usuario, o un símbolo sobre un círculo.
fn portrait(user: &User, side: u32) -> Option<Image> {
    let found = places(user)
        .into_iter()
        .filter(|path| path.is_file())
        .find_map(|path| image::load(&path, side, side, Fit::Fill).ok());
    if let Some(image) = found {
        return round(&image);
    }
    let white = Color::rgb(255, 255, 255);
    symbol(USER, side / 2, white).and_then(|symbol| on_circle(&symbol, side))
}

fn places(user: &User) -> [PathBuf; 3] {
    let home = Path::new(&user.home);
    [
        Path::new("/var/lib/AccountsService/icons").join(&user.login),
        home.join(".face"),
        home.join(".face.icon"),
    ]
}

/// Cuánto cubre el círculo del píxel que está en `x`, `y`, de 0 a 1.
fn inside(x: u32, y: u32, side: u32) -> f32 {
    let half = side as f32 / 2.0;
    let from = |at: u32| at as f32 + 0.5 - half;
    (half - from(x).hypot(from(y)) + 0.5).clamp(0.0, 1.0)
}

/// Píxeles RGBA de un cuadrado de `side`, según `pixel`.
fn square(side: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Option<Image> {
    let rows = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    Image::from_rgba(rows.flat_map(|(x, y)| pixel(x, y)).collect(), side, side)
}

fn at(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let start = (y as usize * image.size().0 as usize + x as usize) * 4;
    // Vienen en el orden de `wl_shm`.
    match image.data().get(start..start + 4) {
        Some([b, g, r, a]) => [*r, *g, *b, *a],
        _ => [0; 4],
    }
}

fn round(image: &Image) -> Option<Image> {
    let side = image.size().0;
    square(side, |x, y| {
        let cover = inside(x, y, side);
        at(image, x, y).map(|value| (f32::from(value) * cover).round() as u8)
    })
}

fn on_circle(symbol: &Image, side: u32) -> Option<Image> {
    /// Gris traslúcido, premultiplicado.
    const CIRCLE: [f32; 4] = [110.0, 110.0, 110.0, 200.0];
    let margin = (side - symbol.size().0) / 2;
    square(side, |x, y| {
        let cover = inside(x, y, side);
        let over = match (x.checked_sub(margin), y.checked_sub(margin)) {
            (Some(x), Some(y)) if x < symbol.size().0 && y < symbol.size().1 => at(symbol, x, y),
            _ => [0; 4],
        };
        let rest = 1.0 - f32::from(over[3]) / 255.0;
        std::array::from_fn(|index| (f32::from(over[index]) + CIRCLE[index] * cover * rest).round() as u8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portraits_are_round() {
        let full = square(64, |_, _| [10, 20, 30, 255]).unwrap();
        let round = round(&full).unwrap();
        assert_eq!(at(&round, 0, 0), [0; 4]);
        assert_eq!(at(&round, 32, 32), [10, 20, 30, 255]);
        let nobody = User {
            login: "../nadie".into(),
            name: String::new(),
            home: "/no/existe".into(),
        };
        let own = portrait(&nobody, 65).unwrap();
        assert_eq!((own.size(), at(&own, 0, 0)), ((65, 65), [0; 4]));
        assert!(at(&own, 32, 5)[3] > 100);
    }
}
