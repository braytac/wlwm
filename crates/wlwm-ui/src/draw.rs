//! Dibujo por CPU.
//!
//! Los píxeles van en el orden de `wl_shm` (`Argb8888`: azul, verde, rojo, opacidad), con el
//! color multiplicado por la opacidad. tiny-skia trabaja en otro orden, pero mezcla los tres
//! canales igual, así que alcanza con darle los colores con el rojo y el azul cambiados.

use std::{collections::HashMap, fmt, sync::Arc};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};
use tiny_skia::{
    FilterQuality, GradientStop, IntSize, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint,
    PremultipliedColorU8, Shader, SpreadMode, Stroke, Transform,
};
use wlwm_theme::{Color, Fill};

use crate::Rect;

/// Largo máximo de un texto, en caracteres. Puede venir de un cliente o de un archivo.
const MAX_TEXT: usize = 256;
/// Textos ya medidos que se guardan. Al llenarse se empieza de nuevo.
const MAX_SHAPED: usize = 512;

/// Tipografías cargadas y textos ya preparados.
pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    family: Option<String>,
    /// La negrita que tiene la familia: con una que no tiene se usaría otra tipografía.
    bold: Weight,
    size: f32,
    shaped: HashMap<Key, Shaped>,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    label: Label,
    width: u32,
    height: u32,
    scale: u32,
}

struct Shaped {
    buffer: Buffer,
    lines: usize,
    width: f32,
}

impl Fonts {
    /// Lee las tipografías del sistema. Tarda: conviene crearla una vez.
    pub fn new(theme: &wlwm_theme::Fonts) -> Self {
        let mut fonts = Self {
            system: FontSystem::new(),
            glyphs: SwashCache::new(),
            family: None,
            bold: Weight::BOLD,
            size: theme.size,
            shaped: HashMap::new(),
        };
        fonts.set_theme(theme);
        fonts
    }

    pub fn set_theme(&mut self, theme: &wlwm_theme::Fonts) {
        let installed = |name: &&String| {
            self.system
                .db()
                .faces()
                .any(|face| face.families.iter().any(|(family, _)| family == *name))
        };
        self.family = theme.family.iter().find(installed).cloned();
        let semibold = self.system.db().faces().any(|face| {
            let own = face
                .families
                .iter()
                .any(|(name, _)| Some(name) == self.family.as_ref());
            own && face.weight.0 == Weight::SEMIBOLD.0
        });
        self.bold = if semibold { Weight::SEMIBOLD } else { Weight::BOLD };
        self.size = theme.size;
        self.shaped = HashMap::new();
        self.glyphs = SwashCache::new();
    }

    /// Alto de un renglón con el tamaño de la skin.
    pub fn line_height(&self) -> f32 {
        line_height(self.size)
    }

    fn label_line(&self, label: &Label) -> f32 {
        line_height(label.size.map_or(self.size, f32::from))
    }

    /// Lo que ocupa `label` si dispone de `width`.
    pub fn measure(&mut self, label: &Label, width: f32) -> (f32, f32) {
        let line = self.label_line(label);
        let shaped = self.shape(label, width, line, 1.0);
        (shaped.width.ceil(), shaped.lines.max(1) as f32 * line)
    }

