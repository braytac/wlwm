//! Textos de la barra y el menú, y formato de hora y fecha.

use jiff::{
    Timestamp, ZonedDateTime,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use serde::Deserialize;
use wlwm_config::{Clock, DateOrder, Hours};
use wlwm_xdg::locale::Locale;

use crate::catalog::Category;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

macro_rules! texts {
    ($($section:ident: $name:ident { $($key:ident),* $(,)? })*) => {
        #[derive(Debug, Clone, Default, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct Texts {
            $(pub $section: $name,)*
            #[serde(skip)]
            clock: ClockStyle,
            #[serde(skip)]
            format: Clock,
        }
        $(
            #[derive(Debug, Clone, Default, Deserialize)]
            #[serde(deny_unknown_fields)]
            pub struct $name {
                $(pub $key: String,)*
            }
        )*
    };
}

texts! {
    bar: Bar { start, search, task_view, show_desktop }
    start: Start {
        title, recent, best, apps, app, nothing, hint, documents, pictures, power, group_name,
        pinned, all, back, recommended, more, new, no_recommended, button, all_programs, home, music, computer,
    }
    categories: Categories {
        accessories, development, education, games, graphics, internet, multimedia, office, science,
        settings, system, other,
    }
    power: Power { lock, sign_out, suspend, shut_down, restart }
    leave: Leave { open, more, sign_out, restart, shut_down, cancel }
    menu: Menu {
        open, pin_start, unpin_start, pin_taskbar, unpin_taskbar, open_location, move_front, close,
        send_desktop, close_all, small, medium, wide, terminal, files, search, run, desktop, task_manager,
    }
    ago: Ago { now, minutes, hours, yesterday, days }
    run: Run { title, help, label, ok, cancel, failed }
    tray: Tray { hidden, volume, percent, muted, speakers, no_sound, network, wired, wifi, connected, connected_secure, connected_open, connecting, disconnected, limited, wifi_off, no_networks, connect, disconnect, password, next, cancel, rejected, enterprise, bluetooth, bluetooth_off, no_devices, device_on, device_off, device_battery, battery_left, charging, full, time_left, time_to_full, hours, minutes, keyboard, outputs, mixer, all_settings }
    notices: Notices { title, center, none, clear, clear_long, do_not_disturb, bad_config, bad_config_body, bad_skin, captured, captured_body, not_opened, not_opened_body, file_failed, file_failed_body }
    setup: SetupTexts { downloading, downloading_body, ready, ready_body, failed, failed_body, missing, missing_body, ok }
    calendar: Calendar { months, weekdays, short_weekdays, long, no_year, month }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ClockStyle {
    /// 14:05 y 31/12/2026.
    #[default]
    Common,
    /// 2:05 PM y 12/31/2026.
    UnitedStates,
}

impl Texts {
    /// Textos en el idioma de la sesión; inglés si no es español.
    pub fn from_env(format: Clock) -> Self {
        let mut texts = Self::new(Locale::from_env().language(), &wlwm_config::time_locale());
        texts.format = format;
        texts
    }

    pub fn set_clock(&mut self, format: Clock) {
        self.format = format;
    }

    fn twelve_hours(&self) -> bool {
        match self.format.hours {
            Hours::Locale => self.clock == ClockStyle::UnitedStates,
            Hours::Twelve => true,
            Hours::TwentyFour => false,
        }
    }

    pub fn new(language: &str, time: &str) -> Self {
        let text = if language == "es" { ES } else { EN };
        // Los archivos van dentro del programa y una prueba los valida.
        let mut texts: Self = toml::from_str(text).unwrap_or_default();
        if time.starts_with("en_US") {
            texts.clock = ClockStyle::UnitedStates;
        }
        texts
    }

    pub fn category(&self, category: Category) -> &str {
        let names = &self.categories;
        match category {
            Category::Accessories => &names.accessories,
            Category::Development => &names.development,
            Category::Education => &names.education,
            Category::Games => &names.games,
            Category::Graphics => &names.graphics,
            Category::Internet => &names.internet,
            Category::Multimedia => &names.multimedia,
            Category::Office => &names.office,
            Category::Science => &names.science,
            Category::Settings => &names.settings,
            Category::System => &names.system,
            Category::Other => &names.other,
        }
    }

    /// Hace cuánto pasó algo.
    pub fn ago(&self, then: i64, now: i64) -> String {
        let minutes = now.saturating_sub(then).max(0) / 60;
        let count = |text: &str, count: i64| text.replace("{}", &count.to_string());
        match minutes {
            0 => self.ago.now.clone(),
            1..60 => count(&self.ago.minutes, minutes),
            60..1440 => count(&self.ago.hours, minutes / 60),
            1440..2880 => self.ago.yesterday.clone(),
            2880..10_080 => count(&self.ago.days, minutes / 1440),
            _ => Timestamp::from_second(then)
                .map(|then| self.clock(&then.to_zoned_datetime(TimeZone::system())).1)
                .unwrap_or_default(),
        }
    }

    /// Primer día de la semana.
    pub fn first_weekday(&self) -> Weekday {
        match self.clock {
            ClockStyle::Common => Weekday::Monday,
            ClockStyle::UnitedStates => Weekday::Sunday,
        }
    }

    /// Hora con segundos, y si es de mañana o de tarde.
    pub fn long_time(&self, now: &ZonedDateTime) -> (String, String) {
        if self.twelve_hours() {
            (
                now.strftime("%-I:%M:%S").to_string(),
                now.strftime("%p").to_string(),
            )
        } else {
            (now.strftime("%H:%M:%S").to_string(), String::new())
        }
    }

    /// Día de la semana y fecha en palabras.
    pub fn long_date(&self, date: Date, year: bool) -> String {
        let weekday = date.weekday().to_monday_zero_offset();
        let text = if year {
            &self.calendar.long
        } else {
            &self.calendar.no_year
        };
        let (day, name) = (
            date.day().to_string(),
            nth(&self.calendar.months, date.month() - 1),
        );
        let parts = [
            nth(&self.calendar.weekdays, weekday),
            &day,
            name,
            &date.year().to_string(),
        ];
        filled(text, &parts)
    }

    pub fn month(&self, date: Date) -> String {
        let name = nth(&self.calendar.months, date.month() - 1);
        filled(&self.calendar.month, &[name, &date.year().to_string()])
    }

    /// Nombres cortos de los días, desde el primero de la semana.
    pub fn weekdays(&self) -> impl Iterator<Item = &str> {
        let first = self.first_weekday().to_monday_zero_offset();
        (0..7).map(move |day| nth(&self.calendar.short_weekdays, (first + day) % 7))
    }

    /// Una duración en horas y minutos.
    pub fn duration(&self, minutes: u32) -> String {
        match (minutes / 60, minutes % 60) {
            (0, minutes) => filled(&self.tray.minutes, &[&minutes.to_string()]),
            (hours, minutes) => filled(&self.tray.hours, &[&hours.to_string(), &minutes.to_string()]),
        }
    }

    /// Hora y fecha, como las muestra la barra.
    pub fn clock(&self, now: &ZonedDateTime) -> (String, String) {
        let time = if self.twelve_hours() { "%-I:%M %p" } else { "%H:%M" };
        let date = match (self.format.date, self.clock) {
            (DateOrder::DayFirst, _) | (DateOrder::Locale, ClockStyle::Common) => "%d/%m/%Y",
            (DateOrder::MonthFirst, _) | (DateOrder::Locale, ClockStyle::UnitedStates) => "%-m/%-d/%Y",
            (DateOrder::YearFirst, _) => "%Y-%m-%d",
        };
        (now.strftime(time).to_string(), now.strftime(date).to_string())
    }
}

/// Elemento `n` de una lista separada por comas.
fn nth(list: &str, n: i8) -> &str {
    let n = usize::try_from(n).unwrap_or_default();
    list.split(',').nth(n).unwrap_or_default()
}

/// Pone cada parte en su lugar: `{}` para la única, o `{0}`, `{1}`…
pub fn filled(text: &str, parts: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let Some(length) = rest[start..].find('}') else {
            rest = &rest[start..];
            break;
        };
        let index = rest[start + 1..start + length].parse().unwrap_or(0);
        out.push_str(parts.get(index).copied().unwrap_or_default());
        rest = &rest[start + length + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_complete() {
        for text in [ES, EN] {
            toml::from_str::<Texts>(text).unwrap();
        }
        assert_eq!(Texts::new("es", "").bar.start, "Inicio");
        assert_eq!(Texts::new("de", "").bar.start, "Start");
    }

    #[test]
    fn how_long_ago() {
        let texts = Texts::new("es", "es_AR");
        let ago = |seconds: i64| texts.ago(1_000_000_000 - seconds, 1_000_000_000);
        assert_eq!(ago(-5), "Recién");
        assert_eq!(ago(125), "Hace 2 min");
        assert_eq!(ago(3 * 3600 + 5), "Hace 3 h");
        assert_eq!(ago(30 * 3600), "Ayer");
        assert_eq!(ago(3 * 86_400), "Hace 3 días");
        assert!(ago(30 * 86_400).ends_with("/2001"));
        assert_eq!(texts.ago(i64::MIN, i64::MAX), "");
    }

    #[test]
    fn time_and_date() {
        let now: ZonedDateTime = "2026-01-02T15:04:00[UTC]".parse().unwrap();
        let clock = |locale| Texts::new(locale, locale).clock(&now);
        assert_eq!(clock("es_AR.UTF-8"), ("15:04".into(), "02/01/2026".into()));
        assert_eq!(clock("en_US.UTF-8"), ("3:04 PM".into(), "1/2/2026".into()));
        assert_eq!(clock("en_GB.UTF-8"), ("15:04".into(), "02/01/2026".into()));
        let mut texts = Texts::new("es", "es_AR");
        texts.set_clock(Clock {
            hours: Hours::Twelve,
            date: DateOrder::YearFirst,
        });
        assert_eq!(texts.clock(&now), ("3:04 PM".into(), "2026-01-02".into()));
    }

    #[test]
    fn dates_in_words() {
        let date = jiff::civil::date(2024, 10, 2);
        let texts = Texts::new("es", "es_AR");
        assert_eq!(texts.long_date(date, true), "miércoles, 2 de octubre de 2024");
        assert_eq!(texts.month(date), "octubre de 2024");
        assert_eq!(texts.weekdays().collect::<Vec<_>>()[..2], ["lu.", "ma."]);
        let texts = Texts::new("en", "en_US");
        assert_eq!(texts.long_date(date, false), "Wednesday, October 2");
        assert_eq!(texts.weekdays().next(), Some("Su"));
        assert_eq!(
            (texts.duration(5), texts.duration(125)),
            ("5 min".into(), "2 hr 5 min".into())
        );
        // Lo que se reemplaza no se vuelve a leer.
        assert_eq!(filled("{}: {1}", &["{1}", "b"]), "{1}: b");
        assert_eq!(filled("a {", &[]), "a {");
    }
}
