//! Textos de la barra y el menú, y formato de hora y fecha.

use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use serde::Deserialize;
use wlwm_xdg::locale::Locale;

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
        pinned, all, back, recommended, more, new, no_recommended,
    }
    power: Power { sign_out, suspend, shut_down, restart }
    menu: Menu {
        open, pin_start, unpin_start, pin_taskbar, unpin_taskbar, open_location, move_front, close,
        close_all, small, medium, wide, terminal, files, search, run, desktop,
    }
    ago: Ago { now, minutes, hours, yesterday, days }
    run: Run { title, help, label, ok, cancel, failed }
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
    pub fn from_env() -> Self {
        let value = |names: &[&str]| {
            names
                .iter()
                .filter_map(|name| std::env::var(name).ok())
                .find(|value| !value.is_empty())
                .unwrap_or_default()
        };
        Self::new(
            Locale::from_env().language(),
            &value(&["LC_ALL", "LC_TIME", "LANG"]),
        )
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

    /// Hora y fecha, como las muestra la barra.
    pub fn clock(&self, now: &ZonedDateTime) -> (String, String) {
        let (time, date) = match self.clock {
            ClockStyle::Common => ("%H:%M", "%d/%m/%Y"),
            ClockStyle::UnitedStates => ("%-I:%M %p", "%-m/%-d/%Y"),
        };
        (now.strftime(time).to_string(), now.strftime(date).to_string())
    }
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
    }
}
