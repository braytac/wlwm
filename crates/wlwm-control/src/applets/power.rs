//! Cuándo se apagan las pantallas y se suspende el equipo, y qué hacen el botón y la tapa.

use wlwm_config::{Power as Settings, PowerAction};
use wlwm_system::battery::State;
use wlwm_ui::{Rect, Style};

use crate::{
    applets::Applet,
    art::color,
    control::{Id, Kind, Ui, Value, fill, label},
    data::{Found, Need},
    dialogs::Pages,
    view::{Cx, Draft},
};

/// Minutos que se ofrecen; 0 es nunca.
const TIMES: [u16; 16] = [1, 2, 3, 5, 10, 15, 20, 25, 30, 45, 60, 120, 180, 240, 300, 0];
const ACTIONS: [(PowerAction, &str); 4] = [
    (PowerAction::System, "power.by_system"),
    (PowerAction::Nothing, "power.nothing"),
    (PowerAction::Suspend, "power.suspend"),
    (PowerAction::ShutDown, "power.shut_down"),
];

pub struct Power {
    draft: Draft<Settings>,
}

/// Los tiempos que se ofrecen, con el que está guardado aunque no sea uno de ellos.
pub fn times(now: u16) -> Vec<u16> {
    let mut times = TIMES.to_vec();
    if !times.contains(&now) {
        let at = times.iter().position(|time| *time > now || *time == 0);
        times.insert(at.unwrap_or(times.len()), now);
    }
    times
}

pub fn time_name(minutes: u16, cx: &Cx) -> String {
    match minutes {
        0 => cx.t("power.never").to_owned(),
        1 => cx.t("power.one_minute").to_owned(),
        60 => cx.t("power.one_hour").to_owned(),
        time if time > 60 && time % 60 == 0 => cx.texts.with("power.hours", &(time / 60).to_string()),
        time => cx.texts.with("power.minutes", &time.to_string()),
    }
}

impl Power {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            draft: Draft::new(cx.config.power),
        }
    }

    /// Los cuatro tiempos, en el orden de sus listas.
    fn time(&mut self, index: u32) -> &mut u16 {
        let settings = &mut self.draft.value;
        match index {
            0 => &mut settings.screen_off,
            1 => &mut settings.suspend,
            2 => &mut settings.screen_off_battery,
            _ => &mut settings.suspend_battery,
        }
    }
}

