//! Alt+Tab y la vista de tareas: las ventanas en miniatura, para elegir una.

use smithay::{
    desktop::Window,
    input::keyboard::Keysym,
    output::Output,
    utils::{IsAlive, Logical, Point},
};
use wlwm_ipc::Event;
use wlwm_theme::Overview as Metrics;

use crate::{
    Wlwm,
    geometry::{Rect, frame_rect},
    paint::Picture,
    window::{self, data},
};

/// Lado del botón que cierra una ventana desde su miniatura.
pub const CLOSE: i32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Mientras se mantiene Alt.
    Switcher,
    TaskView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Card(usize),
    /// Botón de cerrar de una ventana.
    Close(usize),
    Desktop(usize),
    NewDesktop,
}

/// Lugar de una ventana, en el espacio de todos los monitores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Card {
    pub rect: Rect,
    pub image: Rect,
}

/// Tamaños de las ventanas, monitor y cantidad de escritorios.
type Layout = (Vec<(i32, i32)>, Rect, usize);

pub struct Overview {
    pub kind: Kind,
    pub output: Output,
    /// De la última usada a la primera.
    pub windows: Vec<Window>,
    pub selected: usize,
    pub hovered: Option<Target>,
    pub cards: Vec<Card>,
    /// Fondo de Alt+Tab. La vista de tareas cubre el monitor.
    pub panel: Rect,
    pub desktops: Vec<Rect>,
    pub new_desktop: Rect,
    /// Textos ya dibujados, uno por tarjeta y por escritorio.
    pub titles: Vec<Option<Title>>,
    /// De qué dependen los lugares.
    placed: Option<Layout>,
}

pub struct Title {
    pub look: TitleLook,
    pub picture: Picture,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TitleLook {
    pub text: String,
    pub icon: Option<wlwm_ui::Image>,
    pub width: i32,
    pub scale: f64,
    /// Muestra el botón de cerrar, y si el puntero está encima.
    pub close: Option<bool>,
}

impl Overview {
    fn new(kind: Kind, output: Output, windows: Vec<Window>) -> Self {
        Self {
            kind,
            output,
            windows,
            selected: 0,
            hovered: None,
            cards: Vec::new(),
            panel: Rect::default(),
            desktops: Vec::new(),
            new_desktop: Rect::default(),
            titles: Vec::new(),
            placed: None,
        }
    }

    fn target_at(&self, point: Point<f64, Logical>) -> Option<Target> {
        let inside = |rect: &Rect| rect.to_f64().contains(point);
        if self.kind == Kind::TaskView {
            if let Some(index) = self.desktops.iter().position(inside) {
                return Some(Target::Desktop(index));
            }
            if inside(&self.new_desktop) {
                return Some(Target::NewDesktop);
            }
        }
        let index = self.cards.iter().position(|card| inside(&card.rect))?;
        if self.kind == Kind::TaskView && inside(&close_rect(self.cards[index].rect)) {
            return Some(Target::Close(index));
        }
        Some(Target::Card(index))
    }

    fn step(&mut self, forward: bool) {
        let count = self.windows.len();
        if count > 0 {
            self.selected = (self.selected + if forward { 1 } else { count - 1 }) % count;
        }
    }

    /// Elige la tarjeta más cercana de la fila de arriba o de abajo.
    fn step_row(&mut self, down: bool) {
        let Some(from) = self.cards.get(self.selected).map(|card| card.rect) else {
            return;
        };
        let middle = |rect: Rect| rect.loc.x + rect.size.w / 2;
        let next = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, card)| {
                if down {
                    card.rect.loc.y > from.loc.y
                } else {
                    card.rect.loc.y < from.loc.y
                }
            })
            .min_by_key(|(_, card)| {
                let rows = (card.rect.loc.y - from.loc.y).abs();
                (rows, (middle(card.rect) - middle(from)).abs())
            });
        if let Some((index, _)) = next {
            self.selected = index;
        }
    }
}

