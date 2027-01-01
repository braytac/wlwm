//! Textos del escritorio.

use serde::Deserialize;
use wlwm_xdg::locale::Locale;

use crate::folder::System;

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub open: String,
    pub refresh: String,
    pub sort: String,
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub rename: String,
    pub trash: String,
    pub new_name: String,
    pub rename_help: String,
    pub new_folder: String,
    pub new_shortcut: String,
    pub properties: String,
    pub open_folder: String,
    pub terminal: String,
    pub display: String,
    pub personalize: String,
    pub desktop_icons: String,
    pub empty_trash: String,
    pub trash_can: String,
    pub home: String,
    pub computer: String,
    pub control_panel: String,
}

impl Texts {
    /// El nombre de un ícono del sistema.
    pub fn system(&self, system: System) -> &str {
        match system {
            System::Home => &self.home,
            System::Computer => &self.computer,
            System::Trash => &self.trash_can,
            System::ControlPanel => &self.control_panel,
        }
    }

    pub fn from_env() -> Self {
        let text = if Locale::from_env().language() == "es" {
            ES
        } else {
            EN
        };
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
    }
}
