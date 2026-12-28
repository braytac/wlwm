//! Cursores con nombre, del tema de cursores instalado o uno propio si no hay ninguno.

use std::{collections::HashMap, fs, path::Path};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::Kind,
            gles::{GlesError, GlesRenderer},
        },
    },
    input::pointer::CursorIcon,
    utils::{Physical, Point},
};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke};
use tracing::info;
use wlwm_xdg::{dirs::Dirs, themes};
use xcursor::{CursorTheme, parser};

use crate::{
    paint::Picture,
    render::{Element, NamedCursor},
};

const DEFAULT_SIZE: u32 = 24;
/// Un archivo mayor no es un cursor razonable.
const MAX_BYTES: u64 = 16 << 20;

pub struct Cursors {
    /// Los que pidió la skin.
    preferred: Vec<String>,
    theme: CursorTheme,
    size: u32,
    /// Por ícono y tamaño en píxeles físicos.
    loaded: HashMap<(CursorIcon, u32), Image>,
}

struct Image {
    picture: Picture,
    hotspot: Point<f64, Physical>,
}

impl Cursors {
    /// Usa `XCURSOR_THEME` y `XCURSOR_SIZE`, como el resto de los escritorios, hasta que se elija
    /// otro tema.
    pub fn from_env() -> Self {
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .filter(|size| (8..=256).contains(size))
            .unwrap_or(DEFAULT_SIZE);
        Self {
            preferred: Vec::new(),
            theme: open(&default_name()),
            size,
            loaded: HashMap::new(),
        }
    }

    /// Pasa al primer tema instalado de `names`. No hace nada si ya se pidieron los mismos.
    pub fn set_themes(&mut self, names: &[String]) {
        if self.preferred == names {
            return;
        }
        let dirs = Dirs::from_env();
        let name = themes::cursor(&dirs, names).map_or_else(default_name, str::to_owned);
        self.preferred = names.to_vec();
        self.theme = open(&name);
        self.loaded.clear();
    }

    fn load(theme: &CursorTheme, icon: CursorIcon, size: u32, scale: f64) -> Image {
        [icon, CursorIcon::Default]
            .iter()
            .flat_map(|icon| std::iter::once(icon.name()).chain(icon.alt_names().iter().copied()))
            .filter_map(|name| theme.load_icon(name))
            .find_map(|path| read(&path, size))
            .unwrap_or_else(|| arrow(size))
            .into_image(scale)
    }
}

/// El puntero por defecto como lo quiere X11: píxeles BGRA, tamaño y punta.
pub(crate) fn root_cursor() -> (Vec<u8>, (u16, u16), (u16, u16)) {
    let cursors = Cursors::from_env();
    let mut pixels = ["default", "left_ptr"]
        .iter()
        .filter_map(|name| cursors.theme.load_icon(name))
        .find_map(|path| read(&path, cursors.size))
        .unwrap_or_else(|| arrow(cursors.size));
    for pixel in pixels.rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let side = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
    (
        pixels.rgba,
        (side(pixels.width), side(pixels.height)),
        (side(pixels.hotspot.0), side(pixels.hotspot.1)),
    )
}

fn default_name() -> String {
    std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into())
}

fn open(name: &str) -> CursorTheme {
    let theme = CursorTheme::load(name);
    if theme
        .load_icon("default")
        .or_else(|| theme.load_icon("left_ptr"))
        .is_none()
    {
        info!(theme = name, "no hay cursores instalados; se usa uno propio");
    }
    theme
}

/// La imagen de tamaño más parecido. De un cursor animado se usa el primer cuadro.
fn read(path: &Path, size: u32) -> Option<Pixels> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let image = parser::parse_xcursor(&fs::read(path).ok()?)?
        .into_iter()
        .min_by_key(|image| image.size.abs_diff(size))?;
    let bytes = 4 * image.width as usize * image.height as usize;
    if bytes == 0 || image.pixels_rgba.len() != bytes {
        return None;
    }
    Some(Pixels {
        rgba: image.pixels_rgba,
        width: image.width,
        height: image.height,
        hotspot: (image.xhot, image.yhot),
    })
}

