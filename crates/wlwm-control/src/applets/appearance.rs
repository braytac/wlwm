//! Skin, claro u oscuro, color de énfasis y transparencia.

use wlwm_config::{Appearance as Settings, ColorMode};
use wlwm_theme::{Alignment, Color, Fill, Look, Mode, Skin};
use wlwm_ui::{Align, Label, Node, Rect, Style};
use wlwm_xdg::themes::Theme;

use crate::{
    applets::Applet,
    art::color,
    control::{Element, Id, Kind, List, Row, Ui, Value, fill, place},
    data::{Need, Palette, Preview},
    dialogs::{Pages, monitor},
    view::{Action, Cx, Draft},
    worker::{Request, SAMPLE},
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
    /// Temas de los que se pidieron íconos de muestra.
    asked: Vec<String>,
    /// Se eligió una apariencia, aunque sea la que ya estaba: al aplicar se buscan sus íconos.
    picked: bool,
    /// Cuántos temas de íconos se estaban descargando.
    fetching: usize,
}

impl Appearance {
    pub fn new(cx: &mut Cx) -> Self {
        let settings = cx.config.appearance.clone();
        cx.act(Action::Ask(Request::Skins(Look::from(&settings))));
        cx.act(Action::Ask(Request::Themes));
        ask_wallpaper(cx, &settings.skin);
        Self {
            custom: settings.accent.clone(),
            draft: Draft::new(settings),
            asked: Vec::new(),
            picked: false,
            fetching: cx.data.fetching.len(),
        }
    }

    fn skin<'a>(&self, cx: &'a Cx) -> Option<&'a Skin> {
        let skins = cx.data.skins.ready()?;
        let mut skins = skins.iter();
        let (_, skin) = skins.find(|(installed, _)| installed.id == self.draft.value.skin)?;
        Some(skin)
    }

    /// Pide los íconos de muestra si cambió de qué temas salen.
    fn ask_samples(&mut self, cx: &mut Cx) {
        let Some(skin) = self.skin(cx) else { return };
        if self.asked != skin.themes.icons {
            self.asked.clone_from(&skin.themes.icons);
            cx.act(Action::Ask(Request::Samples(self.asked.clone())));
        }
    }

    /// Lista de temas. La primera fila deja elegir a la skin.
    fn themes(&self, ui: &mut Ui, cx: &Cx, id: &'static str, themes: &[&Theme], chosen: &str) {
        let mut rows = vec![Row::new(cx.t("look.skin_theme"))];
        rows.extend(themes.iter().map(|theme| Row::new(&theme.name)));
        let selected = match themes.iter().position(|theme| theme.id == chosen) {
            Some(index) => Some(index + 1),
            None => chosen.is_empty().then_some(0),
        };
        let list = List {
            rows: rows.into(),
            selected,
            ..List::default()
        };
        ui.list(id, Rect::new(15.0, 32.0, 354.0, 172.0), list);
    }

    fn icon_page(&self, ui: &mut Ui, cx: &Cx) {
        ui.text(15.0, 14.0, 354.0, cx.t("look.icon_theme"));
        let themes = cx.data.themes.ready();
        let icons: Vec<&Theme> = themes.map_or(Vec::new(), |themes| themes.icons.iter().collect());
        self.themes(ui, cx, "icon_themes", &icons, &self.draft.value.icon_theme);
        ui.group(15.0, 214.0, 354.0, 66.0, cx.t("look.sample"));
        let images = cx.data.samples.as_ref().map_or(&[][..], |(_, images)| images);
        for (index, image) in images.iter().enumerate() {
            if let Some(image) = image {
                let size = SAMPLE as f32;
                let rect = Rect::new(30.0 + 42.0 * index as f32, 234.0, size, size);
                ui.add("", rect, Kind::Element(Node::image(image.clone())));
            }
        }
        ui.paragraph(15.0, 290.0, 354.0, 3, cx.t("look.icon_note"));
    }

    fn gtk_page(&self, ui: &mut Ui, cx: &Cx) {
        let settings = &self.draft.value;
        ui.text(15.0, 14.0, 354.0, cx.t("look.gtk_theme"));
        let themes = cx.data.themes.ready().map_or(&[][..], |themes| &themes.gtk);
        let list: Vec<&Theme> = themes.iter().map(|(theme, _)| theme).collect();
        self.themes(ui, cx, "gtk_themes", &list, &settings.gtk_theme);
        ui.group(15.0, 214.0, 354.0, 66.0, cx.t("look.sample"));
        // El primero instalado de los que pide la skin, con el elegido adelante.
        let wanted = self.skin(cx).map_or(&[][..], |skin| &skin.themes.gtk);
        let used = wanted
            .iter()
            .find_map(|id| themes.iter().find(|(theme, _)| theme.id == *id));
        match used {
            Some((_, Some(palette))) => program(ui, *palette, cx.t("look.sample_text")),
            Some((theme, None)) => ui.text(30.0, 240.0, 320.0, &theme.name),
            None => {}
        }
        ui.paragraph(15.0, 288.0, 354.0, 2, cx.t("look.gtk_note"));
        ui.enable(settings.gtk != Some(false));
        ui.check(
            "animations",
            15.0,
            326.0,
            cx.t("look.animations"),
            settings.animations,
        );
        ui.enable(true);
    }

    fn preview(&self, cx: &Cx) -> Element {
        let wallpaper = cx.data.preview.as_ref().and_then(|(_, image)| image.clone());
        let mut parts = Vec::new();
        if let Some(image) = wallpaper {
            parts.push(place(SCREEN, Node::image(image)));
        }
        if let Some(skin) = self.skin(cx) {
            desktop(skin, &mut parts);
        }
        Node::stack(parts)
    }

    fn changed_look(&self, cx: &mut Cx) {
        cx.act(Action::Ask(Request::Skins(Look::from(&self.draft.value))));
    }
}

