//! Panel de diseños de acople: al detenerse sobre «maximizar», o con Super+Z.

use std::time::Duration;

use smithay::{
    desktop::Window,
    input::keyboard::Keysym,
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point, Size},
};
use tracing::warn;
use wlwm_theme::SnapLayouts;

use crate::{
    Wlwm,
    geometry::{Button, Direction, FramePart, Layout, Rect, Zone, button_rect, zone_rect},
    shapes::Drawn,
    window::data,
};

/// Cuánto hay que quedarse sobre el botón.
const DELAY: Duration = Duration::from_millis(500);
/// Entre el botón y el panel.
const BELOW: i32 = 4;
/// Con menos ancho no se ofrecen los diseños de tres columnas.
const WIDE: i32 = 1920;

const LAYOUTS: [&[Zone]; 6] = [
    &[Zone::Left, Zone::Right],
    &[Zone::LeftTwoThirds, Zone::RightThird],
    &[Zone::LeftThird, Zone::CenterThird, Zone::RightThird],
    &[Zone::Left, Zone::TopRight, Zone::BottomRight],
    &[Zone::TopLeft, Zone::TopRight, Zone::BottomLeft, Zone::BottomRight],
    &[Zone::LeftQuarter, Zone::CenterHalf, Zone::RightQuarter],
];

/// Diseños que se ofrecen en un monitor con ese ancho útil.
fn layouts(width: i32) -> impl Iterator<Item = &'static [Zone]> {
    LAYOUTS
        .into_iter()
        .filter(move |zones| width >= WIDE || !zones.iter().any(|zone| zone.is_center()))
}

/// Un lugar que se puede elegir. `rect` es relativo al panel.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Choice {
    zone: Zone,
    layout: usize,
    rect: Rect,
}

struct Grid {
    choices: Vec<Choice>,
    columns: i32,
    size: Size<i32, Logical>,
}

/// Lugares de cada diseño y tamaño del panel.
fn arrange(metrics: SnapLayouts, width: i32) -> Grid {
    let step = (metrics.width + metrics.gap, metrics.height + metrics.gap);
    let count = layouts(width).count() as i32;
    let rows = ceil_div(count, metrics.columns);
    // Las columnas justas para esas filas: cuatro diseños van de a dos.
    let columns = ceil_div(count, rows);
    let mut choices = Vec::new();
    for (layout, zones) in layouts(width).enumerate() {
        let (column, row) = (layout as i32 % columns, layout as i32 / columns);
        let loc = (metrics.padding + column * step.0, metrics.padding + row * step.1);
        let whole = Rect::new(loc.into(), (metrics.width, metrics.height).into());
        choices.extend(zones.iter().map(|zone| {
            let mut rect = zone_rect(whole, *zone);
            // Una línea de separación por lado.
            rect.loc += (1, 1).into();
            rect.size.w -= 2;
            rect.size.h -= 2;
            Choice {
                zone: *zone,
                layout,
                rect,
            }
        }));
    }
    let size = (
        2 * metrics.padding + columns * step.0 - metrics.gap,
        2 * metrics.padding + rows * step.1 - metrics.gap,
    );
    Grid {
        choices,
        columns,
        size: size.into(),
    }
}

fn ceil_div(value: i32, by: i32) -> i32 {
    (value + by - 1) / by
}

pub struct SnapPanel {
    pub window: Window,
    pub rect: Rect,
    choices: Vec<Choice>,
    columns: usize,
    selected: Option<usize>,
    /// Botón que lo abrió. Con el teclado no hay, y queda abierto hasta que se elige o se cierra.
    button: Option<Rect>,
    /// Fondo del panel y uno por lugar.
    pub plates: Vec<Drawn>,
}

impl SnapPanel {
    /// Lugares para elegir, en el espacio de todos los monitores, y si es el elegido.
    pub fn zones(&self) -> impl Iterator<Item = (Rect, bool)> {
        self.choices.iter().enumerate().map(|(index, choice)| {
            let rect = Rect::new(choice.rect.loc + self.rect.loc, choice.rect.size);
            (rect, self.selected == Some(index))
        })
    }

    fn contains(&self, point: Point<f64, Logical>) -> bool {
        self.rect.to_f64().contains(point)
    }

    /// El panel sigue abierto con el puntero en él, en el botón o de camino entre los dos.
    fn keeps(&self, point: Point<f64, Logical>) -> bool {
        self.button
            .is_none_or(|button| self.rect.merge(button).to_f64().contains(point))
    }

    fn point_at(&mut self, point: Point<f64, Logical>) {
        let over = self.zones().position(|(rect, _)| rect.to_f64().contains(point));
        if over.is_some() || self.button.is_some() {
            self.selected = over;
        }
    }

    fn step(&mut self, direction: Direction) {
        let last = self.choices.len() - 1;
        let Some(current) = self.selected else {
            self.selected = Some(0);
            return;
        };
        let row = |forward: bool| {
            let layout = self.choices[current].layout;
            let target = if forward {
                layout + self.columns
            } else {
                layout.checked_sub(self.columns)?
            };
            self.choices.iter().position(|choice| choice.layout == target)
        };
        let next = match direction {
            Direction::Left => current.saturating_sub(1),
            Direction::Right => (current + 1).min(last),
            Direction::Up => row(false).unwrap_or(current),
            Direction::Down => row(true).unwrap_or(current),
        };
        self.selected = Some(next);
    }
}

/// Espera sobre el botón de una ventana.
pub struct Waiting {
    window: Window,
    timer: RegistrationToken,
}

