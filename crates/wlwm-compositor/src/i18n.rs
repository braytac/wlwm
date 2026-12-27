//! Textos que muestra el compositor. Viven en `locales/`, un archivo por idioma.

use serde::Deserialize;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub menu: Menu,
    pub overview: Overview,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overview {
    /// `{}` es el número.
    pub desktop: String,
    pub new_desktop: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    pub restore: String,
    pub minimize: String,
    pub maximize: String,
    pub close: String,
}

impl Texts {
    /// Textos en el idioma de la sesión; inglés si no es español.
    pub fn from_env() -> Self {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        Self::for_locale(&locale)
    }

    fn for_locale(locale: &str) -> Self {
        let language = locale.split(['_', '.', '@']).next().unwrap_or_default();
        let text = if language == "es" { ES } else { EN };
        // Los archivos van dentro del programa y una prueba los valida.
        toml::from_str(text).unwrap_or_default()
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
        assert_eq!(Texts::for_locale("es_AR.UTF-8").menu.close, "Cerrar");
        assert_eq!(Texts::for_locale("de_DE").menu.close, "Close");
        assert_eq!(Texts::for_locale("").menu.close, "Close");
    }
}