impl Pages for Power {
    fn applet(&self) -> Applet {
        Applet::Power
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Battery]
    }

    fn tabs(&self, cx: &Cx) -> Vec<&'static str> {
        let mut tabs = vec!["power.times", "power.advanced"];
        if cx.data.battery.ready().is_some() {
            tabs.push("power.meter");
        }
        tabs
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        let battery = cx.data.battery.ready();
        let icon = ui.icons.find(Applet::Power.icons(), None, 32, ui.scale);
        ui.image(Rect::new(16.0, 14.0, 32.0, 32.0), icon);
        match tab {
            "power.times" => {
                ui.paragraph(63.0, 14.0, 306.0, 3, cx.t("power.note"));
                let columns: &[(f32, f32, u32)] = if battery.is_some() {
                    &[(135.0, 110.0, 0), (252.0, 110.0, 2)]
                } else {
                    &[(141.0, 221.0, 0)]
                };
                let height = if battery.is_some() { 108.0 } else { 86.0 };
                ui.group(15.0, 66.0, 356.0, height, cx.t("power.settings"));
                let mut y = 88.0;
                if battery.is_some() {
                    ui.text(135.0, y, 110.0, cx.t("power.plugged"));
                    ui.text(252.0, y, 110.0, cx.t("power.on_battery"));
                    y += 20.0;
                }
                for (row, name) in ["power.screens", "power.sleep"].into_iter().enumerate() {
                    let y = y + 29.0 * row as f32;
                    ui.text(25.0, y + 3.0, 110.0, cx.t(name));
                    for (x, width, first) in columns {
                        let index = first + row as u32;
                        let now = *self.time(index);
                        let times = times(now);
                        let names = times.iter().map(|time| time_name(*time, cx)).collect();
                        let at = times.iter().position(|time| *time == now);
                        ui.combo(Id("time", index), *x, y, *width, names, at);
                    }
                }
            }
            "power.advanced" => {
                ui.paragraph(63.0, 14.0, 306.0, 2, cx.t("power.advanced_note"));
                let settings = &self.draft.value;
                let mut rows = vec![("button", "power.button", settings.button)];
                // Sin batería no es una portátil.
                if battery.is_some() {
                    rows.push(("lid", "power.lid", settings.lid));
                }
                let height = 34.0 + 48.0 * rows.len() as f32;
                ui.group(15.0, 66.0, 356.0, height - 8.0, cx.t("power.buttons"));
                for (index, (id, name, action)) in rows.into_iter().enumerate() {
                    let y = 88.0 + 48.0 * index as f32;
                    ui.text(25.0, y, 336.0, cx.t(name));
                    let names = ACTIONS.map(|(_, name)| cx.t(name).to_owned()).to_vec();
                    let at = ACTIONS.iter().position(|(other, _)| *other == action);
                    ui.combo(id, 25.0, y + 17.0, 336.0, names, at);
                }
            }
            _ => {
                let Some(battery) = battery else {
                    return;
                };
                ui.paragraph(63.0, 14.0, 306.0, 2, cx.t("power.meter_note"));
                ui.group(15.0, 66.0, 356.0, 100.0, cx.t("power.state"));
                let source = match battery.state {
                    State::Discharging => "power.using_battery",
                    State::Charging => "power.charging",
                    State::Full => "power.using_mains",
                };
                ui.text(25.0, 88.0, 336.0, cx.t(source));
                let area = Rect::new(25.0, 110.0, 280.0, 17.0);
                let style = Style::fill(color::WHITE).border(1.0, color::FIELD_BORDER);
                ui.add(
                    "",
                    area,
                    Kind::Element(wlwm_ui::Node::space(0.0, 0.0).style(style)),
                );
                // Bloques, como las barras de avance de XP.
                let blocks = (f32::from(battery.percent.min(100)) / 100.0 * 34.0).round() as usize;
                let pieces = (0..blocks).map(|index| {
                    let x = 2.0 + 8.0 * index as f32;
                    fill(Rect::new(x, 2.0, 6.0, 13.0), color::PROGRESS)
                });
                ui.add("", area, Kind::Element(wlwm_ui::Node::stack(pieces.collect())));
                let percent = label(format!("{} %", battery.percent), color::BLACK);
                ui.label(Rect::new(314.0, 111.0, 50.0, 15.0), percent);
                if let Some(minutes) = battery.minutes {
                    let time = format!("{}:{:02}", minutes / 60, minutes % 60);
                    let text = if battery.state == State::Charging {
                        "power.to_full"
                    } else {
                        "power.to_empty"
                    };
                    ui.text(25.0, 138.0, 336.0, &cx.texts.with(text, &time));
                }
            }
        }
        if matches!(cx.data.battery, Found::Waiting) && tab == "power.times" {
            ui.text(15.0, 160.0, 354.0, cx.t("power.asking"));
        }
    }

    fn event(&mut self, id: Id, value: Value, _: &mut Cx) {
        let Value::Pick(row) = value else {
            return;
        };
        match id.0 {
            "time" => {
                let now = self.time(id.1);
                if let Some(time) = times(*now).get(row) {
                    *now = *time;
                }
            }
            "button" | "lid" => {
                if let Some((action, _)) = ACTIONS.get(row) {
                    let settings = &mut self.draft.value;
                    if id.0 == "lid" {
                        settings.lid = *action;
                    } else {
                        settings.button = *action;
                    }
                }
            }
            _ => {}
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.draft.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let settings = self.draft.value;
        cx.configure(|config| config.power = settings);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.draft.sync(&cx.config.power);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_from_the_file_is_offered_in_order() {
        assert_eq!(times(15), TIMES);
        let with = times(7);
        assert_eq!(with[3..6], [5, 7, 10]);
        assert_eq!(times(900)[14..], [300, 900, 0]);
    }
}
