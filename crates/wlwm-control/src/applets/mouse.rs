//! Mouse y panel táctil.

use wlwm_config::{Mouse as Settings, Touchpad};
use wlwm_ui::{Node, Rect};

use crate::{
    applets::Applet,
    art::color,
    control::{Id, Kind, Ui, Value, fill, place},
    dialogs::Pages,
    view::{Cx, Draft},
};

/// Tiempos del doble clic, en milisegundos.
const SLOW: u16 = 900;
const FAST: u16 = 200;
const STEP: u16 = 70;
/// Posiciones de la velocidad del puntero.
const SPEEDS: i32 = 20;

pub struct Mouse {
    draft: Draft<(Settings, Touchpad)>,
    /// La carpeta de prueba está abierta.
    open: bool,
    last_click: Option<std::time::Instant>,
}

impl Mouse {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            draft: Draft::new((cx.config.mouse.clone(), cx.config.touchpad.clone())),
            open: false,
            last_click: None,
        }
    }
}

fn to_steps(speed: f64) -> i32 {
    ((speed + 1.0) / 2.0 * f64::from(SPEEDS)).round() as i32
}

fn to_speed(steps: i32) -> f64 {
    // Con dos decimales: es lo que queda escrito en el archivo.
    let speed = f64::from(steps) / f64::from(SPEEDS) * 2.0 - 1.0;
    (speed * 100.0).round() / 100.0
}

/// Mouse con el botón principal marcado, dibujo propio.
fn drawing(left_handed: bool) -> String {
    let (left, right) = if left_handed {
        ("#fff", "#3a6fd0")
    } else {
        ("#3a6fd0", "#fff")
    };
    format!(
        r##"<rect width="98" height="101" fill="#ece9d8"/><g transform="translate(0 7)"><path d="M49 6c0 8-14 4-14 12" fill="none" stroke="#555" stroke-width="2"/><path d="M30 38c0-12 8-20 18-20v24H30z" fill="{left}" stroke="#222"/><path d="M68 38c0-12-8-20-18-20v24h18z" fill="{right}" stroke="#222"/><path d="M30 43h38v14c0 13-8 23-19 23s-19-10-19-23z" fill="#fff" stroke="#222"/><rect x="46" y="24" width="6" height="12" rx="3" fill="#ccc" stroke="#222"/></g>"##
    )
}

