//! Lo que va alrededor del contenido. El título y los bordes los pone el compositor, con la apariencia
//! elegida: acá queda el fondo.

use wlwm_ui::{Color, Rect};

use crate::{
    art::color,
    control::{Control, Ui},
    view::View,
};

/// Las medidas de los cuadros salen de capturas de XP, con su título y sus bordes: el contenido
/// empieza acá.
const CORNER: (f32, f32) = (3.0, 29.0);
const BORDER: f32 = 3.0;

/// Lo que mide la ventana, sin el marco.
pub fn size(view: &dyn View) -> (u32, u32) {
    let (width, height) = view.size();
    if view.is_main() {
        return (width, height);
    }
    (
        width - (CORNER.0 + BORDER) as u32,
        height - (CORNER.1 + BORDER) as u32,
    )
}

/// Los controles de una ventana de `size`, en sus coordenadas.
pub fn build(
    view: &mut dyn View,
    ui: &mut Ui,
    (width, height): (f32, f32),
    cx: &crate::view::Cx,
) -> Vec<Control> {
    ui.fill(Rect::new(0.0, 0.0, width, height), color::FACE);
    if view.is_main() {
        view.build(ui, (width, height), cx);
        return std::mem::take(&mut ui.controls);
    }
    let background = ui.controls.len();
    view.build(ui, (width + CORNER.0 + BORDER, height + CORNER.1 + BORDER), cx);
    let mut controls = std::mem::take(&mut ui.controls);
    let moved = |rect: Rect| Rect::new(rect.x - CORNER.0, rect.y - CORNER.1, rect.width, rect.height);
    for control in &mut controls[background..] {
        control.rect = moved(control.rect);
        control.clip = control.clip.map(moved);
    }
    controls
}

/// Línea de separación: una oscura y una clara debajo.
pub fn line(ui: &mut Ui, x: f32, y: f32, width: f32, dark: Color) {
    ui.fill(Rect::new(x, y, width, 1.0), dark);
    ui.fill(Rect::new(x, y + 1.0, width, 1.0), color::WHITE);
}