    /// Reparte `label` en renglones de `line` de alto.
    fn shape(&mut self, label: &Label, width: f32, line: f32, scale: f32) -> &mut Shaped {
        let key = Key {
            label: label.clone(),
            width: width.to_bits(),
            height: line.to_bits(),
            scale: scale.to_bits(),
        };
        if self.shaped.len() >= MAX_SHAPED && !self.shaped.contains_key(&key) {
            self.shaped.clear();
        }
        let Self {
            system,
            family,
            bold,
            size,
            shaped,
            ..
        } = self;
        shaped.entry(key).or_insert_with(|| {
            let text: String = label
                .text
                .chars()
                .take(MAX_TEXT)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let lines = label.lines.max(1);
            let line = (line * scale).max(1.0);
            let size = label.size.map_or(*size, f32::from);
            let mut buffer = Buffer::new(system, Metrics::new(size * scale, line));
            buffer.set_wrap(if lines == 1 { Wrap::None } else { Wrap::WordOrGlyph });
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines)));
            buffer.set_size(Some((width * scale).max(1.0)), Some(line * lines as f32));
            let family = family.as_deref().map_or(Family::SansSerif, Family::Name);
            let align = match label.align {
                Align::Start => None,
                Align::Center => Some(cosmic_text::Align::Center),
                Align::End => Some(cosmic_text::Align::Right),
            };
            let weight = if label.bold { *bold } else { Weight::NORMAL };
            let style = if label.italic {
                cosmic_text::Style::Italic
            } else {
                cosmic_text::Style::Normal
            };
            let attrs = Attrs::new().family(family).weight(weight).style(style);
            buffer.set_text(&text, &attrs, Shaping::Advanced, align);
            buffer.shape_until_scroll(system, false);
            let (mut count, mut widest) = (0, 0.0_f32);
            for run in buffer.layout_runs() {
                count += 1;
                widest = widest.max(run.line_w);
            }
            Shaped {
                buffer,
                lines: count,
                width: widest / scale,
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// Texto con su aspecto. Lo que no entra se corta con puntos suspensivos.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Label {
    pub text: String,
    pub color: Color,
    pub shadow: Option<Color>,
    pub align: Align,
    /// Renglones como máximo.
    pub lines: usize,
    /// `None`: el de la skin.
    pub size: Option<u16>,
    pub bold: bool,
    pub italic: bool,
}

fn line_height(size: f32) -> f32 {
    (size * 4.0 / 3.0).ceil()
}

impl Label {
    pub fn new(text: impl Into<String>, color: Color) -> Self {
        Self {
            text: text.into(),
            color,
            shadow: None,
            align: Align::Start,
            lines: 1,
            size: None,
            bold: false,
            italic: false,
        }
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }

    pub fn size(mut self, size: u16) -> Self {
        self.size = Some(size);
        self
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Sin sombra si el color es transparente.
    pub fn shadow(mut self, color: Color) -> Self {
        self.shadow = (color.a > 0).then_some(color);
        self
    }
}

/// Imagen lista para dibujar. Clonarla no copia los píxeles.
#[derive(Clone)]
pub struct Image(Arc<Pixmap>);

impl Image {
    /// `rgba` tiene cuatro bytes por píxel y está premultiplicado. `None` si no coincide con el
    /// tamaño.
    pub fn from_rgba(mut rgba: Vec<u8>, width: u32, height: u32) -> Option<Self> {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Pixmap::from_vec(rgba, IntSize::from_wh(width, height)?).map(|pixmap| Self(Arc::new(pixmap)))
    }

    pub fn size(&self) -> (u32, u32) {
        (self.0.width(), self.0.height())
    }

    /// Píxeles en el orden de `wl_shm`.
    pub fn data(&self) -> &[u8] {
        self.0.data()
    }

    /// La misma forma, toda de un color.
    pub fn tinted(&self, color: Color) -> Self {
        let mut pixmap = self.0.as_ref().clone();
        for pixel in pixmap.pixels_mut() {
            let alpha = (u32::from(pixel.alpha()) * u32::from(color.a) + 127) / 255;
            let channel = |value: u8| ((u32::from(value) * alpha + 127) / 255) as u8;
            let (r, g, b) = (channel(color.b), channel(color.g), channel(color.r));
            if let Some(tinted) = PremultipliedColorU8::from_rgba(r, g, b, alpha as u8) {
                *pixel = tinted;
            }
        }
        Self(Arc::new(pixmap))
    }
}

/// Dos imágenes son iguales si comparten los píxeles.
impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}x{})", self.0.width(), self.0.height())
    }
}

/// Zona en píxeles físicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Region {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn intersection(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        Self::new(x, y, right - x, bottom - y)
    }

    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Self::new(x, y, right - x, bottom - y)
    }
}

/// Lienzo en píxeles físicos que se usa con medidas lógicas. Puede ser una parte de la superficie.
pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
    /// Píxel de la superficie en el que empieza.
    origin: (i32, i32),
}

impl Canvas {
    /// `None` si el tamaño es cero o imposible.
    pub fn new(width: i32, height: i32, scale: f64) -> Option<Self> {
        let pixels = |value: i32| (f64::from(value) * scale).round() as i32;
        Self::part(Region::new(0, 0, pixels(width), pixels(height)), scale)
    }

