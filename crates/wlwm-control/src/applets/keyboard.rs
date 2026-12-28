//! Repetición y distribuciones del teclado.

use wlwm_config::Keyboard as Settings;
use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, Kind, List, Row, Ui, Value},
    data::{Found, Layout, Need},
    dialogs::Pages,
    view::{Action, Cx, Draft},
};

/// Esperas y repeticiones por segundo de cada posición.
const DELAYS: [u16; 4] = [1000, 750, 500, 250];
const RATES: [u16; 11] = [0, 2, 5, 8, 12, 16, 20, 25, 30, 40, 50];
/// xkb admite cuatro a la vez.
const MAX_LAYOUTS: usize = 4;

pub struct Keyboard {
    draft: Draft<Settings>,
    test: String,
    selected: usize,
    /// La que se va a agregar.
    adding: Option<usize>,
}

/// Posición más cercana a `value`.
fn nearest(values: &[u16], value: u16) -> i32 {
    let distances = values.iter().enumerate();
    let near = distances.min_by_key(|(_, other)| other.abs_diff(value));
    near.map_or(0, |(index, _)| index as i32)
}

/// Pares de distribución y variante. Sin ninguna elegida vale la del sistema, que es la que usa el
/// compositor: agregar otra no puede dejar sin la primera.
fn chosen(settings: &Settings) -> Vec<(String, String)> {
    if settings.layout.trim().is_empty() {
        let default = std::env::var("XKB_DEFAULT_LAYOUT").ok();
        let default = default.filter(|layout| !layout.trim().is_empty());
        return chosen(&Settings {
            layout: default.unwrap_or_else(|| "us".into()),
            variant: std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_default(),
            ..settings.clone()
        });
    }
    let mut variants = settings.variant.split(',').map(str::trim);
    settings
        .layout
        .split(',')
        .map(str::trim)
        .filter(|layout| !layout.is_empty())
        .map(|layout| (layout.to_owned(), variants.next().unwrap_or_default().to_owned()))
        .collect()
}

fn store(settings: &mut Settings, layouts: &[(String, String)]) {
    let join = |pick: fn(&(String, String)) -> &str| {
        let parts: Vec<&str> = layouts.iter().map(pick).collect();
        parts.join(",")
    };
    settings.layout = join(|(layout, _)| layout);
    let variants = join(|(_, variant)| variant);
    settings.variant = if variants.chars().all(|c| c == ',') {
        String::new()
    } else {
        variants
    };
}

fn name(layouts: &[Layout], (layout, variant): &(String, String)) -> String {
    let known = layouts
        .iter()
        .find(|other| other.layout == *layout && other.variant == *variant);
    let code = if variant.is_empty() {
        layout.clone()
    } else {
        format!("{layout}, {variant}")
    };
    known.map_or(code, |known| known.name.clone())
}

impl Keyboard {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            draft: Draft::new(cx.config.keyboard.clone()),
            test: String::new(),
            selected: 0,
            adding: None,
        }
    }
}

