//! Skin, claro u oscuro, color de énfasis y transparencia.

use wlwm_config::{Appearance as Settings, ColorMode};
use wlwm_theme::{Alignment, Color, Look, Mode, Skin};
use wlwm_ui::{Node, Rect, Style};

use crate::{
    applets::Applet,
    art::color,
    control::{Element, Id, Kind, List, Row, Ui, Value, fill, place},
    data::{Need, Preview},
    dialogs::{Pages, monitor},
    view::{Action, Cx, Draft},
    worker::Request,
};

/// Colores de énfasis que se ofrecen, además del de la skin. Mezcla de tonos propia.
const ACCENTS: [&str; 24] = [
    "#d13438", "#e74856", "#c239b3", "#8764b8", "#744da9", "#0063b1", "#0078d4", "#00b7c3", "#038387",
    "#00b294", "#018574", "#107c10", "#498205", "#ffb900", "#f7630c", "#ca5010", "#da3b01", "#847545",
    "#69797e", "#4a5459", "#68768a", "#567c73", "#647c64", "#7a7574",
];
const SWATCH: f32 = 24.0;

pub struct Appearance {
    draft: Draft<Settings>,
    /// Lo que se escribe como color.
    custom: String,
}

fn look(settings: &Settings) -> Look {
    Look {
        mode: match settings.mode {
            ColorMode::Light => Mode::Light,
            ColorMode::Dark => Mode::Dark,
        },
        accent: settings.accent.parse().ok(),
        translucent: settings.transparency,
    }
}

impl Appearance {
    pub fn new(cx: &mut Cx) -> Self {
        let settings = cx.config.appearance.clone();
        cx.act(Action::Ask(Request::Skins(look(&settings))));
        ask_wallpaper(cx);
        Self {
            custom: settings.accent.clone(),
            draft: Draft::new(settings),
        }
    }

    fn preview(&self, cx: &Cx) -> Element {
        let skins = cx.data.skins.ready().map_or(&[][..], Vec::as_slice);
        let chosen = skins
            .iter()
            .find(|(installed, _)| installed.id == self.draft.value.skin);
        let wallpaper = cx.data.preview.as_ref().and_then(|(_, image)| image.clone());
        let mut parts = Vec::new();
        if let Some(image) = wallpaper {
            parts.push(place(SCREEN, Node::image(image)));
        }
        if let Some((_, skin)) = chosen {
            desktop(skin, &mut parts);
        }
        Node::stack(parts)
    }

    fn changed_look(&self, cx: &mut Cx) {
        cx.act(Action::Ask(Request::Skins(look(&self.draft.value))));
    }
}

const SCREEN: Rect = Rect::new(0.0, 0.0, 173.0, 121.0);

/// Pide el fondo del escritorio al tamaño de la vista previa.
pub fn ask_wallpaper(cx: &mut Cx) {
    let desktop = &cx.config.desktop;
    cx.act(Action::Ask(Request::Preview(Preview {
        path: desktop.wallpaper.clone(),
        fit: desktop.fit,
        // El doble, para que se vea bien en una pantalla de mucha densidad.
        pixels: (346, 242),
    })));
}