/// Un programa en miniatura con los colores de un tema de GTK.
fn program(ui: &mut Ui, palette: Palette, sample: &str) {
    let (width, height) = (320.0, 34.0);
    let line = palette.text.faded(0.3);
    let label = |color| Label::new(sample, color).align(Align::Center).size(11);
    let boxed = |rect: Rect, paint: Color, text: Color| {
        let node = Node::label(label(text)).style(Style::fill(paint).border(1.0, line).radius(3));
        place(rect, node)
    };
    let parts = vec![
        fill(Rect::new(0.0, 0.0, width, height), palette.background),
        boxed(Rect::new(8.0, 6.0, 96.0, 22.0), palette.field, palette.text),
        boxed(
            Rect::new(112.0, 6.0, 96.0, 22.0),
            palette.selection,
            palette.selection.readable(),
        ),
        boxed(
            Rect::new(216.0, 6.0, 96.0, 22.0),
            palette.background,
            palette.text,
        ),
    ];
    let rect = Rect::new(32.0, 234.0, width, height);
    ui.add("", rect, Kind::Element(Node::stack(parts)));
}

const SCREEN: Rect = Rect::new(0.0, 0.0, 173.0, 121.0);

/// Pide el fondo del escritorio con esa skin, al tamaño de la vista previa.
pub fn ask_wallpaper(cx: &mut Cx, skin: &str) {
    let desktop = &cx.config.desktop;
    cx.act(Action::Ask(Request::Preview(Preview {
        path: desktop.wallpaper.clone(),
        skin: skin.to_owned(),
        fit: desktop.fit,
        // El doble, para que se vea bien en una pantalla de mucha densidad.
        pixels: (346, 242),
    })));
}