impl Pages for Mouse {
    fn applet(&self) -> Applet {
        Applet::Mouse
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["mouse.buttons", "mouse.pointer", "mouse.wheel", "mouse.touchpad"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        let (mouse, touchpad) = &self.draft.value;
        let slider = |ui: &mut Ui, id: &'static str, y: f32, value, most, ends: [&str; 2]| {
            ui.text(24.0, y + 2.0, 60.0, cx.t("mouse.speed"));
            ui.label(
                Rect::new(84.0, y + 2.0, 40.0, 15.0),
                crate::control::label(cx.t(ends[0]), color::BLACK).align(wlwm_ui::Align::End),
            );
            ui.slider(id, 129.0, y, 100.0, value, most);
            ui.text(236.0, y + 2.0, 50.0, cx.t(ends[1]));
        };
        match tab {
            "mouse.buttons" => {
                ui.group(15.0, 12.0, 356.0, 114.0, cx.t("mouse.configuration"));
                ui.check("swap", 24.0, 34.0, cx.t("mouse.swap"), mouse.left_handed);
                ui.paragraph(24.0, 56.0, 230.0, 4, cx.t("mouse.swap_note"));
                ui.draw(Rect::new(264.0, 23.0, 98.0, 101.0), drawing(mouse.left_handed));
                ui.group(15.0, 130.0, 356.0, 104.0, cx.t("mouse.double_click"));
                ui.paragraph(24.0, 148.0, 240.0, 3, cx.t("mouse.double_click_note"));
                let value = SLOW.saturating_sub(mouse.double_click) / STEP;
                let most = (SLOW - FAST) / STEP;
                slider(
                    ui,
                    "double",
                    198.0,
                    value.into(),
                    most.into(),
                    ["mouse.slow", "mouse.fast"],
                );
                let name = if self.open { "folder-open" } else { "folder" };
                let icon = ui.icons.find(&[name, "folder"], None, 32, ui.scale);
                let mut parts = vec![
                    fill(Rect::new(0.0, 0.0, 60.0, 60.0), color::GROUP_BORDER),
                    fill(Rect::new(1.0, 1.0, 59.0, 59.0), color::WHITE),
                    fill(
                        Rect::new(1.0, 1.0, 58.0, 58.0),
                        if self.open { color::BOX_SECOND } else { color::FACE },
                    ),
                ];
                if let Some(icon) = icon {
                    parts.push(place(Rect::new(14.0, 14.0, 32.0, 32.0), Node::image(icon)));
                }
                ui.add(
                    "test",
                    Rect::new(300.0, 160.0, 60.0, 60.0),
                    Kind::Canvas(Node::stack(parts)),
                );
            }
            "mouse.pointer" => {
                ui.group(15.0, 12.0, 356.0, 100.0, cx.t("mouse.motion"));
                ui.text(24.0, 32.0, 300.0, cx.t("mouse.motion_note"));
                slider(
                    ui,
                    "speed",
                    54.0,
                    to_steps(mouse.speed),
                    SPEEDS,
                    ["mouse.slow", "mouse.fast"],
                );
                ui.check(
                    "acceleration",
                    24.0,
                    88.0,
                    cx.t("mouse.acceleration"),
                    mouse.acceleration,
                );
            }
            "mouse.wheel" => {
                ui.group(15.0, 12.0, 356.0, 78.0, cx.t("mouse.scrolling"));
                ui.check("natural", 24.0, 34.0, cx.t("mouse.natural"), mouse.natural_scroll);
                ui.paragraph(43.0, 52.0, 318.0, 2, cx.t("mouse.natural_note"));
            }
            _ => {
                ui.group(15.0, 12.0, 356.0, 132.0, cx.t("mouse.touchpad"));
                slider(
                    ui,
                    "pad_speed",
                    36.0,
                    to_steps(touchpad.speed),
                    SPEEDS,
                    ["mouse.slow", "mouse.fast"],
                );
                ui.check("tap", 24.0, 76.0, cx.t("mouse.tap"), touchpad.tap);
                ui.check(
                    "pad_natural",
                    24.0,
                    98.0,
                    cx.t("mouse.natural"),
                    touchpad.natural_scroll,
                );
                ui.text(24.0, 120.0, 330.0, cx.t("mouse.touchpad_note"));
            }
        }
    }

    fn event(&mut self, id: Id, value: Value, _: &mut Cx) {
        let (mouse, touchpad) = &mut self.draft.value;
        match (id.0, value) {
            ("swap", Value::On(on)) => mouse.left_handed = on,
            ("double", Value::Number(value)) => {
                mouse.double_click = SLOW - STEP * u16::try_from(value).unwrap_or_default();
            }
            ("speed", Value::Number(value)) => mouse.speed = to_speed(value),
            ("acceleration", Value::On(on)) => mouse.acceleration = on,
            ("natural", Value::On(on)) => mouse.natural_scroll = on,
            ("pad_speed", Value::Number(value)) => touchpad.speed = to_speed(value),
            ("tap", Value::On(on)) => touchpad.tap = on,
            ("pad_natural", Value::On(on)) => touchpad.natural_scroll = on,
            ("test", Value::Down(..)) => {
                let now = std::time::Instant::now();
                let most = std::time::Duration::from_millis(mouse.double_click.into());
                if self.last_click.take().is_some_and(|last| now - last <= most) {
                    self.open = !self.open;
                } else {
                    self.last_click = Some(now);
                }
            }
            _ => {}
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.draft.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let (mouse, touchpad) = self.draft.value.clone();
        cx.configure(|config| {
            config.mouse = mouse;
            config.touchpad = touchpad;
        });
    }

    fn changed(&mut self, cx: &mut Cx) {
        let saved = (cx.config.mouse.clone(), cx.config.touchpad.clone());
        self.draft.sync(&saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_survive_the_slider() {
        for steps in 0..=SPEEDS {
            assert_eq!(to_steps(to_speed(steps)), steps);
        }
        assert_eq!((to_speed(0), to_speed(10), to_speed(20)), (-1.0, 0.0, 1.0));
    }
}