    /// Lienzo que cubre solo `region`. Lo que se dibuja afuera se descarta.
    pub fn part(region: Region, scale: f64) -> Option<Self> {
        let size = |value: i32| u32::try_from(value).ok();
        Some(Self {
            pixmap: Pixmap::new(size(region.width)?, size(region.height)?)?,
            scale: scale as f32,
            origin: (region.x, region.y),
        })
    }

    pub fn size(&self) -> (i32, i32) {
        (self.pixmap.width() as i32, self.pixmap.height() as i32)
    }

    /// Píxeles en el orden de `wl_shm`.
    pub fn data(&self) -> &[u8] {
        self.pixmap.data()
    }

    pub fn fill(&mut self, rect: Rect, fill: impl Into<Fill>) {
        let left = self.x(rect.x);
        let top = self.y(rect.y);
        let (right, bottom) = (self.x(rect.x + rect.width), self.y(rect.y + rect.height));
        if let Some(rect) = tiny_skia::Rect::from_ltrb(left, top, right, bottom) {
            let paint = fill_paint(fill.into(), (top, bottom), false);
            self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    /// Contorno redondeado, en píxeles del lienzo.
    fn rounded(&self, rect: Rect, inset: f32, radius: f32) -> Option<tiny_skia::Path> {
        let inset = inset * self.scale;
        let left = self.x(rect.x) + inset;
        let top = self.y(rect.y) + inset;
        let right = self.x(rect.x + rect.width) - inset;
        let bottom = self.y(rect.y + rect.height) - inset;
        tiny_skia::Rect::from_ltrb(left, top, right, bottom)?;
        let limit = (right - left).min(bottom - top) / 2.0;
        let radius = (radius * self.scale - inset).clamp(0.0, limit);
        // Distancia de los puntos de control que aproximan un cuarto de círculo.
        let near = radius * (1.0 - 0.552_284_8);
        let mut path = PathBuilder::new();
        path.move_to(left + radius, top);
        path.line_to(right - radius, top);
        path.cubic_to(right - near, top, right, top + near, right, top + radius);
        path.line_to(right, bottom - radius);
        path.cubic_to(right, bottom - near, right - near, bottom, right - radius, bottom);
        path.line_to(left + radius, bottom);
        path.cubic_to(left + near, bottom, left, bottom - near, left, bottom - radius);
        path.line_to(left, top + radius);
        path.cubic_to(left, top + near, left + near, top, left + radius, top);
        path.close();
        path.finish()
    }

    pub fn fill_rounded(&mut self, rect: Rect, radius: f32, fill: impl Into<Fill>) {
        if radius <= 0.0 {
            return self.fill(rect, fill);
        }
        if let Some(path) = self.rounded(rect, 0.0, radius) {
            let edges = (self.y(rect.y), self.y(rect.y + rect.height));
            let paint = fill_paint(fill.into(), edges, true);
            let rule = tiny_skia::FillRule::Winding;
            self.pixmap
                .fill_path(&path, &paint, rule, Transform::identity(), None);
        }
    }

    pub fn outline_rounded(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        if radius <= 0.0 {
            return self.outline(rect, width, color);
        }
        if let Some(path) = self.rounded(rect, width / 2.0, radius) {
            let stroke = Stroke {
                width: width * self.scale,
                ..Stroke::default()
            };
            let paint = paint(color, true);
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    /// Borra lo que queda fuera de `rect` con las esquinas redondeadas. Las esquinas que caen fuera
    /// del lienzo no cuestan nada.
    pub fn cut_corners(&mut self, rect: Rect, radius: f32) {
        let side = radius.ceil();
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        let near = |start: f32, end: f32, size: u32| end > 0.0 && start < size as f32;
        let columns = [rect.x, rect.x + rect.width - side]
            .into_iter()
            .any(|x| near(self.x(x), self.x(x + side), width));
        let rows = [rect.y, rect.y + rect.height - side]
            .into_iter()
            .any(|y| near(self.y(y), self.y(y + side), height));
        if !columns || !rows {
            return;
        }
        if let Some(inside) = self.rounded(rect, 0.0, radius)
            && let Some(mut mask) = tiny_skia::Mask::new(width, height)
        {
            let rule = tiny_skia::FillRule::Winding;
            mask.fill_path(&inside, rule, true, Transform::identity());
            self.pixmap.apply_mask(&mask);
        }
    }

    /// Borde de `width` por dentro de `rect`.
    pub fn outline(&mut self, rect: Rect, width: f32, color: Color) {
        let Rect { x, y, .. } = rect;
        let inner = rect.height - 2.0 * width;
        self.fill(Rect::new(x, y, rect.width, width), color);
        self.fill(Rect::new(x, y + rect.height - width, rect.width, width), color);
        self.fill(Rect::new(x, y + width, width, inner), color);
        self.fill(Rect::new(x + rect.width - width, y + width, width, inner), color);
    }

    /// Líneas entre pares de puntos.
    pub fn lines(&mut self, lines: &[[f32; 4]], width: f32, color: Color) {
        let mut path = PathBuilder::new();
        // Al medio del píxel, para que las líneas rectas salgan nítidas.
        for [x1, y1, x2, y2] in lines {
            path.move_to(self.x(*x1) + 0.5, self.y(*y1) + 0.5);
            path.line_to(self.x(*x2) + 0.5, self.y(*y2) + 0.5);
        }
        let Some(path) = path.finish() else {
            return;
        };
        let stroke = Stroke {
            width: (self.scale * width).round().max(1.0),
            line_cap: tiny_skia::LineCap::Square,
            ..Stroke::default()
        };
        let paint = paint(color, true);
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    /// Dibuja `image` estirada a `rect`.
    pub fn image(&mut self, rect: Rect, image: &Image) {
        let (left, top) = (self.x(rect.x), self.y(rect.y));
        let (width, height) = image.size();
        let x = (rect.width * self.scale).round() / width as f32;
        let y = (rect.height * self.scale).round() / height as f32;
        let paint = PixmapPaint {
            quality: if x == 1.0 && y == 1.0 {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            ..PixmapPaint::default()
        };
        let transform = Transform::from_row(x, 0.0, 0.0, y, left, top);
        self.pixmap
            .draw_pixmap(0, 0, image.0.as_ref().as_ref(), &paint, transform, None);
    }

    /// Copia `part`, que cubre otra zona de la misma superficie, encima de lo dibujado.
    pub(crate) fn overlay(&mut self, part: &Self) {
        let (x, y) = (part.origin.0 - self.origin.0, part.origin.1 - self.origin.1);
        self.pixmap.draw_pixmap(
            x,
            y,
            part.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    /// Texto que empieza arriba en `rect`, o centrado en vertical si es de un solo renglón.
    pub fn text(&mut self, fonts: &mut Fonts, rect: Rect, label: &Label) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let line = if label.lines <= 1 {
            rect.height
        } else {
            fonts.label_line(label)
        };
        fonts.shape(label, rect.width, line, self.scale);
        if let Some(shadow) = label.shadow {
            let step = self.scale.round().max(1.0) as i32;
            for (x, y) in [(0, step), (step, step)] {
                self.glyphs(fonts, rect, line, label, shadow, (x, y));
            }
        }
        self.glyphs(fonts, rect, line, label, label.color, (0, 0));
    }

    fn glyphs(
        &mut self,
        fonts: &mut Fonts,
        rect: Rect,
        line: f32,
        label: &Label,
        color: Color,
        offset: (i32, i32),
    ) {
        let (left, top) = (self.x(rect.x) as i32, self.y(rect.y) as i32);
        let (columns, rows) = self.size();
        let limit = left + (rect.width * self.scale) as i32 + offset.0;
        let scale = self.scale;
        let pixels = self.pixmap.pixels_mut();
        fonts.shape(label, rect.width, line, scale);
        let key = Key {
            label: label.clone(),
            width: rect.width.to_bits(),
            height: line.to_bits(),
            scale: scale.to_bits(),
        };
        let Some(shaped) = fonts.shaped.get_mut(&key) else {
            return;
        };
        // El dibujante de letras no usa la transparencia: solo informa la cobertura.
        let opacity = color.a;
        let color = TextColor::rgb(color.b, color.g, color.r);
        for run in shaped.buffer.layout_runs() {
            // cosmic-text deja al principio de un renglón el espacio donde cortó.
            let first = run.glyphs.first();
            let space = first.filter(|glyph| run.text.get(glyph.start..glyph.end) == Some(" "));
            let shift = match label.align {
                Align::Start => space.map_or(0.0, |glyph| glyph.w),
                Align::Center => space.map_or(0.0, |glyph| glyph.w / 2.0),
                Align::End => 0.0,
            };
            for glyph in run.glyphs {
                let glyph = glyph.physical((-shift, run.line_y), 1.0);
                let key = glyph.cache_key;
                fonts
                    .glyphs
                    .with_pixels(&mut fonts.system, key, color, |x, y, color| {
                        let x = x + glyph.x + left + offset.0;
                        let y = y + glyph.y + top + offset.1;
                        if x >= left.max(0) && x < columns.min(limit) && y >= 0 && y < rows {
                            blend(&mut pixels[(y * columns + x) as usize], color, opacity);
                        }
                    });
            }
        }
    }

    /// Columna del lienzo, al píxel entero más cercano.
    fn x(&self, value: f32) -> f32 {
        (value * self.scale).round() - self.origin.0 as f32
    }

    fn y(&self, value: f32) -> f32 {
        (value * self.scale).round() - self.origin.1 as f32
    }
}

fn paint(color: Color, anti_alias: bool) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias,
        ..Paint::default()
    };
    paint.set_color_rgba8(color.b, color.g, color.r, color.a);
    paint
}

/// Pinta con un color, o con un degradado entre las alturas `edges`.
fn fill_paint(fill: Fill, (top, bottom): (f32, f32), anti_alias: bool) -> Paint<'static> {
    let gradient = match fill {
        Fill::Solid(color) => return paint(color, anti_alias),
        Fill::Gradient(gradient) => gradient,
    };
    // El primer color se ve entero en la primera fila de píxeles y el último, en la última.
    let start = tiny_skia::Point::from_xy(0.0, top + 0.5);
    let end = tiny_skia::Point::from_xy(0.0, (bottom - 0.5).max(top + 1.0));
    let stops = gradient
        .stops()
        .map(|(at, c)| GradientStop::new(at, tiny_skia::Color::from_rgba8(c.b, c.g, c.r, c.a)))
        .collect();
    let shader = LinearGradient::new(start, end, stops, SpreadMode::Pad, Transform::identity());
    Paint {
        anti_alias,
        shader: shader.unwrap_or(Shader::SolidColor(tiny_skia::Color::TRANSPARENT)),
        ..Paint::default()
    }
}

fn blend(pixel: &mut PremultipliedColorU8, color: TextColor, opacity: u8) {
    let alpha = (u32::from(color.a()) * u32::from(opacity) + 127) / 255;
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

    const BLACK: Color = Color::rgb(0, 0, 0);
    const WHITE: Color = Color::rgb(255, 255, 255);

    fn fonts() -> Option<Fonts> {
        let theme = wlwm_theme::Skin::builtin(wlwm_theme::Mode::Light).fonts;
        let fonts = Fonts::new(&theme);
        // Sin tipografías instaladas no hay nada que dibujar.
        (!fonts.system.db().is_empty()).then_some(fonts)
    }

    fn dark(canvas: &Canvas, from: u32, to: u32) -> usize {
        let width = canvas.pixmap.width();
        let pixels = canvas.pixmap.pixels();
        (0..pixels.len())
            .filter(|i| (from..to).contains(&(*i as u32 % width)) && pixels[*i].red() < 128)
            .count()
    }

    #[test]
    fn text_stays_inside_its_box() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        for scale in [1.0, 1.25, 2.0] {
            let mut canvas = Canvas::new(200, 34, scale).unwrap();
            canvas.fill(Rect::new(0.0, 0.0, 200.0, 34.0), WHITE);
            let label = Label::new("Un título larguísimo que no entra ".repeat(100), BLACK);
            canvas.text(&mut fonts, Rect::new(10.0, 0.0, 90.0, 34.0), &label);
            let at = |x: f64| (x * scale) as u32;
            assert!(dark(&canvas, at(10.0), at(100.0)) > 20, "escala {scale}");
            assert_eq!(dark(&canvas, at(100.0) + 1, at(200.0)), 0, "escala {scale}");
        }
    }

    #[test]
    fn text_can_be_translucent() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let mut darkest = |a: u8| {
            let mut canvas = Canvas::new(60, 34, 1.0).unwrap();
            canvas.fill(Rect::new(0.0, 0.0, 60.0, 34.0), WHITE);
            let label = Label::new("lllll", Color { a, ..BLACK });
            canvas.text(&mut fonts, Rect::new(0.0, 0.0, 60.0, 34.0), &label);
            canvas
                .pixmap
                .pixels()
                .iter()
                .map(|pixel| pixel.red())
                .min()
                .unwrap()
        };
        assert_eq!(darkest(0), 255);
        assert!(darkest(255) < 100);
        assert!((100..250).contains(&darkest(100)));
    }

    #[test]
    fn odd_text_does_not_panic() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let mut canvas = Canvas::new(80, 40, 1.0).unwrap();
        for text in [
            "",
            "\n\n\r\t\0",
            "\u{202e}שלום العربية 漢字 👩‍👩‍👧",
            "a\u{0301}".repeat(500).as_str(),
        ] {
            for lines in [0, 1, 3] {
                let label = Label {
                    lines,
                    align: Align::Center,
                    shadow: Some(BLACK),
                    ..Label::new(text, WHITE)
                };
                canvas.text(&mut fonts, Rect::new(5.0, 0.0, 70.0, 20.0), &label);
                canvas.text(&mut fonts, Rect::new(5.0, 0.0, 0.5, 20.0), &label);
                fonts.measure(&label, 0.0);
            }
        }
    }

    #[test]
    fn long_labels_take_the_allowed_lines() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let line = fonts.line_height();
        let mut label = Label::new("Una carpeta con un nombre bastante largo", BLACK);
        assert_eq!(fonts.measure(&label, 70.0).1, line);
        label.lines = 2;
        let (width, height) = fonts.measure(&label, 70.0);
        assert_eq!(height, 2.0 * line);
        assert!(width > 20.0 && width <= 70.0, "{width}");
        label.text = "Corta".into();
        assert_eq!(fonts.measure(&label, 70.0).1, line);
    }

