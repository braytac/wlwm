//! Textos de la barra y el menú, y formato de hora y fecha.

use jiff::ZonedDateTime;
use serde::Deserialize;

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
        title, recent, best, apps, app, nothing, hint, documents, pictures, power, pinned, group_name,
    }
    power: Power { sign_out, suspend, shut_down, restart }
    menu: Menu {
        open, new_window, pin_start, unpin_start, pin_taskbar, unpin_taskbar, open_location, close,
        close_all, small, medium, wide, terminal, files, search, run, desktop,
    }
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
            &value(&["LC_ALL", "LC_MESSAGES", "LANG"]),
            &value(&["LC_ALL", "LC_TIME", "LANG"]),
        )
    }

    pub fn new(language: &str, time: &str) -> Self {
        let language = language.split(['_', '.', '@']).next().unwrap_or_default();
        let text = if language == "es" { ES } else { EN };
        // Los archivos van dentro del programa y una prueba los valida.
        let mut texts: Self = toml::from_str(text).unwrap_or_default();
        if time.starts_with("en_US") {
            texts.clock = ClockStyle::UnitedStates;
        }
        texts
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
        assert_eq!(Texts::new("es_AR.UTF-8", "").bar.start, "Inicio");
        assert_eq!(Texts::new("de_DE", "").bar.start, "Start");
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