/// Botón de cerrar, en la esquina de una tarjeta.
pub fn close_rect(card: Rect) -> Rect {
    let x = card.loc.x + card.size.w - CLOSE;
    Rect::new((x, card.loc.y).into(), (CLOSE, CLOSE).into())
}

/// Reparte ventanas de estos tamaños en filas centradas dentro de `area`, tan grandes como
/// entren sin pasar de `metrics.thumbnail_height`.
fn arrange(sizes: &[(i32, i32)], area: Rect, metrics: &Metrics) -> Vec<Card> {
    let Metrics {
        padding,
        gap,
        title_height,
        ..
    } = *metrics;
    let least = CLOSE + title_height + 2 * padding;
    let mut height = metrics.thumbnail_height;
    loop {
        let mut rows: Vec<Vec<(i32, i32)>> = vec![Vec::new()];
        let mut used = 0;
        for (width, tall) in sizes {
            let (width, tall) = (f64::from((*width).max(1)), f64::from((*tall).max(1)));
            let widest = (area.size.w - 2 * padding).max(1);
            let scale = (f64::from(height) / tall).min(f64::from(widest) / width).min(1.0);
            let image = ((width * scale).round() as i32, (tall * scale).round() as i32);
            let card = (image.0 + 2 * padding).max(least).min(area.size.w);
            if used > 0 && used + gap + card > area.size.w {
                rows.push(Vec::new());
                used = 0;
            }
            used += card + if used > 0 { gap } else { 0 };
            if let Some(row) = rows.last_mut() {
                row.push((card, image.1.max(1)));
            }
        }
        // Todas las tarjetas de una fila tienen el mismo alto.
        let heights: Vec<i32> = rows
            .iter()
            .map(|row| row.iter().map(|(_, image)| *image).max().unwrap_or(0) + title_height + padding)
            .collect();
        let total = heights.iter().sum::<i32>() + gap * (rows.len() as i32 - 1);
        if total > area.size.h && height > 32 {
            height = height * 9 / 10;
            continue;
        }
        let mut cards = Vec::with_capacity(sizes.len());
        let mut y = area.loc.y + ((area.size.h - total) / 2).max(0);
        for (row, tall) in rows.iter().zip(heights) {
            let width = row.iter().map(|(card, _)| card).sum::<i32>() + gap * (row.len() as i32 - 1);
            let mut x = area.loc.x + (area.size.w - width) / 2;
            for (card, _) in row {
                let inner = (
                    (card - 2 * padding).max(1),
                    (tall - title_height - padding).max(1),
                );
                cards.push(Card {
                    rect: Rect::new((x, y).into(), (*card, tall).into()),
                    image: Rect::new((x + padding, y + title_height).into(), inner.into()),
                });
                x += card + gap;
            }
            y += tall + gap;
        }
        return cards;
    }
}

impl Wlwm {
    /// Ventanas principales del escritorio actual, de la última usada a la primera.
    fn choices(&self) -> Vec<Window> {
        self.recent
            .iter()
            .filter(|w| data(w).desktop.get() == self.desktop && window::parent(w).is_none())
            .cloned()
            .collect()
    }

    /// Alt+Tab. La ventana elegida se activa al soltar Alt.
    pub(crate) fn switch_window(&mut self, forward: bool) {
        if self.overview.as_ref().is_none_or(|o| o.kind != Kind::Switcher) {
            let windows = self.choices();
            let Some(output) = self.current_output().filter(|_| !windows.is_empty()) else {
                return;
            };
            let count = windows.len();
            let mut overview = Overview::new(Kind::Switcher, output, windows);
            // Sin ventana activa, la primera es la última que se usó.
            overview.selected = match (self.in_use().is_some(), forward) {
                (true, true) => 1 % count,
                (false, true) => 0,
                (_, false) => count - 1,
            };
            self.open_overview(overview);
        } else if let Some(overview) = &mut self.overview {
            overview.step(forward);
            self.queue_redraw();
        }
    }

