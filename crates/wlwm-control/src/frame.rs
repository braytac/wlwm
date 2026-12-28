//! Marco Luna de las ventanas: título, bordes y botones.

use wlwm_ui::{Color, Label, Node, Rect};

use crate::{
    art::{self, Caption, color},
    control::{Kind, Ui},
};

/// Título y borde de la ventana principal y de un diálogo.
pub const TITLE: f32 = 30.0;
pub const BORDER: f32 = 4.0;
pub const DIALOG_TITLE: f32 = 29.0;
pub const DIALOG_BORDER: f32 = 3.0;

pub struct Frame {
    pub active: bool,
    pub main: bool,
    pub maximized: bool,
}

impl Frame {
    /// Lugar que queda para el contenido.
    pub fn inside(&self, (width, height): (f32, f32)) -> Rect {
        let (title, border) = self.sizes();
        Rect::new(border, title, width - 2.0 * border, height - title - border)
    }

    fn sizes(&self) -> (f32, f32) {
        match (self.main, self.maximized) {
            (true, true) => (TITLE, 0.0),
            (true, false) => (TITLE, BORDER),
            (false, _) => (DIALOG_TITLE, DIALOG_BORDER),
        }
    }

    /// Fondo y bordes. Va antes que el contenido.
    pub fn build(&self, ui: &mut Ui, (width, height): (f32, f32), title: &str) {
        let (top, border) = self.sizes();
        ui.fill(self.inside((width, height)), color::FACE);
        if border > 0.0 {
            let (left, right) = art::edges(self.active, self.main);
            for (index, paint) in left.into_iter().enumerate() {
                let x = index as f32;
                ui.fill(Rect::new(x, top, 1.0, height - top - x), paint);
            }
            for (index, paint) in right.into_iter().enumerate() {
                let at = index as f32;
                ui.fill(Rect::new(width - 1.0 - at, top, 1.0, height - top - at), paint);
                ui.fill(Rect::new(at, height - 1.0 - at, width - 2.0 * at, 1.0), paint);
            }
        }
        let bar = Rect::new(0.0, 0.0, width, top);
        ui.draw(bar, art::title(width, top, self.active, border > 0.0));

        let mut x = 7.0;
        if self.main {
            let icon = ui.icons.find(&[], Some(crate::panel::ICON), 16, ui.scale);
            ui.image(Rect::new(6.0, 8.0, 16.0, 16.0), icon);
            x = 26.0;
        }
        let ink = if self.active {
            color::WHITE
        } else {
            color::TITLE_IDLE
        };
        let mut label = Label::new(title, ink).size(13).bold();
        label.shadow = self.active.then_some(color::TITLE_SHADOW);
        let buttons = if self.main { 74.0 } else { 28.0 };
        ui.label(Rect::new(x, 6.0, width - x - buttons, 19.0), label);
        // Lo que mueve la ventana.
        let handle = Rect::new(0.0, 0.0, width - buttons, top);
        ui.add("window-move", handle, Kind::Canvas(Node::space(0.0, 0.0)));

        let y = if self.main { 6.0 } else { 5.0 };
        let mut caption = |id: &'static str, x: f32, button: Caption| {
            let kind = Kind::Caption {
                button,
                active: self.active,
            };
            ui.add(id, Rect::new(width - x, y, 21.0, 21.0), kind);
        };
        if self.main {
            caption("window-minimize", 73.0, Caption::Minimize);
            let button = if self.maximized {
                Caption::Restore
            } else {
                Caption::Maximize
            };
            caption("window-maximize", 50.0, button);
        }
        caption("window-close", 27.0, Caption::Close);
    }
}

/// Línea de separación: una oscura y una clara debajo.
pub fn line(ui: &mut Ui, x: f32, y: f32, width: f32, dark: Color) {
    ui.fill(Rect::new(x, y, width, 1.0), dark);
    ui.fill(Rect::new(x, y + 1.0, width, 1.0), color::WHITE);
}
