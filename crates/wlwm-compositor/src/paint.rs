//! Dibujo por CPU de lo que muestra el propio compositor: títulos, botones y menú de sistema.

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Wrap,
};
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
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};
use tiny_skia::{Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke};

use crate::theme::{FONT_SIZE, FONTS, Rgb};

/// Largo máximo de un título, en caracteres. El cliente puede mandar uno enorme.
const MAX_TEXT: usize = 256;

/// Tipografías cargadas. Se crea con el primer texto, porque leer las del sistema tarda.
pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    family: Option<&'static str>,
}

impl Default for Fonts {
    fn default() -> Self {
        let system = FontSystem::new();
        let installed = |name: &str| {
            system
                .db()
                .faces()
                .any(|face| face.families.iter().any(|(family, _)| family == name))
        };
        let family = FONTS.iter().copied().find(|name| installed(name));
        Self {
            system,
            glyphs: SwashCache::new(),
            family,
        }
    }
}

/// Lienzo en píxeles físicos que se usa con medidas lógicas.
pub struct Canvas {
    pixmap: Pixmap,
    size: Size<i32, Logical>,
    scale: f32,
}

impl Canvas {
    /// `None` si el tamaño es cero o imposible.
    pub fn new(width: i32, height: i32, scale: f64) -> Option<Self> {
        let pixels = |value: i32| (f64::from(value) * scale).round() as u32;
        Some(Self {
            pixmap: Pixmap::new(pixels(width), pixels(height))?,
            size: (width, height).into(),
            scale: scale as f32,
        })
    }

    pub fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
        let mut paint = Paint {
            anti_alias: false,
            ..Paint::default()
        };
        paint.set_color(color.color());
        let edge = |value: f32| (value * self.scale).round();
        if let Some(rect) = Rect::from_ltrb(edge(x), edge(y), edge(x + width), edge(y + height)) {
            self.pixmap
                .fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
        }
    }

    /// Líneas de un píxel físico entre pares de puntos.
    pub fn lines(&mut self, lines: &[[f32; 4]], color: Rgb) {
        let mut path = PathBuilder::new();
        // Al medio del píxel, para que las líneas rectas salgan nítidas.
        let at = |value: f32| (value * self.scale).round() + 0.5;
        for [x1, y1, x2, y2] in lines {
            path.move_to(at(*x1), at(*y1));
            path.line_to(at(*x2), at(*y2));
        }
        let Some(path) = path.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color.color());
        let stroke = Stroke {
            width: self.scale.round().max(1.0),
            line_cap: tiny_skia::LineCap::Square,
            ..Stroke::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
    }

    /// Una línea de texto centrada en la franja que empieza en `y`. Recorta con puntos
    /// suspensivos lo que no entra en `width`.
    #[expect(clippy::too_many_arguments, reason = "son las medidas de una caja de texto")]
    pub fn text(
        &mut self,
        fonts: &mut Fonts,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: Rgb,
    ) {
        if width <= 0.0 {
            return;
        }
        let text: String = text
            .chars()
            .take(MAX_TEXT)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let line = (height * self.scale).max(1.0);
        let mut buffer = Buffer::new(&mut fonts.system, Metrics::new(FONT_SIZE * self.scale, line));
        buffer.set_wrap(Wrap::None);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        buffer.set_size(Some(width * self.scale), Some(line));
        let family = fonts.family.map_or(Family::SansSerif, Family::Name);
        buffer.set_text(&text, &Attrs::new().family(family), Shaping::Advanced, None);

        let (left, top) = ((x * self.scale).round() as i32, (y * self.scale).round() as i32);
        let (columns, rows) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let limit = left + (width * self.scale) as i32;
        let pixels = self.pixmap.pixels_mut();
        buffer.draw(
            &mut fonts.system,
            &mut fonts.glyphs,
            TextColor::rgb(color.0, color.1, color.2),
            |x, y, w, h, color| {
                for py in y..y + h as i32 {
                    for px in x..x + w as i32 {
                        let (px, py) = (px + left, py + top);
                        if px >= left.max(0) && px < columns.min(limit) && py >= 0 && py < rows {
                            blend(&mut pixels[(py * columns + px) as usize], color);
                        }
                    }
                }
            },
        );
    }

    pub fn into_picture(self) -> Picture {
        let pixels = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        Picture::new(self.pixmap.data(), pixels, self.size)
    }
}