    /// Se soltó Alt.
    pub(crate) fn finish_switch(&mut self) {
        if self.overview.as_ref().is_some_and(|o| o.kind == Kind::Switcher) {
            self.choose_window();
        }
    }

    pub(crate) fn toggle_task_view(&mut self) {
        if self.overview.is_some() {
            return self.close_overview();
        }
        if let Some(output) = self.current_output() {
            self.open_overview(Overview::new(Kind::TaskView, output, self.choices()));
        }
    }

    fn open_overview(&mut self, overview: Overview) {
        self.menu = None;
        self.close_snap_panel();
        // Los paneles de la barra quedarían encima.
        self.broadcast(&Event::ClickedOutside);
        self.overview = Some(overview);
        self.place_overview();
        self.refresh_pointer();
        self.queue_redraw();
    }

    pub(crate) fn close_overview(&mut self) {
        if self.overview.take().is_some() {
            self.refresh_pointer();
            self.queue_redraw();
        }
    }

    fn choose_window(&mut self) {
        let chosen = self
            .overview
            .as_ref()
            .and_then(|overview| overview.windows.get(overview.selected).cloned());
        self.close_overview();
        if let Some(window) = chosen {
            self.activate(&window);
        }
    }

    /// Sigue a las ventanas que se abren, se cierran o cambian de tamaño.
    pub(crate) fn place_overview(&mut self) {
        let Some(mut overview) = self.overview.take() else {
            return;
        };
        if !self.screens.iter().any(|screen| screen.output == overview.output) {
            return;
        }
        let selected = overview.windows.get(overview.selected).cloned();
        if overview.kind == Kind::TaskView {
            let now = self.choices();
            // El orden no cambia mientras se mira.
            overview.windows.retain(|window| now.contains(window));
            for window in now {
                if !overview.windows.contains(&window) {
                    overview.windows.push(window);
                }
            }
        } else {
            overview
                .windows
                .retain(|window| window.alive() && self.recent.contains(window));
            if overview.windows.is_empty() {
                return self.queue_redraw();
            }
        }
        overview.selected = selected
            .and_then(|window| overview.windows.iter().position(|w| *w == window))
            .unwrap_or(overview.selected)
            .min(overview.windows.len().saturating_sub(1));

        let sizes: Vec<(i32, i32)> = overview
            .windows
            .iter()
            .map(|window| {
                let size = frame_rect(self.content(window), self.shape(window).trim).size;
                (size.w, size.h)
            })
            .collect();
        let screen = self.output_rect(&overview.output);
        let key = (sizes, screen, self.desktop_count);
        if overview.placed.as_ref() != Some(&key) {
            self.arrange_overview(&mut overview, &key.0, screen);
            overview.placed = Some(key);
            self.queue_redraw();
        }
        self.overview = Some(overview);
    }

    fn arrange_overview(&self, overview: &mut Overview, sizes: &[(i32, i32)], screen: Rect) {
        let metrics = self.skin.overview;
        let inset = |rect: Rect, x: i32, y: i32| {
            let size = ((rect.size.w - 2 * x).max(1), (rect.size.h - 2 * y).max(1));
            Rect::new(rect.loc + Point::from((x, y)), size.into())
        };
        match overview.kind {
            Kind::Switcher => {
                let area = inset(screen, screen.size.w / 10, screen.size.h / 10);
                overview.cards = arrange(sizes, area, &metrics);
                let around = overview.cards.iter().map(|card| card.rect);
                let panel = around.reduce(|a, b| a.merge(b)).unwrap_or_default();
                overview.panel = inset(panel, -metrics.margin, -metrics.margin);
            }
            Kind::TaskView => {
                let strip = metrics.desktop_height + metrics.title_height + 2 * metrics.margin;
                let usable = self.usable(Some(&overview.output));
                let mut area = usable;
                area.loc.y += strip;
                area.size.h = (usable.size.h - strip).max(1);
                overview.cards = arrange(sizes, inset(area, 2 * metrics.margin, metrics.margin), &metrics);
                // La barra de tareas queda a la vista.
                overview.panel = usable;

                // Los escritorios, con la forma del monitor.
                let count = self.desktop_count as i32;
                let height = metrics.desktop_height;
                let width = height * screen.size.w / screen.size.h.max(1);
                let step = width + metrics.gap;
                let all = step * (count + 1) - metrics.gap;
                let left = screen.loc.x + ((screen.size.w - all) / 2).max(0);
                let top = usable.loc.y + metrics.margin + metrics.title_height;
                let place = |index: i32| Rect::new((left + step * index, top).into(), (width, height).into());
                overview.desktops = (0..count).map(place).collect();
                overview.new_desktop = place(count);
            }
        }
        overview.titles.clear();
        overview
            .titles
            .resize_with(sizes.len() + overview.desktops.len() + 1, || None);
    }