/// Un escritorio en miniatura con los colores, las esquinas y las medidas de la skin.
fn desktop(skin: &Skin, parts: &mut Vec<((f32, f32), Element)>) {
    let colors = &skin.colors;
    let fills = &skin.fills;
    // Con botón inicio propio, también el marco y el menú tienen partes de distinto color.
    let classic = skin.taskbar.start.is_some();
    let mut boxed = |rect: Rect, paint: Fill, radius: i32| {
        let style = Style::fill(paint).border(0.5, colors.panel_border).radius(radius);
        parts.push(place(rect, Node::space(0.0, 0.0).style(style)));
    };
    let rounded = |radius: i32| (radius as f32 / 3.0).round() as i32;
    let bar = (skin.taskbar.height as f32 / 4.0).round();
    let top = SCREEN.height - bar;
    boxed(
        Rect::new(74.0, 16.0, 86.0, 62.0),
        fills.window_title_background,
        rounded(skin.radius.window),
    );
    if classic {
        boxed(
            Rect::new(76.0, 28.0, 82.0, 48.0),
            colors.panel_background.into(),
            0,
        );
    }
    let gap = if skin.radius.window > 0 { 3.0 } else { 0.0 };
    let centered = skin.taskbar.alignment == Alignment::Center;
    let left = if centered { 56.0 } else { 0.0 };
    boxed(
        Rect::new(left, top - 58.0 - gap, 62.0, 58.0),
        colors.panel_background.into(),
        rounded(skin.radius.panel),
    );
    if classic {
        let right = if fills.start_places.is_clear() {
            fills.start_frame
        } else {
            fills.start_places
        };
        boxed(Rect::new(left + 34.0, top - 58.0, 28.0, 58.0), right, 0);
    }
    let mut block = |x: f32, y: f32, width: f32, height: f32, paint: Fill| {
        parts.push(fill(Rect::new(x, y, width, height), paint));
    };
    // Título y texto de la ventana.
    block(80.0, 22.0, 26.0, 2.0, colors.window_title_text.into());
    for (index, x) in [140.0, 146.0, 152.0].into_iter().enumerate() {
        let paint = if index == 2 {
            colors.close_button_hover
        } else {
            colors.window_title_text
        };
        block(x, 21.0, 3.0, 3.0, paint.into());
    }
    for (index, width) in [66.0, 58.0, 62.0, 40.0].into_iter().enumerate() {
        let y = 34.0 + 7.0 * index as f32;
        let paint = if classic {
            colors.panel_text_secondary
        } else {
            colors.window_title_text_inactive
        };
        block(82.0, y, width, 1.5, paint.into());
    }
    block(134.0, 66.0, 18.0, 7.0, colors.accent.into());
    // Mosaicos o anclados del menú.
    for row in 0..if classic { 0 } else { 3 } {
        for column in 0..3 {
            let x = left + 22.0 + 12.0 * column as f32;
            let y = top - gap - 52.0 + 12.0 * row as f32;
            block(x, y, 10.0, 10.0, colors.tile_background.into());
        }
    }
    for row in 0..5 {
        let y = top - gap - 52.0 + 8.0 * row as f32;
        block(left + 5.0, y, 12.0, 2.0, colors.panel_text_secondary.into());
    }
    block(0.0, top, SCREEN.width, bar, fills.taskbar_background);
    if classic {
        block(0.0, top, 2.6 * bar, bar, fills.start_button);
    }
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
        block(x, top + (bar - side) / 2.0, side, side, paint.into());
        if index == 3 {
            block(
                x - 1.0,
                top + bar - 1.0,
                side + 2.0,
                1.0,
                colors.taskbar_indicator.into(),
            );
        }
    }
    block(
        152.0,
        top + bar / 2.0 - 2.0,
        14.0,
        1.0,
        colors.taskbar_text.into(),
    );
    block(
        152.0,
        top + bar / 2.0 + 1.0,
        14.0,
        1.0,
        colors.taskbar_text.into(),
    );
}

