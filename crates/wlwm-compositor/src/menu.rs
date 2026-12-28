//! Menú de sistema de una ventana: clic derecho en el título o Alt+Espacio.

use smithay::{
    desktop::Window,
    utils::{Logical, Point},
};
use wlwm_theme::{ContextMenu, Skin};
use wlwm_ui::{Canvas, Fonts, Label, Rect as Area};

use crate::{
    Wlwm,
    geometry::{Layout, Rect},
    i18n,
    paint::Picture,
    shapes::Drawn,
    window,
};

/// Espacio a la derecha de los textos.
const RIGHT_MARGIN: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Restore,
    Minimize,
    Maximize,
    /// Dejarla siempre encima, o que vuelva a ser común.
    OnTop(bool),
    Close,
}

struct Item {
    command: Command,
    label: String,
    enabled: bool,
    /// Lleva una línea de separación encima.
    separated: bool,
}

pub struct SystemMenu {
    pub window: Window,
    pub rect: Rect,
    metrics: ContextMenu,
    items: Vec<Item>,
    hovered: Option<usize>,
    /// Ya se pulsó un botón sobre el menú, así que soltarlo elige.
    ///
    /// Sin esto, soltar el mismo clic que lo abrió elegiría lo que quedó debajo.
    pub armed: bool,
    pub shadow: Drawn,
    drawn: Option<(f64, Option<usize>, Picture)>,
}

impl SystemMenu {
    fn new(window: Window, texts: &i18n::Menu, skin: &Skin) -> Self {
        let layout = window::data(&window).layout.get();
        let on_top = window::data(&window).on_top.get();
        let shape = window::shape(&window, &skin.window);
        let item = |command, label: &str, enabled, separated| Item {
            command,
            label: label.to_owned(),
            enabled,
            separated,
        };
        let items = vec![
            item(
                Command::Restore,
                &texts.restore,
                layout != Layout::Floating,
                false,
            ),
            item(Command::Minimize, &texts.minimize, shape.minimizable, false),
            item(
                Command::Maximize,
                &texts.maximize,
                shape.maximizable && layout != Layout::Maximized,
                false,
            ),
            item(
                Command::OnTop(!on_top),
                if on_top { &texts.not_on_top } else { &texts.on_top },
                true,
                true,
            ),
            item(Command::Close, &texts.close, true, true),
        ];
        let separators = items.iter().filter(|item| item.separated).count() as i32;
        let metrics = skin.context_menu;
        let rows = metrics.row_height * items.len() as i32 + metrics.separator_height * separators;
        let height = 2 * metrics.padding_y + rows;
        Self {
            window,
            rect: Rect::from_size((metrics.width, height).into()),
            metrics,
            items,
            hovered: None,
            armed: false,
            shadow: Drawn::default(),
            drawn: None,
        }
    }

    /// Alto en el que empieza cada fila.
    fn rows(&self) -> impl Iterator<Item = (i32, &Item)> {
        let mut y = self.metrics.padding_y;
        self.items.iter().map(move |item| {
            if item.separated {
                y += self.metrics.separator_height;
            }
            let top = y;
            y += self.metrics.row_height;
            (top, item)
        })
    }

    pub fn point_at(&mut self, point: Point<f64, Logical>) {
        let inside = self.rect.to_f64().contains(point);
        let y = point.y - f64::from(self.rect.loc.y);
        let hovered = self.rows().position(|(top, item)| {
            inside && item.enabled && y >= f64::from(top) && y < f64::from(top + self.metrics.row_height)
        });
        self.hovered = hovered;
    }

    /// Mueve la selección con las flechas, salteando lo desactivado.
    pub fn step(&mut self, down: bool) {
        let count = self.items.len();
        let mut index = self.hovered.unwrap_or(if down { count - 1 } else { 0 });
        for _ in 0..count {
            index = (index + if down { 1 } else { count - 1 }) % count;
            if self.items[index].enabled {
                self.hovered = Some(index);
                return;
            }
        }
    }