/// Un escritorio en miniatura con los colores, las esquinas y las medidas de la skin.
fn desktop(skin: &Skin, parts: &mut Vec<((f32, f32), Element)>) {
    let colors = &skin.colors;
    let mut boxed = |rect: Rect, paint: Color, radius: i32| {
        let style = Style::fill(paint).border(0.5, colors.panel_border).radius(radius);
        parts.push(place(rect, Node::space(0.0, 0.0).style(style)));
    };
    let rounded = |radius: i32| (radius as f32 / 3.0).round() as i32;
    let bar = (skin.taskbar.height as f32 / 4.0).round();
    let top = SCREEN.height - bar;
    boxed(
        Rect::new(74.0, 16.0, 86.0, 62.0),
        colors.window_title_background,
        rounded(skin.radius.window),
    );
    let gap = if skin.radius.window > 0 { 3.0 } else { 0.0 };
    let centered = skin.taskbar.alignment == Alignment::Center;
    let left = if centered { 56.0 } else { 0.0 };
    boxed(
        Rect::new(left, top - 58.0 - gap, 62.0, 58.0),
        colors.panel_background,
        rounded(skin.radius.panel),
    );
    let mut block = |x: f32, y: f32, width: f32, height: f32, paint: Color| {
        parts.push(fill(Rect::new(x, y, width, height), paint));
    };
    // Título y texto de la ventana.
    block(80.0, 22.0, 26.0, 2.0, colors.window_title_text);
    for (index, x) in [140.0, 146.0, 152.0].into_iter().enumerate() {
        let paint = if index == 2 {
            colors.close_button_hover
        } else {
            colors.window_title_text
        };
        block(x, 21.0, 3.0, 3.0, paint);
    }
    for (index, width) in [66.0, 58.0, 62.0, 40.0].into_iter().enumerate() {
        let y = 34.0 + 7.0 * index as f32;
        block(82.0, y, width, 1.5, colors.window_title_text_inactive);
    }
    block(134.0, 66.0, 18.0, 7.0, colors.accent);
    // Mosaicos o anclados del menú.
    for row in 0..3 {
        for column in 0..3 {
            let x = left + 22.0 + 12.0 * column as f32;
            let y = top - gap - 52.0 + 12.0 * row as f32;
            block(x, y, 10.0, 10.0, colors.tile_background);
        }
    }
    for row in 0..5 {
        let y = top - gap - 52.0 + 8.0 * row as f32;
        block(left + 5.0, y, 12.0, 2.0, colors.panel_text_secondary);
    }
    block(0.0, top, SCREEN.width, bar, colors.taskbar_background);
    let count = 5.0;
    let step = bar + 1.0;
    let start = if centered {
        (SCREEN.width - count * step) / 2.0
    } else {
        2.0
    };
    let side = (skin.taskbar.icon_size as f32 / 5.0).round().max(3.0);
    for index in 0..count as usize {
        let x = start + step * index as f32 + (step - side) / 2.0;
        let paint = if index == 0 {
            colors.accent
        } else {
            colors.taskbar_text
        };
        block(x, top + (bar - side) / 2.0, side, side, paint);
        if index == 3 {
            block(
                x - 1.0,
                top + bar - 1.0,
                side + 2.0,
                1.0,
                colors.taskbar_indicator,
            );
        }
    }
    block(152.0, top + bar / 2.0 - 2.0, 14.0, 1.0, colors.taskbar_text);
    block(152.0, top + bar / 2.0 + 1.0, 14.0, 1.0, colors.taskbar_text);
}

