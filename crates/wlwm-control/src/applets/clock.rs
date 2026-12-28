//! Fecha y hora, zona horaria, ajuste por internet y formato.

use std::{fmt::Write, time::Duration};

use jiff::{
    ToSpan, ZonedDateTime,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use wlwm_config::{Clock as Format, DateOrder, Hours};
use wlwm_system::clock::Request;
use wlwm_ui::{Align, Node, Rect, Style};

use crate::{
    applets::Applet,
    art::color,
    control::{Element, Id, Kind, List, Row, Ui, Value, fill, label, place},
    data::Need,
    dialogs::{Pages, missing},
    services,
    view::{Action, Cx, Draft},
};

const MONTHS: [&str; 12] = [
    "months.january",
    "months.february",
    "months.march",
    "months.april",
    "months.may",
    "months.june",
    "months.july",
    "months.august",
    "months.september",
    "months.october",
    "months.november",
    "months.december",
];
const HOURS: [(Hours, &str); 3] = [
    (Hours::Locale, "clock.as_country"),
    (Hours::TwentyFour, "clock.hours_24"),
    (Hours::Twelve, "clock.hours_12"),
];
const DATES: [(DateOrder, &str); 4] = [
    (DateOrder::Locale, "clock.as_country"),
    (DateOrder::DayFirst, "clock.day_first"),
    (DateOrder::MonthFirst, "clock.month_first"),
    (DateOrder::YearFirst, "clock.year_first"),
];
/// Años que admite el reloj del equipo sin sorpresas.
const YEARS: (i32, i32) = (1980, 2099);
/// Tamaño de un día en el calendario, y dónde empieza el primero.
const DAY: (f32, f32) = (22.0, 18.0);
const FIRST: (f32, f32) = (4.0, 22.0);

pub struct Clock {
    /// Fecha y hora elegidas, si se tocaron. Mientras tanto el reloj no avanza.
    moment: Option<DateTime>,
    zone: Option<String>,
    automatic: Option<bool>,
    format: Draft<Format>,
    /// Estados Unidos empieza la semana en domingo y escribe el mes primero.
    american: bool,
}

/// La zona elegida, si ya se leyeron.
fn find_zone(cx: &Cx, id: &str) -> Option<TimeZone> {
    let zones = cx.data.zones.ready()?;
    let found = zones.iter().find(|zone| zone.id == id)?;
    Some(found.zone.clone())
}

/// Columna del primer día del mes.
fn lead(date: Date, american: bool) -> i32 {
    let weekday = date.first_of_month().weekday();
    let column = if american {
        weekday.to_sunday_zero_offset()
    } else {
        weekday.to_monday_zero_offset()
    };
    column.into()
}

/// El mismo día en otro mes o año, o el último si no lo tiene.
fn moved(moment: DateTime, year: i16, month: i8) -> Option<DateTime> {
    let first = Date::new(year, month, 1).ok()?;
    let date = first
        .with()
        .day(moment.day().min(first.days_in_month()))
        .build()
        .ok()?;
    Some(date.to_datetime(moment.time()))
}

/// Agujas y marcas, dibujo propio con los colores de XP. Mide 134 de lado.
fn face(moment: DateTime) -> String {
    let mut body = String::new();
    for mark in 0..60 {
        let angle = f32::from(mark as u8) * 6.0_f32.to_radians();
        let (x, y) = (67.0 + 61.0 * angle.sin(), 67.0 - 61.0 * angle.cos());
        let _ = if mark % 5 == 0 {
            write!(
                body,
                r##"<rect x="{:.1}" y="{:.1}" width="4" height="4" fill="#008080"/><path d="M{:.1} {:.1}h4v-4" fill="none" stroke="#000"/>"##,
                x - 2.0,
                y - 2.0,
                x - 2.0,
                y + 2.0
            )
        } else {
            write!(
                body,
                r##"<rect x="{:.1}" y="{:.1}" width="1.5" height="1.5" fill="#a9a9a9"/>"##,
                x - 0.7,
                y - 0.7
            )
        };
    }
    let (hour, minute, second) = (
        f32::from(moment.hour()),
        f32::from(moment.minute()),
        f32::from(moment.second()),
    );
    let hands = [
        ((hour + minute / 60.0) * 30.0, 36.0, 4.0),
        ((minute + second / 60.0) * 6.0, 48.0, 3.0),
    ];
    for (angle, length, width) in hands {
        let _ = write!(
            body,
            r##"<path transform="rotate({angle:.1} 67 67)" d="M67 {:.1}l{width} {:.1}-{width} 9-{width}-9z" fill="#008080" stroke="#004b4b" stroke-width=".6"/>"##,
            67.0 - length,
            length
        );
    }
    let _ = write!(
        body,
        r##"<path transform="rotate({:.1} 67 67)" d="M67 78V20" stroke="#000"/>"##,
        second * 6.0
    );
    body
}

impl Clock {
    pub fn new(cx: &mut Cx) -> Self {
        if cx.data.clock.ready().is_some() {
            cx.act(Action::Service(services::Request::Refresh(Need::Clock)));
        }
        let country = ["LC_ALL", "LC_TIME", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
        Self {
            moment: None,
            zone: None,
            automatic: None,
            format: Draft::new(cx.config.clock),
            american: country.is_some_and(|country| country.starts_with("en_US")),
        }
    }

    fn zone_id<'a>(&'a self, cx: &'a Cx) -> &'a str {
        let saved = cx.data.clock.ready().map_or("", |clock| clock.zone.as_str());
        self.zone.as_deref().unwrap_or(saved)
    }

    /// Lo que marca el reloj.
    fn now(&self, cx: &Cx) -> DateTime {
        self.moment.unwrap_or_else(|| {
            let now = ZonedDateTime::now();
            match find_zone(cx, self.zone_id(cx)) {
                Some(zone) => now.with_time_zone(zone).datetime(),
                None => now.datetime(),
            }
        })
    }

    fn is_automatic(&self, cx: &Cx) -> bool {
        let saved = cx.data.clock.ready().is_some_and(|clock| clock.automatic);
        self.automatic.unwrap_or(saved)
    }

    fn calendar(&self, moment: DateTime, enabled: bool, cx: &Cx) -> Element {
        let (width, height) = (160.0, 129.0);
        let paper = Style::fill(color::WHITE).border(1.0, color::FIELD_BORDER);
        let mut parts = vec![
            place(
                Rect::new(0.0, 0.0, width, height),
                Node::space(0.0, 0.0).style(paper),
            ),
            fill(Rect::new(1.0, 1.0, width - 2.0, 19.0), color::CALENDAR),
        ];
        let cell = |column: i32, y: f32| Rect::new(FIRST.0 + DAY.0 * column as f32, y, DAY.0 - 1.0, 16.0);
        let letters = if self.american {
            "clock.from_sunday"
        } else {
            "clock.from_monday"
        };
        for (column, letter) in cx.t(letters).chars().take(7).enumerate() {
            let text = label(letter, color::BOX_SECOND).align(Align::Center);
            parts.push(place(cell(column as i32, 3.0), Node::label(text)));
        }
        let lead = lead(moment.date(), self.american);
        for day in 1..=moment.date().days_in_month() {
            let index = lead + i32::from(day) - 1;
            let area = cell(index % 7, FIRST.1 + DAY.1 * (index / 7) as f32);
            let chosen = day == moment.day();
            if chosen && enabled {
                parts.push(fill(area, color::SELECTION));
            }
            let ink = match (enabled, chosen) {
                (false, false) => color::DISABLED,
                (true, true) => color::WHITE,
                _ => color::BLACK,
            };
            let text = label(day.to_string(), ink).align(Align::Center);
            parts.push(place(area, Node::label(text)));
        }
        Node::stack(parts)
    }

    fn date_page(&self, ui: &mut Ui, cx: &Cx) {
        let moment = self.now(cx);
        // Con el ajuste automático, el servicio no deja cambiarla.
        let free = cx.data.clock.ready().is_some() && !self.is_automatic(cx);
        ui.group(10.0, 5.0, 183.0, 202.0, cx.t("clock.date"));
        ui.enable(free);
        let months = MONTHS.map(|name| cx.t(name).to_owned()).to_vec();
        ui.combo(
            "month",
            21.0,
            30.0,
            87.0,
            months,
            Some(moment.month() as usize - 1),
        );
        ui.spin("year", (114.0, 30.0, 69.0), moment.year().into(), YEARS, 4);
        let calendar = self.calendar(moment, free, cx);
        ui.add("day", Rect::new(22.0, 62.0, 160.0, 129.0), Kind::Canvas(calendar));
        ui.enable(true);
        ui.group(202.0, 5.0, 170.0, 202.0, cx.t("clock.time"));
        ui.draw(Rect::new(220.0, 26.0, 134.0, 134.0), face(moment));
        ui.enable(free);
        let parts = [
            ("hour", moment.hour(), 23),
            ("minute", moment.minute(), 59),
            ("second", moment.second(), 59),
        ];
        for (index, (id, value, most)) in parts.into_iter().enumerate() {
            let x = 214.0 + 51.0 * index as f32;
            ui.spin(id, (x, 174.0, 42.0), value.into(), (0, most), 2);
        }
        ui.enable(true);
        let zone = self.zone_id(cx).replace('_', " ");
        ui.text(11.0, 213.0, 362.0, &cx.texts.with("clock.current_zone", &zone));
        if !free {
            let note = if cx.data.clock.ready().is_some() {
                "clock.is_automatic"
            } else {
                "clock.missing"
            };
            ui.paragraph(11.0, 230.0, 362.0, 1, cx.t(note));
        }
    }

    fn format_page(&self, ui: &mut Ui, cx: &Cx) {
        let format = self.format.value;
        let moment = self.now(cx);
        let american = self.american;
        let time = match format.hours {
            Hours::Twelve => "%-I:%M %p",
            Hours::Locale if american => "%-I:%M %p",
            _ => "%H:%M",
        };
        let date = match format.date {
            DateOrder::YearFirst => "%Y-%m-%d",
            DateOrder::MonthFirst => "%-m/%-d/%Y",
            DateOrder::Locale if american => "%-m/%-d/%Y",
            _ => "%d/%m/%Y",
        };
        ui.group(11.0, 5.0, 362.0, 76.0, cx.t("clock.sample"));
        for (index, pattern) in [time, date].into_iter().enumerate() {
            let text = moment.strftime(pattern).to_string();
            let line = label(text, color::BLACK).align(Align::Center);
            ui.label(Rect::new(23.0, 28.0 + 18.0 * index as f32, 338.0, 15.0), line);
        }
        ui.group(11.0, 90.0, 362.0, 84.0, cx.t("clock.format"));
        ui.text(23.0, 115.0, 70.0, cx.t("clock.hour"));
        let names = HOURS.map(|(_, name)| cx.t(name).to_owned()).to_vec();
        let at = HOURS.iter().position(|(hours, _)| *hours == format.hours);
        ui.combo("hours", 100.0, 112.0, 261.0, names, at);
        ui.text(23.0, 144.0, 70.0, cx.t("clock.day"));
        let names = DATES.map(|(_, name)| cx.t(name).to_owned()).to_vec();
        let at = DATES.iter().position(|(date, _)| *date == format.date);
        ui.combo("dates", 100.0, 141.0, 261.0, names, at);
        ui.paragraph(11.0, 184.0, 362.0, 2, cx.t("clock.format_note"));
    }
}

impl Pages for Clock {
    fn applet(&self) -> Applet {
        Applet::Clock
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Clock, Need::Zones]
    }

    fn height(&self) -> u32 {
        348
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["clock.date_time", "clock.zone", "clock.internet", "clock.formats"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        match tab {
            "clock.date_time" => return self.date_page(ui, cx),
            "clock.formats" => return self.format_page(ui, cx),
            _ => {}
        }
        let Some(clock) = cx.data.clock.ready() else {
            missing(ui, &cx.data.clock, cx.t("clock.asking"), cx.t("clock.missing"));
            return;
        };
        if tab == "clock.zone" {
            let zones = cx.data.zones.ready().map_or(&[][..], Vec::as_slice);
            let chosen = self.zone_id(cx);
            ui.text(15.0, 14.0, 354.0, cx.t("clock.choose_zone"));
            let list = List {
                rows: zones.iter().map(|zone| Row::new(&zone.name)).collect(),
                selected: zones.iter().position(|zone| zone.id == chosen),
                ..List::default()
            };
            ui.list("zones", Rect::new(15.0, 32.0, 354.0, 178.0), list);
            ui.paragraph(15.0, 218.0, 354.0, 2, cx.t("clock.zone_note"));
            return;
        }
        ui.enable(clock.can_be_automatic);
        ui.check(
            "automatic",
            15.0,
            16.0,
            cx.t("clock.automatic"),
            self.is_automatic(cx),
        );
        ui.enable(true);
        let state = if !clock.can_be_automatic {
            "clock.cannot"
        } else if !clock.automatic {
            "clock.manual"
        } else if clock.synchronized {
            "clock.synchronized"
        } else {
            "clock.synchronizing"
        };
        ui.group(15.0, 44.0, 354.0, 68.0, cx.t("clock.state"));
        ui.paragraph(27.0, 66.0, 330.0, 2, cx.t(state));
        ui.paragraph(15.0, 124.0, 354.0, 3, cx.t("clock.automatic_note"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let now = self.now(cx);
        let edited = match (id.0, value) {
            ("month", Value::Pick(row)) => moved(now, now.year(), row as i8 + 1),
            ("year", Value::Number(year)) => moved(now, year as i16, now.month()),
            ("day", Value::Down(x, y) | Value::Drag(x, y)) => {
                let column = ((x - FIRST.0) / DAY.0).floor() as i32;
                let row = ((y - FIRST.1) / DAY.1).floor() as i32;
                let day = row * 7 + column - lead(now.date(), self.american) + 1;
                let valid =
                    (0..7).contains(&column) && (1..=now.date().days_in_month().into()).contains(&day);
                valid.then(|| now.with().day(day as i8).build().ok()).flatten()
            }
            ("day", Value::Step(x, y)) => now
                .checked_add((x + 7 * y).days())
                .ok()
                .filter(|moment| (YEARS.0..=YEARS.1).contains(&moment.year().into())),
            ("hour", Value::Number(hour)) => now.with().hour(hour as i8).build().ok(),
            ("minute", Value::Number(minute)) => now.with().minute(minute as i8).build().ok(),
            ("second", Value::Number(second)) => now.with().second(second as i8).build().ok(),
            ("zones", Value::Pick(row)) => {
                let zones = cx.data.zones.ready();
                let saved = cx.data.clock.ready().map(|clock| clock.zone.as_str());
                let zone = zones.and_then(|zones| zones.get(row));
                self.zone = zone
                    .map(|zone| zone.id.clone())
                    .filter(|id| Some(id.as_str()) != saved);
                None
            }
            ("automatic", Value::On(on)) => {
                let saved = cx.data.clock.ready().is_some_and(|clock| clock.automatic);
                self.automatic = (on != saved).then_some(on);
                if on {
                    self.moment = None;
                }
                None
            }
            ("hours", Value::Pick(row)) => {
                if let Some((hours, _)) = HOURS.get(row) {
                    self.format.value.hours = *hours;
                }
                None
            }
            ("dates", Value::Pick(row)) => {
                if let Some((date, _)) = DATES.get(row) {
                    self.format.value.date = *date;
                }
                None
            }
            _ => None,
        };
        if edited.is_some() {
            self.moment = edited;
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.moment.is_some() || self.zone.is_some() || self.automatic.is_some() || self.format.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let format = self.format.value;
        cx.configure(|config| config.clock = format);
        let mut requests = Vec::new();
        let zone = find_zone(cx, self.zone_id(cx)).unwrap_or_else(TimeZone::system);
        requests.extend(self.zone.take().map(Request::Zone));
        requests.extend(self.automatic.take().map(Request::Automatic));
        if let Some(moment) = self.moment.take()
            && let Ok(time) = zone.to_timestamp(moment)
        {
            requests.push(Request::Time(time.as_microsecond()));
        }
        if !requests.is_empty() {
            cx.act(Action::Service(services::Request::Clock(requests)));
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.format.sync(&cx.config.clock);
    }

    fn wakes(&self) -> Option<Duration> {
        Some(Duration::from_secs(1))
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_month_without_the_day_gives_its_last_one() {
        let moment = date(2024, 1, 31).at(10, 5, 0, 0);
        assert_eq!(moved(moment, 2024, 2), Some(date(2024, 2, 29).at(10, 5, 0, 0)));
        assert_eq!(moved(moment, 2024, 13), None);
    }

    #[test]
    fn weeks_start_where_the_country_starts_them() {
        // El 1 de abril de 2003 fue martes.
        assert_eq!(lead(date(2003, 4, 15), true), 2);
        assert_eq!(lead(date(2003, 4, 15), false), 1);
    }
}
