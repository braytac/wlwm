//! Geometría de los monitores: tamaños, y que al moverlos queden siempre pegados.

use wlwm_config::Mode;
use wlwm_ipc::{Output, OutputSettings};

/// Un monitor en el escritorio, en píxeles lógicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    fn overlaps(self, other: Self) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    /// Comparten un borde, así que el puntero puede pasar.
    fn touches(self, other: Self) -> bool {
        let beside = self.x == other.right() || other.x == self.right();
        let above = self.y == other.bottom() || other.y == self.bottom();
        (beside && self.y < other.bottom() && other.y < self.bottom())
            || (above && self.x < other.right() && other.x < self.right())
    }

    fn fits(self, placed: &[Self]) -> bool {
        placed.iter().any(|other| self.touches(*other)) && !placed.iter().any(|other| self.overlaps(*other))
    }

    fn distance(self, x: i32, y: i32) -> i64 {
        let (across, down) = (i64::from(self.x - x), i64::from(self.y - y));
        across * across + down * down
    }
}

pub fn mode(text: Option<&str>) -> Option<Mode> {
    text?.parse().ok()
}

/// Tamaño lógico con los ajustes de `settings`.
fn size(settings: &OutputSettings, output: &Output) -> (i32, i32) {
    let mode = mode(settings.mode.as_deref()).or_else(|| mode(output.modes.first().map(String::as_str)));
    let Some(mode) = mode else {
        return (output.size.0.max(1), output.size.1.max(1));
    };
    let logical = |pixels: u16| ((f64::from(pixels) / settings.scale).round() as i32).max(1);
    let (mut width, mut height) = (logical(mode.width), logical(mode.height));
    if matches!(settings.rotation, 90 | 270) {
        (width, height) = (height, width);
    }
    (width, height)
}

/// Dónde está cada monitor. Los que no tienen lugar van a la derecha.
pub fn areas(settings: &[OutputSettings], outputs: &[Output]) -> Vec<Area> {
    let mut right = 0;
    settings
        .iter()
        .zip(outputs)
        .map(|(settings, output)| {
            let (width, height) = size(settings, output);
            let [x, y] = settings
                .position
                .filter(|_| settings.enabled)
                .unwrap_or([right, 0]);
            let area = Area { x, y, width, height };
            right = right.max(area.right());
            area
        })
        .collect()
}

/// El lugar libre más cercano a `area` que toca a los demás. Cerca de una alineación, se alinea.
fn settle(area: Area, placed: &[Area]) -> Area {
    let snap = |at: i32, size: i32, from: i32, length: i32| {
        // El borde de adelante, el centro o el de atrás.
        let lines = [from, from + (length - size) / 2, from + length - size];
        let near = lines.into_iter().min_by_key(|line| (line - at).abs());
        let near = near.filter(|line| (line - at).abs() <= length / 10);
        near.unwrap_or_else(|| at.clamp(from - size + 1, from + length - 1))
    };
    let mut best: Option<Area> = None;
    for other in placed {
        let y = snap(area.y, area.height, other.y, other.height);
        let x = snap(area.x, area.width, other.x, other.width);
        let options = [
            (other.x - area.width, y),
            (other.right(), y),
            (x, other.y - area.height),
            (x, other.bottom()),
        ];
        for (x, y) in options {
            let option = Area { x, y, ..area };
            let closer =
                best.is_none_or(|best| option.distance(area.x, area.y) < best.distance(area.x, area.y));
            if closer && option.fits(placed) {
                best = Some(option);
            }
        }
    }
    best.unwrap_or_else(|| {
        // Siempre hay lugar a la derecha de todo, a la altura del que llega más lejos.
        let last = placed.iter().max_by_key(|other| other.right());
        last.map_or(area, |last| Area {
            x: last.right(),
            y: last.y,
            ..area
        })
    })
}

/// Acomoda los monitores sin huecos ni superposiciones. El que se movió se adapta a los demás.
pub fn tidy(areas: &mut [Area], moved: Option<usize>) {
    let mut pending: Vec<usize> = (0..areas.len()).filter(|index| Some(*index) != moved).collect();
    if pending.is_empty() {
        pending.extend(moved);
    }
    let mut placed: Vec<Area> = Vec::new();
    if !pending.is_empty() {
        placed.push(areas[pending.remove(0)]);
    }
    while !pending.is_empty() {
        let ready = pending.iter().position(|index| areas[*index].fits(&placed));
        let index = pending.remove(ready.unwrap_or_default());
        if ready.is_none() {
            areas[index] = settle(areas[index], &placed);
        }
        placed.push(areas[index]);
    }
    if let Some(moved) = moved.filter(|_| areas.len() > 1) {
        areas[moved] = settle(areas[moved], &placed);
    }
    // El escritorio empieza en el origen.
    let left = areas.iter().map(|area| area.x).min().unwrap_or_default();
    let top = areas.iter().map(|area| area.y).min().unwrap_or_default();
    for area in areas {
        area.x -= left;
        area.y -= top;
    }
}

