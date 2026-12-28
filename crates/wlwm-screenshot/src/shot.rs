//! Lo capturado: unir monitores, recortar y guardar.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use wlwm_ui::{Image, Rect};

/// Un monitor, o lo que se ve en él.
#[derive(Debug, Clone, Default)]
pub struct Shot {
    /// Cuatro bytes por píxel, en el orden de `wl_shm`: azul, verde, rojo y uno sin uso.
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Imagen lista para guardar, de tres bytes por píxel.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Shot {
    /// La misma imagen, para mostrarla.
    pub fn image(&self) -> Option<Image> {
        let rgba = self.pixels.as_chunks::<4>().0;
        let rgba = rgba.iter().flat_map(|[b, g, r, _]| [*r, *g, *b, 255]);
        Image::from_rgba(rgba.collect(), self.width, self.height)
    }

    fn pixel(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        let at = (y * self.width as usize + x) * 4;
        match self.pixels.get(at..at + 3)? {
            [b, g, r] => Some([*r, *g, *b]),
            _ => None,
        }
    }
}

/// Une lo que se ve en `area`, en píxeles lógicos. Usa la escala más alta de sus monitores.
///
/// Donde no hay ningún monitor queda negro. `None` si no hay nada que mostrar.
pub fn compose(shots: &[(Rect, &Shot)], area: Rect) -> Option<Picture> {
    let scale_of = |(place, shot): &(Rect, &Shot)| shot.width as f32 / place.width;
    let shots: Vec<_> = shots.iter().filter(|(place, _)| place.overlaps(area)).collect();
    let scale = shots.iter().map(|shot| scale_of(shot)).fold(0.0, f32::max);
    let left = (area.x * scale).round();
    let top = (area.y * scale).round();
    let width = ((area.x + area.width) * scale).round() - left;
    let height = ((area.y + area.height) * scale).round() - top;
    if !(1.0..=65_535.0).contains(&width) || !(1.0..=65_535.0).contains(&height) {
        return None;
    }
    let (width, height) = (width as usize, height as usize);
    let mut pixels = vec![0; width * height * 3];
    for shot in shots {
        let ratio = scale_of(shot) / scale;
        let (place, shot) = shot;
        // Primer píxel del monitor, contado desde el borde de la zona.
        let start = ((place.x * scale).round() - left, (place.y * scale).round() - top);
        let source = |at: usize, start: f32| {
            let at = (at as f32 + 0.5 - start) * ratio;
            (at >= 0.0).then_some(at as usize)
        };
        for (y, row) in pixels.chunks_exact_mut(width * 3).enumerate() {
            let Some(from_y) = source(y, start.1).filter(|y| *y < shot.height as usize) else {
                continue;
            };
            for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let from_x = source(x, start.0).filter(|x| *x < shot.width as usize);
                if let Some(color) = from_x.and_then(|x| shot.pixel(x, from_y)) {
                    *pixel = color;
                }
            }
        }
    }
    Some(Picture {
        pixels,
        width: width as u32,
        height: height as u32,
    })
}

impl Picture {
    pub fn png(&self) -> image::ImageResult<Vec<u8>> {
        let mut data = Vec::new();
        PngEncoder::new(&mut data).write_image(
            &self.pixels,
            self.width,
            self.height,
            ExtendedColorType::Rgb8,
        )?;
        Ok(data)
    }
}

/// Guarda `data` en `folder` sin pisar ningún archivo.
pub fn save(folder: &Path, name: &str, data: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    for copy in 1..1000 {
        let path = folder.join(match copy {
            1 => format!("{name}.png"),
            _ => format!("{name} ({copy}).png"),
        });
        let mut file = match File::create_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        if let Err(error) = file.write_all(data) {
            // Un archivo a medias no sirve.
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(width: u32, height: u32, blue: u8) -> Shot {
        let pixels = (0..width * height).flat_map(|i| [blue, i as u8, 0, 0]).collect();
        Shot {
            pixels,
            width,
            height,
        }
    }

    #[test]
    fn a_whole_monitor_is_copied_as_is() {
        let shot = shot(4, 2, 9);
        let place = Rect::new(100.0, 50.0, 4.0, 2.0);
        let picture = compose(&[(place, &shot)], place).unwrap();
        let expected: Vec<u8> = (0..8).flat_map(|i| [0, i, 9]).collect();
        assert_eq!((picture.width, picture.height), (4, 2));
        assert_eq!(picture.pixels, expected);
    }

    #[test]
    fn a_region_across_monitors_joins_both_at_the_highest_scale() {
        let (left, right) = (shot(4, 4, 1), shot(8, 8, 2));
        let shots = [
            (Rect::new(0.0, 0.0, 4.0, 4.0), &left),
            (Rect::new(4.0, 0.0, 4.0, 4.0), &right),
        ];
        let picture = compose(&shots, Rect::new(3.0, 1.0, 2.0, 1.0)).unwrap();
        assert_eq!((picture.width, picture.height), (4, 2));
        let blues: Vec<u8> = picture.pixels.iter().skip(2).step_by(3).copied().collect();
        assert_eq!(blues, [1, 1, 2, 2, 1, 1, 2, 2]);
        // Píxel (3, 1) del primero; fila 2 desde el borde izquierdo del segundo.
        assert_eq!(picture.pixels[1], 7);
        assert_eq!(picture.pixels[7], 16);
    }

    #[test]
    fn nothing_to_see_is_not_a_picture() {
        let shot = shot(4, 4, 1);
        let place = Rect::new(0.0, 0.0, 4.0, 4.0);
        assert_eq!(compose(&[(place, &shot)], Rect::new(9.0, 9.0, 2.0, 2.0)), None);
        assert_eq!(compose(&[(place, &shot)], Rect::new(1.0, 1.0, 0.0, 2.0)), None);
        assert_eq!(compose(&[], place), None);
    }

    #[test]
    fn saving_never_overwrites() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("nueva");
        let first = save(&folder, "a", b"1").unwrap();
        let second = save(&folder, "a", b"2").unwrap();
        assert_eq!(second, folder.join("a (2).png"));
        assert_eq!(fs::read(first).unwrap(), b"1");
    }

    #[test]
    fn the_png_can_be_read_back() {
        let shot = shot(3, 2, 200);
        let place = Rect::new(0.0, 0.0, 3.0, 2.0);
        let picture = compose(&[(place, &shot)], place).unwrap();
        let read = image::load_from_memory(&picture.png().unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(read.into_raw(), picture.pixels);
    }
}