/// Imagen tal como viene del tema.
struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    hotspot: (u32, u32),
}

impl Pixels {
    /// Agrega margen transparente hasta un tamaño lógico entero. Así cada píxel de la imagen cae
    /// en uno de la pantalla también con escalas como 1,25.
    fn into_image(self, scale: f64) -> Image {
        let logical = |pixels: u32| (f64::from(pixels) / scale).ceil() as i32;
        let size = (logical(self.width), logical(self.height));
        let pixels =
            |logical: i32, least: u32| ((f64::from(logical) * scale).round() as usize).max(least as usize);
        let (width, height) = (pixels(size.0, self.width), pixels(size.1, self.height));
        let mut padded = vec![0; 4 * width * height];
        let rows = self.rgba.chunks_exact(4 * self.width as usize);
        for (to, from) in padded.chunks_exact_mut(4 * width).zip(rows) {
            to[..from.len()].copy_from_slice(from);
        }
        Image {
            picture: Picture::new(
                &padded,
                Fourcc::Abgr8888,
                (width as i32, height as i32),
                size.into(),
            ),
            hotspot: (f64::from(self.hotspot.0), f64::from(self.hotspot.1)).into(),
        }
    }
}

/// Flecha blanca con borde negro.
fn arrow(size: u32) -> Pixels {
    let unit = size as f32 / 24.0;
    let mut path = PathBuilder::new();
    path.move_to(1.0, 1.0);
    for (x, y) in [
        (1.0, 17.0),
        (5.0, 13.5),
        (7.5, 19.5),
        (10.0, 18.5),
        (7.5, 12.5),
        (12.5, 12.5),
    ] {
        path.line_to(x, y);
    }
    path.close();
    // `size` está entre 8 y 1024 y el trazado es fijo: ninguno de los dos puede fallar.
    let (Some(mut pixmap), Some(path)) = (Pixmap::new(size, size), path.finish()) else {
        return Pixels {
            rgba: vec![0; 4],
            width: 1,
            height: 1,
            hotspot: (0, 0),
        };
    };
    let transform = tiny_skia::Transform::from_scale(unit, unit);
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    paint.set_color(Color::BLACK);
    pixmap.stroke_path(&path, &paint, &Stroke::default(), transform, None);
    let tip = unit.round() as u32;
    Pixels {
        rgba: pixmap.take(),
        width: size,
        height: size,
        hotspot: (tip, tip),
    }
}

impl NamedCursor for Cursors {
    fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        icon: CursorIcon,
        position: Point<f64, Physical>,
        scale: f64,
    ) -> Result<Vec<Element>, GlesError> {
        let size = (f64::from(self.size) * scale).round() as u32;
        let image = self
            .loaded
            .entry((icon, size))
            .or_insert_with(|| Self::load(&self.theme, icon, size, scale));
        let location = (position - image.hotspot).to_i32_round();
        let element = image.picture.element(renderer, location, Kind::Cursor)?;
        Ok(vec![Element::Memory(element)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_arrow_is_padded_to_whole_logical_pixels() {
        let arrow = arrow(30);
        assert_eq!((arrow.width, arrow.height, arrow.hotspot), (30, 30, (1, 1)));
        assert!(arrow.rgba.iter().any(|byte| *byte != 0));
        for scale in [1.0, 1.25, 1.5, 1.75, 3.0] {
            let pixels = Pixels {
                rgba: vec![0xff; 4 * 31 * 17],
                width: 31,
                height: 17,
                hotspot: (0, 0),
            };
            let (width, height) = pixels.into_image(scale).picture.pixels();
            assert!(width >= 31 && height >= 17, "{scale}: {width}x{height}");
        }
    }

    #[test]
    fn broken_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cursor");
        for content in [&b""[..], b"Xcur", b"no es un cursor", &[0xff; 64]] {
            fs::write(&path, content).unwrap();
            assert!(read(&path, 24).is_none());
        }
    }
}