impl Pages for Appearance {
    fn applet(&self) -> Applet {
        Applet::Appearance
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Skins]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["look.themes", "look.colors", "look.icons", "look.gtk_tab"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        match tab {
            "look.icons" => return self.icon_page(ui, cx),
            "look.gtk_tab" => return self.gtk_page(ui, cx),
            _ => {}
        }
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
            let fetching = &cx.data.fetching;
            if fetching.is_empty() {
                ui.paragraph(15.0, 294.0, 354.0, 2, cx.t("look.skins_note"));
            } else {
                let names: Vec<&str> = fetching.iter().map(|id| cx.data.skin_name(id)).collect();
                let text = cx.texts.with("look.fetching", &names.join(", "));
                ui.paragraph(15.0, 294.0, 354.0, 2, &text);
            }
            let gtk = settings.gtk != Some(false);
            ui.check("gtk", 15.0, 330.0, cx.t("look.gtk"), gtk);
            return;
        }
        ui.text(15.0, 196.0, 60.0, cx.t("look.mode"));
        // Una versión de Windows que tuvo un solo modo no deja elegir.
        let skin = self.skin(cx);
        let dark = skin.map_or(settings.mode == ColorMode::Dark, |skin| skin.mode == Mode::Dark);
        ui.enable(skin.is_none_or(|skin| skin.modes.len() > 1));
        ui.radio(Id("mode", 0), 80.0, 196.0, cx.t("look.light"), !dark);
        ui.radio(Id("mode", 1), 160.0, 196.0, cx.t("look.dark"), dark);
        ui.enable(true);
        ui.check(
            "transparency",
            240.0,
            188.0,
            cx.t("look.transparency"),
            settings.transparency,
        );
        ui.enable(settings.transparency);
        ui.check("blur", 255.0, 207.0, cx.t("look.blur"), settings.blur);
        ui.enable(true);
        ui.group(15.0, 226.0, 354.0, 122.0, cx.t("look.accent"));
        ui.radio(
            "own",
            27.0,
            243.0,
            cx.t("look.skin_accent"),
            settings.accent.is_empty(),
        );
        for (index, name) in ACCENTS.iter().enumerate() {
            let Ok(paint) = name.parse::<Color>() else {
                continue;
            };
            let x = 27.0 + (SWATCH + 3.0) * (index % 12) as f32;
            let y = 263.0 + (SWATCH - 2.0) * (index / 12) as f32;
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
        ui.text(27.0, 316.0, 130.0, cx.t("look.other_color"));
        ui.field("custom", 160.0, 313.0, 80.0, &self.custom, false);
        let typed = self.custom.parse::<Color>().ok();
        if let Some(paint) = typed {
            let style = Style::fill(paint).border(1.0, color::FIELD_BORDER);
            let sample = Kind::Element(Node::space(0.0, 0.0).style(style));
            ui.add("", Rect::new(248.0, 313.0, 21.0, 21.0), sample);
        } else if !self.custom.is_empty() {
            ui.text(248.0, 316.0, 118.0, "#rrggbb");
        }
    }

