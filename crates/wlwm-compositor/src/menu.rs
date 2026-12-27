//! Menú de sistema de una ventana: clic derecho en el título o Alt+Espacio.

use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    desktop::Window,
    utils::{Logical, Point},
};

use crate::{
    Wlwm,
    geometry::{Layout, Rect},
    i18n,
    paint::{Canvas, Fonts},
    theme::{
        MENU_BACKGROUND, MENU_BORDER, MENU_DISABLED, MENU_HOVER, MENU_PADDING, MENU_ROW, MENU_SEPARATOR,
        MENU_TEXT,
    },
    window,
};

const WIDTH: i32 = 200;
const TEXT_MARGIN: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Restore,
    Minimize,
    Maximize,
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
    items: Vec<Item>,
    hovered: Option<usize>,
    /// Ya se pulsó un botón sobre el menú, así que soltarlo elige.
    ///
    /// Sin esto, soltar el mismo clic que lo abrió elegiría lo que quedó debajo.
    pub armed: bool,
    drawn: Option<(f64, Option<usize>, MemoryRenderBuffer)>,
}

impl SystemMenu {
    fn new(window: Window, texts: &i18n::Menu) -> Self {
        let layout = window::data(&window).layout.get();
        let shape = window::shape(&window);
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
            item(Command::Close, &texts.close, true, true),
        ];
        let separators = items.iter().filter(|item| item.separated).count() as i32;
        let height = 2 * MENU_PADDING + MENU_ROW * items.len() as i32 + MENU_SEPARATOR * separators;
        Self {
            window,
            rect: Rect::from_size((WIDTH, height).into()),
            items,
            hovered: None,
            armed: false,
            drawn: None,
        }
    }

    /// Alto en el que empieza cada fila.
    fn rows(&self) -> impl Iterator<Item = (i32, &Item)> {
        let mut y = MENU_PADDING;
        self.items.iter().map(move |item| {
            if item.separated {
                y += MENU_SEPARATOR;
            }
            let top = y;
            y += MENU_ROW;
            (top, item)
        })
    }

    pub fn point_at(&mut self, point: Point<f64, Logical>) {
        let inside = self.rect.to_f64().contains(point);
        let y = point.y - f64::from(self.rect.loc.y);
        let hovered = self.rows().position(|(top, item)| {
            inside && item.enabled && y >= f64::from(top) && y < f64::from(top + MENU_ROW)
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

    pub fn buffer(&mut self, fonts: &mut Fonts, scale: f64) -> Option<&MemoryRenderBuffer> {
        let current = self
            .drawn
            .as_ref()
            .is_some_and(|(s, hovered, _)| *s == scale && *hovered == self.hovered);
        if !current {
            self.drawn = self
                .draw(fonts, scale)
                .map(|buffer| (scale, self.hovered, buffer));
        }
        self.drawn.as_ref().map(|(_, _, buffer)| buffer)
    }

    fn draw(&self, fonts: &mut Fonts, scale: f64) -> Option<MemoryRenderBuffer> {
        let (width, height) = (self.rect.size.w as f32, self.rect.size.h as f32);
        let mut canvas = Canvas::new(self.rect.size.w, self.rect.size.h, scale)?;
        canvas.fill(0.0, 0.0, width, height, MENU_BORDER);
        canvas.fill(1.0, 1.0, width - 2.0, height - 2.0, MENU_BACKGROUND);
        for (index, (top, item)) in self.rows().enumerate() {
            let (top, row) = (top as f32, MENU_ROW as f32);
            if item.separated {
                let y = top - MENU_SEPARATOR as f32 / 2.0;
                canvas.fill(TEXT_MARGIN, y, width - TEXT_MARGIN - 8.0, 1.0, MENU_BORDER);
            }
            if self.hovered == Some(index) {
                canvas.fill(1.0, top, width - 2.0, row, MENU_HOVER);
            }
            let color = if item.enabled { MENU_TEXT } else { MENU_DISABLED };
            canvas.text(
                fonts,
                &item.label,
                TEXT_MARGIN,
                top,
                width - TEXT_MARGIN - 8.0,
                row,
                color,
            );
        }
        Some(canvas.into_buffer())
    }
}

impl Wlwm {
    /// Abre el menú de `window` con la esquina en `at`, o donde entre.
    pub(crate) fn open_menu(&mut self, window: &Window, at: Point<i32, Logical>) {
        let mut menu = SystemMenu::new(window.clone(), &self.texts.menu);
        let area = self
            .output_at(at.to_f64())
            .map(|output| self.output_rect(&output))
            .unwrap_or_default();
        let limit = area.loc + (area.size - menu.rect.size).to_point();
        menu.rect.loc = Point::from((
            at.x.min(limit.x).max(area.loc.x),
            at.y.min(limit.y).max(area.loc.y),
        ));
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
