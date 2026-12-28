//! Textos que se ven al elegir, y nombres de la carpeta y del archivo.

use serde::Deserialize;
use wlwm_xdg::locale::Locale;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub folder: String,
    pub file: String,
    pub region: String,
    pub monitor: String,
}

impl Texts {
    pub fn from_env() -> Self {
        Self::new(Locale::from_env().language())
    }

    fn new(language: &str) -> Self {
        // Los archivos van dentro del programa y una prueba los valida.
        toml::from_str(if language == "es" { ES } else { EN }).unwrap_or_default()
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
        assert_ne!(Texts::new("es").folder, Texts::new("fr").folder);
    }
}