    /// Pudo instalarse un tema con la ventana abierta. Hasta que llega la lista nueva se ve la anterior.
    fn opened(&mut self, tab: &str, cx: &mut Cx) {
        if matches!(tab, "look.icons" | "look.gtk_tab") {
            cx.act(Action::Ask(Request::Themes));
            // La muestra también puede salir del tema recién instalado.
            self.asked.clear();
            self.ask_samples(cx);
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let settings = &mut self.draft.value;
        match (id.0, value) {
            ("skins", Value::Pick(row)) => {
                let skins = cx.data.skins.ready();
                if let Some((installed, _)) = skins.and_then(|skins| skins.get(row)) {
                    settings.skin.clone_from(&installed.id);
                    self.picked = true;
                    ask_wallpaper(cx, &installed.id);
                    // Cada apariencia trae sus íconos. Los elegidos a mano solo vuelven con la que estaba.
                    let saved = &cx.config.appearance;
                    let theme = if installed.id == saved.skin {
                        saved.icon_theme.as_str()
                    } else {
                        ""
                    };
                    if settings.icon_theme == theme {
                        self.ask_samples(cx);
                        return;
                    }
                    settings.icon_theme = theme.to_owned();
                }
            }
            ("icon_themes", Value::Pick(row)) => {
                let theme = row
                    .checked_sub(1)
                    .and_then(|row| cx.data.themes.ready()?.icons.get(row));
                settings.icon_theme = theme.map(|theme| theme.id.clone()).unwrap_or_default();
            }
            ("gtk_themes", Value::Pick(row)) => {
                let theme = row
                    .checked_sub(1)
                    .and_then(|row| cx.data.themes.ready()?.gtk.get(row));
                settings.gtk_theme = theme.map(|(theme, _)| theme.id.clone()).unwrap_or_default();
                if theme.is_some() {
                    // Elegir uno es pedir que se use, también dentro de otro escritorio.
                    settings.gtk = Some(true);
                }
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
            ("blur", Value::On(on)) => {
                settings.blur = on;
                return;
            }
            ("animations", Value::On(on)) => {
                settings.animations = on;
                return;
            }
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
        self.draft.is_dirty() || self.picked
    }

    fn apply(&mut self, cx: &mut Cx) {
        let settings = self.draft.value.clone();
        let picked = std::mem::take(&mut self.picked);
        let changed = settings.icon_theme != cx.config.appearance.icon_theme;
        if (picked || changed) && settings.icon_theme.is_empty() {
            let look = Look::from(&settings);
            cx.act(Action::Ask(Request::FetchIcons(settings.skin.clone(), look)));
        }
        cx.configure(|config| config.appearance = settings);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.draft.sync(&cx.config.appearance);
        let fetching = cx.data.fetching.len();
        if fetching < self.fetching {
            // Puede haber un tema más: cambia la lista, y de dónde sale la muestra.
            cx.act(Action::Ask(Request::Themes));
            self.asked.clear();
        }
        self.fetching = fetching;
        self.ask_samples(cx);
    }
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::seat::keyboard::Keysym;
    use wlwm_theme::Installed;

    use super::*;
    use crate::{
        data::{Data, Found},
        i18n::Texts,
        stage::Stage,
    };

    /// El cuadro con dos apariencias. La primera es la que está puesta.
    fn stage() -> Stage {
        let skins = ["win10", "winxp"].map(|id| {
            let (id, name) = (id.to_owned(), id.to_owned());
            (Installed { id, name }, Skin::builtin(Look::default()))
        });
        let data = Data {
            skins: Found::Ready(skins.to_vec()),
            ..Data::default()
        };
        Stage::applet(Applet::Appearance, data, Texts::new(false))
    }

    /// Skins de las que se pidieron los íconos desde la última vez.
    fn fetched(stage: &mut Stage) -> Vec<String> {
        let actions = std::mem::take(&mut stage.actions);
        let asked = actions.into_iter().filter_map(|action| match action {
            Action::Ask(Request::FetchIcons(id, _)) => Some(id),
            _ => None,
        });
        asked.collect()
    }

    #[test]
    fn applying_a_look_asks_for_its_icons() {
        let mut stage = stage();
        assert!(!stage.is_enabled("apply"));
        // Elegir no descarga nada todavía.
        stage.tab_to("skins");
        stage.key(Keysym::End);
        assert!(fetched(&mut stage).is_empty());
        stage.click_on("apply");
        assert_eq!(fetched(&mut stage), ["winxp"]);
        assert_eq!(stage.config.appearance.skin, "winxp");
        assert!(!stage.is_enabled("apply"));
        // La que ya está, por si la primera vez no se pudo.
        stage.tab_to("skins");
        stage.key(Keysym::End);
        stage.click_on("apply");
        assert_eq!(fetched(&mut stage), ["winxp"]);
    }

    #[test]
    fn a_new_look_drops_the_chosen_icon_theme() {
        let mut stage = stage();
        stage.config.appearance.icon_theme = "Mio".to_owned();
        stage.tab_to("skins");
        // Recorrer la lista y volver no lo pierde.
        stage.key(Keysym::End);
        stage.key(Keysym::Home);
        stage.click_on("apply");
        assert_eq!(stage.config.appearance.icon_theme, "Mio");
        assert!(fetched(&mut stage).is_empty());
        stage.tab_to("skins");
        stage.key(Keysym::End);
        stage.click_on("apply");
        assert_eq!(stage.config.appearance.icon_theme, "");
        assert_eq!(fetched(&mut stage), ["winxp"]);
    }

    #[test]
    fn opening_a_theme_tab_looks_for_new_ones() {
        let mut stage = Stage::applet(Applet::Appearance, Data::default(), Texts::new(false));
        let mut asked_by = |tab| {
            stage.actions.clear();
            stage.click_on(Id("tab", tab));
            let mut asked = stage.actions.iter();
            asked.any(|action| matches!(action, Action::Ask(Request::Themes)))
        };
        assert_eq!(
            [1, 2, 3, 0, 2].map(&mut asked_by),
            [false, true, true, false, true]
        );
    }

    #[test]
    fn every_offered_accent_is_a_color() {
        assert!(ACCENTS.iter().all(|name| name.parse::<Color>().is_ok()));
    }
}