/// Resoluciones distintas, de mayor a menor.
pub fn resolutions(output: &Output) -> Vec<(u16, u16)> {
    let modes = output.modes.iter().filter_map(|text| mode(Some(text)));
    let mut found: Vec<(u16, u16)> = modes.map(|mode| (mode.width, mode.height)).collect();
    found.sort_by_key(|(width, height)| std::cmp::Reverse((u32::from(*width) * u32::from(*height), *width)));
    found.dedup();
    found
}

/// Modos de una resolución, de mayor a menor frecuencia, como los escribe el compositor.
pub fn rates(output: &Output, resolution: (u16, u16)) -> Vec<(f64, &str)> {
    let mut found: Vec<(f64, &str)> = output
        .modes
        .iter()
        .filter_map(|text| {
            let mode = mode(Some(text))?;
            let same = (mode.width, mode.height) == resolution;
            same.then_some((mode.refresh.unwrap_or_default(), text.as_str()))
        })
        .collect();
    found.sort_by(|(one, _), (other, _)| other.total_cmp(one));
    found.dedup_by(|(one, _), (other, _)| one == other);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area { x, y, width, height }
    }

    #[test]
    fn a_dragged_monitor_sticks_to_the_others() {
        // Se soltó a la izquierda, un poco más abajo: queda pegado y con los bordes de abajo alineados.
        let mut areas = [area(0, 0, 1920, 1080), area(-1500, 60, 1280, 1024)];
        tidy(&mut areas, Some(1));
        assert_eq!(areas, [area(1280, 0, 1920, 1080), area(0, 56, 1280, 1024)]);
        // Encima del otro: va al borde más cercano.
        let mut areas = [area(0, 0, 1000, 1000), area(100, 700, 1000, 1000)];
        tidy(&mut areas, Some(1));
        assert_eq!(areas[1], area(0, 1000, 1000, 1000));
    }

    #[test]
    fn no_arrangement_leaves_holes_or_overlaps() {
        let sizes = [(1920, 1080), (1280, 1024), (1080, 1920), (800, 600)];
        let mut seed = 7_u32;
        let mut random = |most: i32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((seed >> 16) as i32) % most - most / 2
        };
        for round in 0..500 {
            let mut areas: Vec<Area> = sizes[..1 + round % 4]
                .iter()
                .map(|(width, height)| area(random(6000), random(6000), *width, *height))
                .collect();
            let moved = (round % 3 != 0).then_some(round % areas.len());
            tidy(&mut areas, moved);
            for (index, one) in areas.iter().enumerate() {
                let others: Vec<Area> = areas
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
                    .map(|(_, area)| *area)
                    .collect();
                assert!(others.is_empty() || one.fits(&others), "{areas:?}");
                assert!(one.x >= 0 && one.y >= 0);
            }
        }
    }

    #[test]
    fn modes_are_grouped_by_resolution() {
        let modes = ["1920x1080@60", "1280x720@60", "1920x1080@144", "1920x1080@59.94"];
        let output = Output {
            settings: OutputSettings {
                name: "A".into(),
                enabled: true,
                mode: Some("1920x1080@60".into()),
                scale: 1.5,
                rotation: 0,
                position: Some([0, 0]),
            },
            modes: modes.map(String::from).to_vec(),
            size: (1280, 720),
        };
        assert_eq!(resolutions(&output), [(1920, 1080), (1280, 720)]);
        let rates: Vec<f64> = rates(&output, (1920, 1080))
            .iter()
            .map(|(rate, _)| *rate)
            .collect();
        assert_eq!(rates, [144.0, 60.0, 59.94]);
        let mut settings = [output.settings.clone()];
        let outputs = [output];
        assert_eq!(areas(&settings, &outputs), [area(0, 0, 1280, 720)]);
        settings[0].rotation = 90;
        assert_eq!(areas(&settings, &outputs), [area(0, 0, 720, 1280)]);
        settings[0].rotation = 180;
        assert_eq!(areas(&settings, &outputs), [area(0, 0, 1280, 720)]);
    }
}
