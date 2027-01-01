//! Elección de textos traducidos, y cómo se comparan al buscar.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Texto sin tildes ni mayúsculas.
pub fn plain(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Idioma de la sesión, como `es_AR@variante`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locale {
    /// Sufijos a probar, del más específico al más general.
    suffixes: Vec<String>,
}

impl Locale {
    /// Lee `LC_ALL`, `LC_MESSAGES` y `LANG`; gana la primera que tenga valor.
    pub fn from_env() -> Self {
        let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        Self::new(&value)
    }

    pub fn new(value: &str) -> Self {
        let (rest, modifier) = value
            .split_once('@')
            .map_or((value, None), |(rest, modifier)| (rest, Some(modifier)));
        let rest = rest.split('.').next().unwrap_or_default();
        let (language, country) = rest
            .split_once('_')
            .map_or((rest, None), |(language, country)| (language, Some(country)));
        if matches!(language, "" | "C" | "POSIX") {
            return Self::default();
        }
        let mut suffixes = Vec::new();
        if let (Some(country), Some(modifier)) = (country, modifier) {
            suffixes.push(format!("{language}_{country}@{modifier}"));
        }
        if let Some(country) = country {
            suffixes.push(format!("{language}_{country}"));
        }
        if let Some(modifier) = modifier {
            suffixes.push(format!("{language}@{modifier}"));
        }
        suffixes.push(language.to_owned());
        Self { suffixes }
    }

    /// Código del idioma, como `es`. Vacío si no hay ninguno.
    pub fn language(&self) -> &str {
        self.suffixes.last().map_or("", String::as_str)
    }

    /// Valor de `key` en el mejor idioma disponible.
    pub(crate) fn pick<'a>(&self, group: &'a crate::ini::Group, key: &str) -> Option<&'a String> {
        self.suffixes
            .iter()
            .find_map(|suffix| group.get(&format!("{key}[{suffix}]")))
            .or_else(|| group.get(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(plain("Ñandú ÁRBOL"), "nandu arbol");
    }

    #[test]
    fn from_specific_to_general() {
        assert_eq!(
            Locale::new("sr_YU.UTF-8@Latn").suffixes,
            ["sr_YU@Latn", "sr_YU", "sr@Latn", "sr"]
        );
        assert_eq!(Locale::new("es_AR.UTF-8").suffixes, ["es_AR", "es"]);
        assert_eq!(Locale::new("es").suffixes, ["es"]);
        for none in ["", "C", "C.UTF-8", "POSIX"] {
            assert!(Locale::new(none).suffixes.is_empty(), "{none}");
        }
    }
}