    #[test]
    fn a_part_matches_the_whole() {
        let Some(mut fonts) = fonts() else {
            return;
        };
        let photo = Image::from_rgba(vec![200; 10 * 10 * 4], 10, 10).unwrap();
        let mut draw = |canvas: &mut Canvas| {
            canvas.fill(Rect::new(3.0, 2.0, 60.0, 30.0), WHITE);
            canvas.outline(Rect::new(3.0, 2.0, 60.0, 30.0), 1.0, BLACK);
            canvas.image(Rect::new(30.0, 4.0, 10.0, 10.0), &photo);
            canvas.text(
                &mut fonts,
                Rect::new(8.0, 2.0, 50.0, 30.0),
                &Label::new("Ágil", BLACK),
            );
        };
        for scale in [1.0, 1.5] {
            let mut whole = Canvas::new(80, 40, scale).unwrap();
            draw(&mut whole);
            let region = Region::new(11, 7, 30, 21);
            let mut part = Canvas::part(region, scale).unwrap();
            draw(&mut part);
            for y in 0..region.height {
                for x in 0..region.width {
                    let (a, b) = (
                        part.pixmap.pixel(x as u32, y as u32),
                        whole.pixmap.pixel((x + region.x) as u32, (y + region.y) as u32),
                    );
                    assert_eq!(a, b, "escala {scale}, píxel {x},{y}");
                }
            }
        }
    }

    #[test]
    fn colors_use_the_order_of_wl_shm() {
        let mut canvas = Canvas::new(1, 1, 1.0).unwrap();
        canvas.fill(Rect::new(0.0, 0.0, 1.0, 1.0), Color::rgb(1, 2, 3));
        assert_eq!(canvas.data(), [3, 2, 1, 255]);
        let image = Image::from_rgba(vec![1, 2, 3, 255], 1, 1).unwrap();
        assert_eq!(image.data(), [3, 2, 1, 255]);
        assert!(Image::from_rgba(vec![0; 3], 1, 1).is_none());
    }

    #[test]
    fn impossible_sizes_are_rejected() {
        assert!(Canvas::new(0, 10, 1.0).is_none());
        assert!(Canvas::new(-5, 10, 1.0).is_none());
        assert!(Canvas::new(i32::MAX, i32::MAX, 4.0).is_none());
    }
}