/// Imagen dibujada a la resolución exacta de un monitor.
pub struct Picture {
    buffer: MemoryRenderBuffer,
    /// Píxeles de la imagen.
    pixels: (i32, i32),
    /// Lo que ocupa en la pantalla, antes de aplicar la escala.
    size: Size<i32, Logical>,
}

impl Picture {
    /// `rgba` está premultiplicado y tiene cuatro bytes por píxel.
    pub fn new(rgba: &[u8], pixels: (i32, i32), size: Size<i32, Logical>) -> Self {
        Self {
            buffer: MemoryRenderBuffer::from_slice(
                rgba,
                Fourcc::Abgr8888,
                pixels,
                1,
                Transform::Normal,
                None,
            ),
            pixels,
            size,
        }
    }

    #[cfg(test)]
    pub fn pixels(&self) -> (i32, i32) {
        self.pixels
    }

    pub fn element(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<i32, Physical>,
        kind: Kind,
    ) -> Result<MemoryRenderBufferRenderElement<GlesRenderer>, GlesError> {
        // Sin el origen explícito, smithay toma solo una parte de la imagen, del tamaño lógico.
        let source = Rectangle::from_size((f64::from(self.pixels.0), f64::from(self.pixels.1)).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location.to_f64(),
            &self.buffer,
            None,
            Some(source),
            Some(self.size),
            kind,
        )
    }
}

fn blend(pixel: &mut PremultipliedColorU8, color: TextColor) {
    let alpha = u32::from(color.a());
    let mix =
        |old: u8, new: u8| ((u32::from(old) * (255 - alpha) + u32::from(new) * alpha + 127) / 255) as u8;
    let a = mix(pixel.alpha(), 255);
    let (r, g, b) = (
        mix(pixel.red(), color.r()),
        mix(pixel.green(), color.g()),
        mix(pixel.blue(), color.b()),
    );
    // La mezcla de dos colores premultiplicados válidos también lo es.
    if let Some(mixed) = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a) {
        *pixel = mixed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Rgb = Rgb(0, 0, 0);
    const WHITE: Rgb = Rgb(255, 255, 255);

    fn dark(canvas: &Canvas, from: u32, to: u32) -> usize {
        let width = canvas.pixmap.width();
        let pixels = canvas.pixmap.pixels();
        (0..pixels.len())
            .filter(|i| (from..to).contains(&(*i as u32 % width)) && pixels[*i].red() < 128)
            .count()
    }

    #[test]
    fn text_stays_inside_its_box() {
        let mut fonts = Fonts::default();
        if fonts.system.db().is_empty() {
            // Sin tipografías instaladas no hay nada que dibujar.
            return;
        }
        for scale in [1.0, 1.25, 2.0] {
            let mut canvas = Canvas::new(200, 34, scale).unwrap();
            canvas.fill(0.0, 0.0, 200.0, 34.0, WHITE);
            let title = "Un título larguísimo que no entra ".repeat(100);
            canvas.text(&mut fonts, &title, 10.0, 0.0, 90.0, 34.0, BLACK);
            let at = |x: f64| (x * scale) as u32;
            assert!(dark(&canvas, at(10.0), at(100.0)) > 20, "escala {scale}");
            assert_eq!(dark(&canvas, at(100.0) + 1, at(200.0)), 0, "escala {scale}");
        }
    }

    #[test]
    fn odd_text_does_not_panic() {
        let mut fonts = Fonts::default();
        let mut canvas = Canvas::new(80, 20, 1.0).unwrap();
        for text in [
            "",
            "\n\n\r\t\0",
            "\u{202e}שלום العربية 漢字 👩‍👩‍👧",
            "a\u{0301}".repeat(500).as_str(),
        ] {
            canvas.text(&mut fonts, text, 5.0, 0.0, 70.0, 20.0, BLACK);
            canvas.text(&mut fonts, text, 5.0, 0.0, 0.5, 20.0, BLACK);
        }
    }

    #[test]
    fn impossible_sizes_are_rejected() {
        assert!(Canvas::new(0, 10, 1.0).is_none());
        assert!(Canvas::new(-5, 10, 1.0).is_none());
        assert!(Canvas::new(i32::MAX, i32::MAX, 4.0).is_none());
    }
}
