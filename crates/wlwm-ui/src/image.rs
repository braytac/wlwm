//! Lectura de imágenes. Tarda y puede fallar: va en un hilo aparte del que dibuja.

use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageReader, imageops::FilterType};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{ImageHrefResolver, ImageKind, Options, Resolvers, Tree},
};

use crate::Image;

/// Tamaño máximo de un archivo de imagen.
const MAX_BYTES: u64 = 128 << 20;
/// El fondo de pantalla de wlwm.
const WALLPAPER: &[u8] = include_bytes!("../assets/wallpaper.svg");
/// Lado máximo de una imagen, en píxeles.
const MAX_SIDE: u32 = 16_384;
/// Memoria máxima al decodificar.
const MAX_ALLOC: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no se pudo leer {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("no se pudo interpretar la imagen: {0}")]
    Decode(String),
}

/// Cómo se acomoda una imagen que no tiene la forma pedida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Cubre todo y recorta lo que sobra.
    Fill,
    /// Entra completa y deja transparente lo que falta.
    Contain,
    /// Se estira a la forma pedida.
    Stretch,
    /// Tamaño original, centrada.
    Center,
}

/// Lee `path` y la acomoda en `width` por `height` píxeles.
pub fn load(path: &Path, width: u32, height: u32, fit: Fit) -> Result<Image, Error> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    // Abrir una tubería se quedaría esperando: se mira antes.
    if !fs::metadata(path).map_err(read)?.is_file() {
        return Err(read(io::Error::other("no es un archivo")));
    }
    let file = fs::File::open(path).map_err(read)?;
    if !file.metadata().map_err(read)?.is_file() {
        return Err(read(io::Error::other("no es un archivo")));
    }
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data).map_err(read)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(read(io::Error::other("el archivo es demasiado grande")));
    }
    decode(&data, width, height, fit)
}

/// Como [`load`], con el contenido ya leído. Acepta PNG, JPEG, WebP y SVG.
pub fn decode(data: &[u8], width: u32, height: u32, fit: Fit) -> Result<Image, Error> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::Decode(format!("tamaño imposible: {width}x{height}")));
    }
    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|error| Error::Decode(error.to_string()))?;
    if reader.format().is_some() {
        raster(reader, width, height, fit)
    } else {
        svg(data, width, height, fit)
    }
}

/// Fondo de pantalla de `path`. Si está vacía o no se puede usar, el de wlwm; de por qué no se pudo
/// se entera `failed`.
pub fn wallpaper(
    path: &Path,
    (width, height): (u32, u32),
    fit: Fit,
    failed: impl Fn(Error),
) -> Option<Image> {
    if !path.as_os_str().is_empty() {
        match load(path, width, height, fit) {
            Ok(image) => return Some(image),
            Err(error) => failed(error),
        }
    }
    decode(WALLPAPER, width, height, Fit::Fill).map_err(failed).ok()
}

/// Imagen de píxeles RGBA sueltos, achicada si un lado pasa de `most`.
pub fn from_pixels(rgba: Vec<u8>, width: u32, height: u32, most: u32) -> Option<Image> {
    let mut pixels = image::RgbaImage::from_raw(width, height, rgba)?;
    premultiply(&mut pixels);
    let longest = width.max(height);
    if longest > most {
        let side = |side: u32| (u64::from(side) * u64::from(most) / u64::from(longest)).max(1) as u32;
        pixels = image::imageops::thumbnail(&pixels, side(width), side(height));
    }
    let (width, height) = pixels.dimensions();
    Image::from_rgba(pixels.into_raw(), width, height)
}

/// Escala en cada sentido y desplazamiento para acomodar `size` en `target`.
fn placement(size: (f32, f32), target: (u32, u32), fit: Fit) -> (f32, f32, f32, f32) {
    let target = (target.0 as f32, target.1 as f32);
    let (x, y) = (target.0 / size.0, target.1 / size.1);
    let (x, y) = match fit {
        Fit::Fill => (x.max(y), x.max(y)),
        Fit::Contain => (x.min(y), x.min(y)),
        Fit::Stretch => (x, y),
        Fit::Center => (1.0, 1.0),
    };
    let (left, top) = ((target.0 - size.0 * x) / 2.0, (target.1 - size.1 * y) / 2.0);
    (x, y, left, top)
}

fn svg(data: &[u8], width: u32, height: u32, fit: Fit) -> Result<Image, Error> {
    // Un SVG no puede traer otros archivos. Sí imágenes adentro: así son muchos íconos.
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(|mime, data, _, _| match mime {
                "image/png" => Some(ImageKind::PNG(data)),
                "image/jpg" | "image/jpeg" => Some(ImageKind::JPEG(data)),
                _ => None,
            }),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = Tree::from_data(data, &Options::default(), &resolvers)
        .map_err(|error| Error::Decode(error.to_string()))?;
    let size = tree.size();
    let (x, y, left, top) = placement((size.width(), size.height()), (width, height), fit);
    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| Error::Decode("falta memoria".into()))?;
    resvg::render(
        &tree,
        Transform::from_row(x, 0.0, 0.0, y, left, top),
        &mut pixmap.as_mut(),
    );
    Image::from_rgba(pixmap.take(), width, height).ok_or_else(|| Error::Decode("tamaño imposible".into()))
}

