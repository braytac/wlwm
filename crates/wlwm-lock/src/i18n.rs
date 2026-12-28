//! Textos de la pantalla de bloqueo, y formato de hora y fecha.

use jiff::ZonedDateTime;
use serde::Deserialize;
use wlwm_config::Clock;
use wlwm_xdg::locale::Locale;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub password: String,
    pub wrong: String,
    pub checking: String,
    pub caps: String,
    months: String,
    weekdays: String,
    date: String,
}

impl Texts {
    pub fn from_env() -> Self {
        Self::new(Locale::from_env().language())
    }

    pub fn new(language: &str) -> Self {
        // Los archivos van dentro del programa y una prueba los valida.
        toml::from_str(if language == "es" { ES } else { EN }).unwrap_or_default()
    }

    pub fn moment(&self, now: &ZonedDateTime, format: Clock, locale: &str) -> (String, String) {
        let pattern = if format.twelve_hours(locale) {
            "%-I:%M %p"
        } else {
            "%H:%M"
        };
        let nth = |list: &str, n: i8| {
            let index = usize::try_from(n).unwrap_or_default();
            list.split(',').nth(index).unwrap_or_default().to_owned()
        };
        let date = self
            .date
            .replace(
                "{weekday}",
                &nth(&self.weekdays, now.weekday().to_monday_zero_offset()),
            )
            .replace("{day}", &now.day().to_string())
            .replace("{month}", &nth(&self.months, now.month() - 1));
        (now.strftime(pattern).to_string(), date)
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
        let now = "2026-01-02T15:04:00[UTC]".parse().unwrap();
        let moment = |language, locale| Texts::new(language).moment(&now, Clock::default(), locale);
        assert_eq!(
            moment("es", "es_AR"),
            ("15:04".into(), "viernes, 2 de enero".into())
        );
        assert_eq!(
            moment("en", "en_US"),
            ("3:04 PM".into(), "Friday, January 2".into())
        );
    }
}