impl Pages for Appearance {
    fn applet(&self) -> Applet {
        Applet::Appearance
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Skins]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["look.themes", "look.colors"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        let settings = &self.draft.value;
        monitor(ui, 14.0, self.preview(cx));
        if tab == "look.themes" {
            ui.text(15.0, 196.0, 300.0, cx.t("look.choose"));
            let skins = cx.data.skins.ready().map_or(&[][..], Vec::as_slice);
            let rows = skins.iter().map(|(installed, _)| Row::new(&installed.name));
            let selected = skins
                .iter()
                .position(|(installed, _)| installed.id == settings.skin);
            let list = List {
                rows: rows.collect(),
                selected,
                ..List::default()
            };
            ui.list("skins", Rect::new(15.0, 214.0, 354.0, 74.0), list);
            ui.paragraph(15.0, 294.0, 354.0, 2, cx.t("look.skins_note"));
            let gtk = settings.gtk != Some(false);
            ui.check("gtk", 15.0, 330.0, cx.t("look.gtk"), gtk);
            return;
        }
        ui.text(15.0, 196.0, 60.0, cx.t("look.mode"));
        let dark = settings.mode == ColorMode::Dark;
        ui.radio(Id("mode", 0), 80.0, 196.0, cx.t("look.light"), !dark);
        ui.radio(Id("mode", 1), 160.0, 196.0, cx.t("look.dark"), dark);
        ui.check(
            "transparency",
            240.0,
            196.0,
            cx.t("look.transparency"),
            settings.transparency,
        );
        ui.group(15.0, 220.0, 354.0, 126.0, cx.t("look.accent"));
        ui.radio(
            "own",
            27.0,
            240.0,
            cx.t("look.skin_accent"),
            settings.accent.is_empty(),
        );
        for (index, name) in ACCENTS.iter().enumerate() {
            let Ok(paint) = name.parse::<Color>() else {
                continue;
            };
            let x = 27.0 + (SWATCH + 3.0) * (index % 12) as f32;
            let y = 260.0 + (SWATCH - 2.0) * (index / 12) as f32;
            let chosen = settings.accent == *name;
            let border = if chosen { color::BLACK } else { color::FIELD_BORDER };
            let width = if chosen { 2.0 } else { 1.0 };
            let swatch = Node::space(0.0, 0.0).style(Style::fill(paint).border(width, border));
            ui.add(
                Id("accent", index as u32),
                Rect::new(x, y, SWATCH, SWATCH - 5.0),
                Kind::Canvas(swatch),
            );
        }
        ui.text(27.0, 313.0, 130.0, cx.t("look.other_color"));
        ui.field("custom", 160.0, 310.0, 80.0, &self.custom, false);
        let typed = self.custom.parse::<Color>().ok();
        if let Some(paint) = typed {
            let style = Style::fill(paint).border(1.0, color::FIELD_BORDER);
            let sample = Kind::Element(Node::space(0.0, 0.0).style(style));
            ui.add("", Rect::new(248.0, 310.0, 21.0, 21.0), sample);
        } else if !self.custom.is_empty() {
            ui.text(248.0, 313.0, 118.0, "#rrggbb");
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let settings = &mut self.draft.value;
        match (id.0, value) {
            ("skins", Value::Pick(row)) => {
                let skins = cx.data.skins.ready();
                if let Some((installed, _)) = skins.and_then(|skins| skins.get(row)) {
                    settings.skin.clone_from(&installed.id);
                }
                return;
            }
            ("gtk", Value::On(on)) => {
                // Sin valor los cambia, salvo dentro de otro escritorio.
                settings.gtk = (!on).then_some(false);
                return;
            }
            ("mode", _) => {
                settings.mode = if id.1 == 1 {
                    ColorMode::Dark
                } else {
                    ColorMode::Light
                };
            }
            ("transparency", Value::On(on)) => settings.transparency = on,
            ("own", _) => {
                settings.accent.clear();
                self.custom.clear();
            }
            ("accent", Value::Down(..) | Value::Press) => {
                if let Some(name) = ACCENTS.get(id.1 as usize) {
                    settings.accent = (*name).to_owned();
                    self.custom = settings.accent.clone();
                }
            }
            ("accent", Value::Step(x, y)) => {
                let next = id.1 as i32 + x + 12 * y;
                if (0..ACCENTS.len() as i32).contains(&next) {
                    cx.act(Action::Focus(Id("accent", next as u32)));
                }
                return;
            }
            ("custom", Value::Text(text)) => {
                self.custom = text;
                // La opacidad la da la transparencia: el color va entero.
                if self.custom.len() == 7 && self.custom.parse::<Color>().is_ok() {
                    settings.accent = self.custom.to_lowercase();
                }
            }
            _ => return,
        }
        self.changed_look(cx);
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.draft.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let settings = self.draft.value.clone();
        cx.configure(|config| config.appearance = settings);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.draft.sync(&cx.config.appearance);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_accent_is_a_color() {
        assert!(ACCENTS.iter().all(|name| name.parse::<Color>().is_ok()));
    }
}