fn raster(mut reader: ImageReader<Cursor<&[u8]>>, width: u32, height: u32, fit: Fit) -> Result<Image, Error> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let source = reader
        .decode()
        .map_err(|error| Error::Decode(error.to_string()))?;

    let size = (source.width() as f32, source.height() as f32);
    let (x, y, left, top) = placement(size, (width, height), fit);
    // Se recorta antes de escalar, para no agrandar lo que no se va a ver.
    let crop = |position: f32, scale: f32, size: u32| {
        let skip = (-position / scale).max(0.0).round() as u32;
        (skip.min(size - 1), size.saturating_sub(2 * skip).max(1))
    };
    let (crop_x, crop_width) = crop(left, x, source.width());
    let (crop_y, crop_height) = crop(top, y, source.height());
    let visible = |size: u32, scale: f32, limit: u32| ((size as f32 * scale).round() as u32).clamp(1, limit);
    let (new_width, new_height) = (visible(crop_width, x, width), visible(crop_height, y, height));

    let mut pixels = source
        .crop_imm(crop_x, crop_y, crop_width, crop_height)
        .to_rgba8();
    drop(source);
    premultiply(&mut pixels);
    let scaled = if (new_width, new_height) == (crop_width, crop_height) {
        pixels
    } else {
        DynamicImage::from(pixels)
            .resize_exact(new_width, new_height, FilterType::Triangle)
            .to_rgba8()
    };
    let data = if (new_width, new_height) == (width, height) {
        scaled.into_raw()
    } else {
        let mut canvas = image::RgbaImage::new(width, height);
        let (x, y) = ((width - new_width) / 2, (height - new_height) / 2);
        image::imageops::replace(&mut canvas, &scaled, x.into(), y.into());
        canvas.into_raw()
    };
    Image::from_rgba(data, width, height).ok_or_else(|| Error::Decode("tamaño imposible".into()))
}

fn premultiply(pixels: &mut image::RgbaImage) {
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * alpha + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_wallpaper() {
        let failures = std::cell::Cell::new(0);
        let image = wallpaper(Path::new("/no/existe"), (64, 36), Fit::Fill, |_| failures.set(1));
        assert_eq!((image.unwrap().size(), failures.get()), ((64, 36), 1));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, _| {
            image::Rgba(if x < width / 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 128]
            })
        });
        let mut data = Cursor::new(Vec::new());
        image.write_to(&mut data, image::ImageFormat::Png).unwrap();
        data.into_inner()
    }

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.size().0 + x) * 4) as usize;
        image.data()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn fits() {
        let data = png(40, 20);
        let load = |fit| decode(&data, 30, 30, fit).unwrap();
        // Mitad izquierda roja, mitad derecha azul a media opacidad.
        assert_eq!(pixel(&load(Fit::Fill), 0, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&load(Fit::Fill), 29, 29), [128, 0, 0, 128]);
        assert_eq!(pixel(&load(Fit::Contain), 2, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(&load(Fit::Contain), 2, 15), [0, 0, 255, 255]);
        assert_eq!(pixel(&load(Fit::Stretch), 0, 0), [0, 0, 255, 255]);
        assert_eq!(pixel(&load(Fit::Center), 0, 4), [0, 0, 0, 0]);
        assert_eq!(pixel(&load(Fit::Center), 0, 6), [0, 0, 255, 255]);
    }

    #[test]
    fn svg_is_drawn_at_the_requested_size() {
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 1"><rect width="1" height="1" fill="red"/></svg>"#;
        let image = decode(text.as_bytes(), 100, 50, Fit::Contain).unwrap();
        assert_eq!(pixel(&image, 48, 25), [0, 0, 255, 255]);
        assert_eq!(pixel(&image, 51, 25), [0, 0, 0, 0]);
    }

    #[test]
    fn svg_shows_the_images_inside_but_not_other_files() {
        // Un PNG de un píxel rojo.
        const DOT: &str =
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        fs::write(&file, png(2, 2)).unwrap();
        let draw = |href: &str| {
            let text = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 8 8"><image width="8" height="8" xlink:href="{href}"/></svg>"#
            );
            pixel(&decode(text.as_bytes(), 8, 8, Fit::Contain).unwrap(), 4, 4)
        };
        assert_eq!(draw(&format!("data:image/png;base64,{DOT}")), [0, 0, 255, 255]);
        assert_eq!(draw(&file.to_string_lossy()), [0, 0, 0, 0]);
    }

    #[test]
    fn bad_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            load(dir.path(), 8, 8, Fit::Fill),
            Err(Error::Read { .. })
        ));
        assert!(load(&dir.path().join("no-existe.png"), 8, 8, Fit::Fill).is_err());
        let mut cut = png(40, 20);
        cut.truncate(60);
        for data in [&b""[..], b"hola", b"<svg", &cut] {
            assert!(matches!(decode(data, 8, 8, Fit::Fill), Err(Error::Decode(_))));
        }
        assert!(decode(&png(4, 4), 0, 8, Fit::Fill).is_err());
        assert!(decode(&png(4, 4), 1 << 20, 8, Fit::Fill).is_err());
        // Formas extremas.
        assert!(decode(&png(3000, 1), 8, 8, Fit::Fill).is_ok());
        assert!(decode(&png(3000, 1), 8, 8, Fit::Contain).is_ok());
    }
}
