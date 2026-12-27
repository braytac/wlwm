//! Cursores con nombre, del tema de cursores instalado o uno propio si no hay ninguno.

use std::{collections::HashMap, fs, path::Path};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            },
            gles::{GlesError, GlesRenderer},
        },
    },
    input::pointer::CursorIcon,
    utils::{Physical, Point, Transform},
};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke};
use tracing::info;
use xcursor::{CursorTheme, parser};

use crate::render::{Element, NamedCursor};

const DEFAULT_SIZE: u32 = 24;
/// Un archivo mayor no es un cursor razonable.
const MAX_BYTES: u64 = 16 << 20;

pub struct Cursors {
    theme: CursorTheme,
    size: u32,
    /// Por ícono y tamaño en píxeles físicos.
    loaded: HashMap<(CursorIcon, u32), Image>,
}

struct Image {
    buffer: MemoryRenderBuffer,
    width: u32,
    height: u32,
    hotspot: Point<f64, Physical>,
}

impl Cursors {
    /// Usa `XCURSOR_THEME` y `XCURSOR_SIZE`, como el resto de los escritorios.
    pub fn from_env() -> Self {
        let name = std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .filter(|size| (8..=256).contains(size))
            .unwrap_or(DEFAULT_SIZE);
        let theme = CursorTheme::load(&name);
        if theme
            .load_icon("default")
            .or_else(|| theme.load_icon("left_ptr"))
            .is_none()
        {
            info!(theme = name, "no hay cursores instalados; se usa uno propio");
        }
        Self {
            theme,
            size,
            loaded: HashMap::new(),
        }
    }

    fn load(theme: &CursorTheme, icon: CursorIcon, size: u32) -> Image {
        [icon, CursorIcon::Default]
            .iter()
            .flat_map(|icon| std::iter::once(icon.name()).chain(icon.alt_names().iter().copied()))
            .filter_map(|name| theme.load_icon(name))
            .find_map(|path| read(&path, size))
            .unwrap_or_else(|| arrow(size))
    }
}

/// La imagen de tamaño más parecido. De un cursor animado se usa el primer cuadro.
fn read(path: &Path, size: u32) -> Option<Image> {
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
    Some(Image::new(
        &image.pixels_rgba,
        (image.width, image.height),
        (image.xhot, image.yhot),
    ))
}

impl Image {
    fn new(rgba: &[u8], (width, height): (u32, u32), (x, y): (u32, u32)) -> Self {
        let size = (width as i32, height as i32);
        Self {
            buffer: MemoryRenderBuffer::from_slice(rgba, Fourcc::Abgr8888, size, 1, Transform::Normal, None),
            width,
            height,
            hotspot: (f64::from(x), f64::from(y)).into(),
        }
    }
}

/// Flecha blanca con borde negro.
fn arrow(size: u32) -> Image {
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
        return Image::new(&[0; 4], (1, 1), (0, 0));
    };
    let transform = tiny_skia::Transform::from_scale(unit, unit);
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    paint.set_color(Color::BLACK);
    pixmap.stroke_path(&path, &paint, &Stroke::default(), transform, None);
    let tip = unit.round() as u32;
    Image::new(pixmap.data(), (size, size), (tip, tip))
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
            .or_insert_with(|| Self::load(&self.theme, icon, size));
        // Las medidas de un elemento son lógicas; así ocupa los mismos píxeles que la imagen.
        let logical = |pixels: u32| (f64::from(pixels) / scale).round() as i32;
        let element = MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            (position - image.hotspot).to_i32_round::<i32>().to_f64(),
            &image.buffer,
            None,
            None,
            Some((logical(image.width).max(1), logical(image.height).max(1)).into()),
            Kind::Cursor,
        )?;
        Ok(vec![Element::Memory(element)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_theme_uses_the_arrow() {
        let theme = CursorTheme::load("no-existe-este-tema");
        let image = Cursors::load(&theme, CursorIcon::Wait, 48);
        assert!(image.width > 0 && image.height > 0);
        let arrow = arrow(48);
        assert_eq!((arrow.width, arrow.height), (48, 48));
        assert_eq!(arrow.hotspot, (2.0, 2.0).into());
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