impl Pages for Keyboard {
    fn applet(&self) -> Applet {
        Applet::Keyboard
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Layouts]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["keys.speed", "keys.layouts"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        let settings = &self.draft.value;
        if tab == "keys.speed" {
            ui.group(15.0, 12.0, 356.0, 238.0, cx.t("keys.repeat"));
            for (index, (id, name, ends, value, most)) in [
                (
                    "delay",
                    "keys.delay",
                    ["keys.long", "keys.short"],
                    nearest(&DELAYS, settings.repeat_delay),
                    DELAYS.len(),
                ),
                (
                    "rate",
                    "keys.rate",
                    ["keys.never", "keys.fast"],
                    nearest(&RATES, settings.repeat_rate),
                    RATES.len(),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 45.0 + 75.0 * index as f32;
                let icon = ui.icons.find(Applet::Keyboard.icons(), None, 32, ui.scale);
                if index == 0 {
                    ui.image(Rect::new(32.0, 46.0, 32.0, 32.0), icon);
                }
                ui.text(88.0, y, 200.0, cx.t(name));
                ui.text(88.0, y + 22.0, 40.0, cx.t(ends[0]));
                ui.slider(id, 125.0, y + 22.0, 190.0, value, most as i32 - 1);
                ui.text(319.0, y + 22.0, 48.0, cx.t(ends[1]));
            }
            ui.text(36.0, 187.0, 334.0, cx.t("keys.test"));
            // Un renglón más alto que los demás campos, como en XP.
            let field = Kind::Field {
                text: self.test.clone(),
                password: false,
                bare: false,
            };
            ui.add("test", Rect::new(36.0, 205.0, 314.0, 23.0), field);
            return;
        }
        let known = cx.data.layouts.ready().map_or(&[][..], Vec::as_slice);
        let layouts = chosen(settings);
        ui.group(15.0, 12.0, 356.0, 190.0, cx.t("keys.installed"));
        ui.paragraph(24.0, 32.0, 336.0, 2, cx.t("keys.installed_note"));
        let rows = layouts.iter().map(|layout| Row::new(name(known, layout)));
        self.selected = self.selected.min(layouts.len().saturating_sub(1));
        let list = List {
            rows: rows.collect(),
            selected: (!layouts.is_empty()).then_some(self.selected),
            ..List::default()
        };
        ui.list("layouts", Rect::new(24.0, 68.0, 246.0, 122.0), list);
        if layouts.is_empty() {
            ui.enable(false);
            ui.text(32.0, 73.0, 230.0, cx.t("keys.system_layout"));
        }
        ui.enable(!layouts.is_empty());
        ui.button("remove", 280.0, 68.0, 80.0, cx.t("keys.remove"));
        ui.enable(self.selected > 0);
        ui.button("raise", 280.0, 96.0, 80.0, cx.t("keys.raise"));
        ui.enable(self.selected + 1 < layouts.len());
        ui.button("lower", 280.0, 124.0, 80.0, cx.t("keys.lower"));
        ui.enable(true);
        ui.group(15.0, 212.0, 356.0, 60.0, cx.t("keys.add_layout"));
        let names = known.iter().map(|layout| layout.name.clone()).collect();
        ui.combo("known", 24.0, 234.0, 246.0, names, self.adding);
        ui.enable(self.adding.is_some() && layouts.len() < MAX_LAYOUTS);
        ui.button("add", 280.0, 233.0, 80.0, cx.t("keys.add"));
        ui.enable(true);
        let shortcut = if known.is_empty() && matches!(cx.data.layouts, Found::Ready(_)) {
            "keys.no_list"
        } else {
            "keys.shortcut"
        };
        ui.paragraph(24.0, 284.0, 336.0, 2, cx.t(shortcut));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let settings = &mut self.draft.value;
        let mut layouts = chosen(settings);
        let at = self.selected;
        match (id.0, value) {
            ("delay", Value::Number(value)) => {
                if let Some(delay) = DELAYS.get(value as usize) {
                    settings.repeat_delay = *delay;
                }
                return;
            }
            ("rate", Value::Number(value)) => {
                if let Some(rate) = RATES.get(value as usize) {
                    settings.repeat_rate = *rate;
                }
                return;
            }
            ("test", Value::Text(text)) => {
                self.test = text;
                return;
            }
            ("layouts", Value::Pick(row)) => {
                self.selected = row;
                return;
            }
            ("known", Value::Pick(row)) => {
                self.adding = Some(row);
                return;
            }
            ("remove", _) if at < layouts.len() => {
                layouts.remove(at);
            }
            ("raise", _) if at > 0 && at < layouts.len() => {
                layouts.swap(at, at - 1);
                self.selected -= 1;
            }
            ("lower", _) if at + 1 < layouts.len() => {
                layouts.swap(at, at + 1);
                self.selected += 1;
            }
            ("add", _) => {
                let known = cx.data.layouts.ready();
                let layout = self.adding.and_then(|row| known?.get(row));
                if let Some(layout) = layout {
                    let new = (layout.layout.clone(), layout.variant.clone());
                    if let Some(same) = layouts.iter().position(|other| *other == new) {
                        self.selected = same;
                    } else if layouts.len() < MAX_LAYOUTS {
                        layouts.push(new);
                        self.selected = layouts.len() - 1;
                    }
                    cx.act(Action::Reveal("layouts".into(), self.selected));
                }
            }
            _ => return,
        }
        store(settings, &layouts);
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.draft.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let settings = self.draft.value.clone();
        cx.configure(|config| config.keyboard = settings);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.draft.sync(&cx.config.keyboard);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_keep_their_variants() {
        let mut settings = Settings {
            layout: "latam, us".into(),
            variant: ",intl".into(),
            ..Settings::default()
        };
        let mut layouts = chosen(&settings);
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(layouts, [pair("latam", ""), pair("us", "intl")]);
        layouts.swap(0, 1);
        store(&mut settings, &layouts);
        assert_eq!(
            (settings.layout.as_str(), settings.variant.as_str()),
            ("us,latam", "intl,")
        );
        store(&mut settings, &layouts[1..]);
        assert_eq!(
            (settings.layout.as_str(), settings.variant.as_str()),
            ("latam", "")
        );
        assert_eq!(nearest(&DELAYS, 600), 2);
        assert_eq!(nearest(&RATES, 33), 8);
    }
}