    /// Tecla con Alt+Tab o la vista de tareas abiertos.
    pub(crate) fn overview_key(&mut self, key: Keysym) {
        let Some(overview) = &mut self.overview else {
            return;
        };
        match key {
            Keysym::Escape => return self.close_overview(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => return self.choose_window(),
            Keysym::Right | Keysym::Tab => overview.step(true),
            Keysym::Left | Keysym::ISO_Left_Tab => overview.step(false),
            Keysym::Down => overview.step_row(true),
            Keysym::Up => overview.step_row(false),
            Keysym::Delete => {
                let selected = overview.windows.get(overview.selected);
                if let Some(toplevel) = selected.and_then(Window::toplevel) {
                    toplevel.send_close();
                }
            }
            _ => {}
        }
        self.queue_redraw();
    }

    pub(crate) fn overview_motion(&mut self, point: Point<f64, Logical>) {
        if let Some(overview) = &mut self.overview {
            overview.hovered = overview.target_at(point);
        }
    }

    pub(crate) fn overview_click(&mut self, point: Point<f64, Logical>) {
        let Some(overview) = &mut self.overview else {
            return;
        };
        match overview.target_at(point) {
            Some(Target::Card(index)) => {
                overview.selected = index;
                self.choose_window();
            }
            Some(Target::Close(index)) => {
                if let Some(toplevel) = overview.windows.get(index).and_then(Window::toplevel) {
                    toplevel.send_close();
                }
            }
            Some(Target::Desktop(index)) => {
                self.close_overview();
                self.show_desktop(index);
            }
            Some(Target::NewDesktop) => {
                self.close_overview();
                self.new_desktop();
            }
            None => self.close_overview(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRICS: Metrics = Metrics {
        thumbnail_height: 200,
        padding: 8,
        title_height: 32,
        gap: 16,
        margin: 24,
        desktop_height: 100,
    };

    #[test]
    fn cards_fit_and_do_not_overlap() {
        let area = Rect::new((100, 50).into(), (1000, 600).into());
        for count in [1, 2, 5, 12, 40, 150] {
            let sizes: Vec<_> = (0..count)
                .map(|i| [(800, 600), (300, 900), (1900, 1000), (50, 20)][i % 4])
                .collect();
            let cards = arrange(&sizes, area, &METRICS);
            assert_eq!(cards.len(), count);
            for (index, card) in cards.iter().enumerate() {
                assert!(card.rect.contains_rect(card.image), "{count}: {card:?}");
                assert!(area.loc.x <= card.rect.loc.x && card.rect.size.w <= area.size.w);
                for other in &cards[index + 1..] {
                    assert!(!card.rect.overlaps(other.rect), "{count}: {card:?} {other:?}");
                }
            }
            if count <= 40 {
                assert!(cards.iter().all(|card| area.contains_rect(card.rect)), "{count}");
            }
        }
        assert!(arrange(&[], area, &METRICS).is_empty());
    }

    #[test]
    fn small_windows_are_not_enlarged() {
        let area = Rect::new((0, 0).into(), (1000, 600).into());
        let card = arrange(&[(120, 90)], area, &METRICS)[0];
        assert_eq!((card.image.size.w, card.image.size.h), (120, 90));
    }
}