    pub fn selected(&self) -> Option<Command> {
        Some(self.items[self.hovered?].command)
    }

    pub fn picture(&mut self, fonts: &mut Fonts, skin: &Skin, scale: f64) -> Option<&Picture> {
        let current = self
            .drawn
            .as_ref()
            .is_some_and(|(s, hovered, _)| *s == scale && *hovered == self.hovered);
        if !current {
            self.drawn = self
                .draw(fonts, skin, scale)
                .map(|buffer| (scale, self.hovered, buffer));
        }
        self.drawn.as_ref().map(|(_, _, buffer)| buffer)
    }

    fn draw(&self, fonts: &mut Fonts, skin: &Skin, scale: f64) -> Option<Picture> {
        let colors = &skin.colors;
        let margin = self.metrics.text_margin as f32;
        let (width, height) = (self.rect.size.w as f32, self.rect.size.h as f32);
        let mut canvas = Canvas::new(self.rect.size.w, self.rect.size.h, scale)?;
        let whole = Area::new(0.0, 0.0, width, height);
        let radius = skin.radius.menu as f32;
        canvas.fill_rounded(whole, radius, colors.menu_background);
        for (index, (top, item)) in self.rows().enumerate() {
            let (top, row) = (top as f32, self.metrics.row_height as f32);
            let text_width = width - margin - RIGHT_MARGIN;
            if item.separated {
                let y = top - self.metrics.separator_height as f32 / 2.0;
                let line = if self.metrics.full_separator {
                    Area::new(1.0, y.floor(), width - 2.0, 1.0)
                } else {
                    Area::new(margin, y, text_width, 1.0)
                };
                canvas.fill(line, colors.menu_border);
            }
            if self.hovered == Some(index) {
                let (x, y) = (self.metrics.inset.0 as f32, self.metrics.inset.1 as f32);
                let row = Area::new(x, top + y, width - 2.0 * x, row - 2.0 * y);
                canvas.fill_rounded(row, skin.radius.control as f32, colors.menu_row_hover);
            }
            let color = if self.hovered == Some(index) {
                colors.menu_text_hover
            } else if item.enabled {
                colors.menu_text
            } else {
                colors.menu_text_disabled
            };
            let label = Label::new(item.label.as_str(), color).size(self.metrics.text_size);
            canvas.text(fonts, Area::new(margin, top, text_width, row), &label);
        }
        canvas.outline_rounded(whole, radius, 1.0, colors.menu_border);
        Some(Picture::from_canvas(&canvas, self.rect.size))
    }
}

impl Wlwm {
    /// Abre el menú de `window` con la esquina en `at`, o donde entre.
    pub(crate) fn open_menu(&mut self, window: &Window, at: Point<i32, Logical>) {
        let mut menu = SystemMenu::new(window.clone(), &self.texts.menu, &self.skin);
        let area = self
            .output_at(at.to_f64())
            .map(|output| self.output_rect(&output))
            .unwrap_or_default();
        let limit = area.loc + (area.size - menu.rect.size).to_point();
        menu.rect.loc = Point::from((
            at.x.min(limit.x).max(area.loc.x),
            at.y.min(limit.y).max(area.loc.y),
        ));
        self.close_snap_panel();
        self.menu = Some(menu);
        self.refresh_pointer();
    }

    pub(crate) fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.refresh_pointer();
        }
    }

    /// Ejecuta lo elegido en el menú y lo cierra.
    pub(crate) fn choose_menu_item(&mut self) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        match menu.selected() {
            Some(Command::Restore) => self.set_layout(&menu.window, Layout::Floating, None),
            Some(Command::Minimize) => self.minimize(&menu.window),
            Some(Command::Maximize) => self.set_layout(&menu.window, Layout::Maximized, None),
            Some(Command::OnTop(on_top)) => self.set_on_top(&menu.window, on_top),
            Some(Command::Close) => {
                if let Some(toplevel) = menu.window.toplevel() {
                    toplevel.send_close();
                }
            }
            None => {}
        }
        self.refresh_pointer();
    }
}
