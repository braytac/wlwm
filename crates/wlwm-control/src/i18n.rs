//! Textos de la interfaz, por nombre: `sección.clave` en `locales/`.

use std::collections::HashMap;

use wlwm_xdg::locale::Locale;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

pub struct Texts {
    texts: HashMap<String, String>,
    pub spanish: bool,
}

fn parse(text: &str) -> Result<HashMap<String, String>, toml::de::Error> {
    let sections: HashMap<String, HashMap<String, String>> = toml::from_str(text)?;
    let flat = sections.into_iter().flat_map(|(section, texts)| {
        texts
            .into_iter()
            .map(move |(key, text)| (format!("{section}.{key}"), text))
    });
    Ok(flat.collect())
}

impl Texts {
    pub fn from_env() -> Self {
        Self::new(Locale::from_env().language() == "es")
    }

    pub fn new(spanish: bool) -> Self {
        let text = if spanish { ES } else { EN };
        // Los archivos van dentro del programa y una prueba los valida.
        let texts = parse(text).unwrap_or_default();
        Self { texts, spanish }
    }

    /// Sin letras, para comparar dibujos que no dependan de las fuentes instaladas.
    #[cfg(test)]
    pub fn blank() -> Self {
        let mut texts = Self::new(false);
        texts.texts.values_mut().for_each(String::clear);
        texts
    }

    /// El texto, o su nombre si faltara: una prueba revisa que no pase.
    pub fn get<'a>(&'a self, name: &'a str) -> &'a str {
        self.texts.get(name).map_or(name, String::as_str)
    }

    /// Con `{}` cambiado por `value`.
    pub fn with(&self, name: &str, value: &str) -> String {
        self.get(name).replacen("{}", value, 1)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    /// Textos entre comillas con la forma `sección.clave`.
    fn used(folder: &Path, sections: &BTreeSet<String>, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used(&path, sections, found);
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            for piece in text.split('"') {
                let named = |(section, key): (&str, &str)| {
                    let plain = |c: char| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit();
                    sections.contains(section) && !key.is_empty() && key.chars().all(plain)
                };
                if piece.split_once('.').is_some_and(named) {
                    found.insert(piece.to_owned());
                }
            }
        }
    }

    #[test]
    fn every_language_has_exactly_what_is_used() {
        let names = |text| -> BTreeSet<String> { parse(text).unwrap().into_keys().collect() };
        let (es, en) = (names(ES), names(EN));
        assert_eq!(es, en);
        let sections = es
            .iter()
            .filter_map(|name| Some(name.split_once('.')?.0.to_owned()))
            .collect();
        let mut found = BTreeSet::new();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        used(&source, &sections, &mut found);
        assert_eq!(found, es);
    }
}