impl Wlwm {
    /// Abre el panel de `window`: bajo su botón, o en su esquina si no lo tiene.
    pub(crate) fn open_snap_panel(&mut self, window: &Window, from_keyboard: bool) {
        let shape = self.shape(window);
        let (Some(metrics), Some(output)) = (self.skin.window.snap_layouts, self.output_of(window)) else {
            return;
        };
        if !shape.maximizable
            || !self.is_shown(window)
            || data(window).layout.get() == Layout::Fullscreen
            || self.menu.is_some()
            || self.overview.is_some()
        {
            return;
        }
        let area = self.usable(Some(&output));
        let content = self.content(window);
        let button = button_rect(content, shape, Button::Maximize);
        let grid = arrange(metrics, area.size.w);
        let mut rect = Rect::from_size(grid.size);
        let anchor = button.filter(|rect| rect.size.h > 0).unwrap_or_else(|| {
            let corner = content.loc + Point::from((content.size.w, 0));
            Rect::new(corner, (0, 0).into())
        });
        let limit = area.loc + (area.size - rect.size).to_point();
        let x = anchor.loc.x + (anchor.size.w - rect.size.w) / 2;
        let y = anchor.loc.y + anchor.size.h + BELOW;
        rect.loc = Point::from((x.min(limit.x).max(area.loc.x), y.min(limit.y).max(area.loc.y)));
        let mut plates = Vec::new();
        plates.resize_with(grid.choices.len() + 1, Drawn::default);
        self.stop_waiting();
        self.snap_panel = Some(SnapPanel {
            window: window.clone(),
            rect,
            choices: grid.choices,
            columns: grid.columns as usize,
            selected: from_keyboard.then_some(0),
            button: button.filter(|_| !from_keyboard),
            plates,
        });
        self.refresh_pointer();
    }

    pub(crate) fn close_snap_panel(&mut self) {
        self.stop_waiting();
        if self.snap_panel.take().is_some() {
            self.queue_redraw();
        }
    }

    fn stop_waiting(&mut self) {
        if let Some(waiting) = self.snap_waiting.take() {
            self.loop_handle.remove(waiting.timer);
        }
    }

    /// Verdadero si el puntero está sobre el panel, y no sobre lo que tapa.
    pub(crate) fn over_snap_panel(&self, point: Point<f64, Logical>) -> bool {
        self.snap_panel
            .as_ref()
            .is_some_and(|panel| panel.contains(point))
    }

    /// Abre, cierra o cambia lo elegido según dónde quedó el puntero.
    pub(crate) fn track_snap_panel(&mut self, point: Point<f64, Logical>) {
        if let Some(panel) = &mut self.snap_panel {
            if panel.keeps(point) {
                panel.point_at(point);
            } else {
                self.close_snap_panel();
            }
        }
        let over = match &self.hovered {
            Some((window, FramePart::Button(Button::Maximize)))
                if self.snap_panel.is_none()
                    && self.pressed.is_none()
                    && self.skin.window.snap_layouts.is_some() =>
            {
                Some(window.clone())
            }
            _ => None,
        };
        if self.snap_waiting.as_ref().map(|waiting| &waiting.window) == over.as_ref() {
            return;
        }
        self.stop_waiting();
        let Some(window) = over else {
            return;
        };
        let target = window.clone();
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(DELAY), move |_, _, state| {
                state.snap_waiting = None;
                state.open_snap_panel(&target, false);
                TimeoutAction::Drop
            });
        match timer {
            Ok(timer) => self.snap_waiting = Some(Waiting { window, timer }),
            Err(error) => warn!(%error, "no se pudieron mostrar los diseños de acople"),
        }
    }

    /// Acomoda la ventana en el lugar elegido.
    pub(crate) fn choose_snap(&mut self) {
        let Some(panel) = &self.snap_panel else {
            return;
        };
        let Some(choice) = panel.selected.map(|index| panel.choices[index]) else {
            return;
        };
        let window = panel.window.clone();
        self.close_snap_panel();
        self.set_layout(&window, Layout::Snapped(choice.zone), None);
        self.focus(Some(&window));
    }

    pub(crate) fn snap_panel_key(&mut self, key: Keysym) {
        let Some(panel) = &mut self.snap_panel else {
            return;
        };
        match key {
            Keysym::Left => panel.step(Direction::Left),
            Keysym::Right => panel.step(Direction::Right),
            Keysym::Up => panel.step(Direction::Up),
            Keysym::Down => panel.step(Direction::Down),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => return self.choose_snap(),
            _ => return self.close_snap_panel(),
        }
        self.queue_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRICS: SnapLayouts = SnapLayouts {
        width: 74,
        height: 50,
        columns: 3,
        gap: 12,
        padding: 12,
    };

    #[test]
    fn narrow_screens_get_fewer_layouts() {
        assert_eq!(layouts(1920).count(), 6);
        assert_eq!(layouts(1280).count(), 4);
        assert_eq!(arrange(METRICS, 1920).size, (270, 136).into());
        assert_eq!(arrange(METRICS, 1280).size, (184, 136).into());
    }

    #[test]
    fn choices_do_not_touch_each_other() {
        let Grid { choices, size, .. } = arrange(METRICS, 1920);
        let panel = Rect::from_size(size);
        for (index, choice) in choices.iter().enumerate() {
            assert!(panel.contains_rect(choice.rect), "{choice:?}");
            for other in &choices[index + 1..] {
                assert!(!choice.rect.overlaps(other.rect), "{choice:?} y {other:?}");
            }
        }
    }

    #[test]
    fn a_small_panel_fits_its_only_row() {
        let metrics = SnapLayouts {
            columns: 10,
            ..METRICS
        };
        assert_eq!(arrange(metrics, 1280).size, (4 * 86 + 12, 74).into());
    }
}
