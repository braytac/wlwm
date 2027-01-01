//! Atajos de teclado.

use std::{collections::BTreeMap, fmt, str::FromStr};

use serde::{Deserialize, Deserializer};

/// Combinación de teclas, por ejemplo `Super+Shift+Left`.
///
/// La tecla se guarda con su nombre de xkb; el compositor es quien lo resuelve.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    pub key: String,
}

impl FromStr for Shortcut {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut shortcut = Self {
            ctrl: false,
            alt: false,
            shift: false,
            logo: false,
            key: String::new(),
        };
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("atajo inválido `{text}`: falta la tecla"));
        }
        // Las letras no distinguen mayúsculas; para eso está Shift.
        shortcut.key = key.to_ascii_lowercase();
        for part in parts {
            let flag = match part.to_ascii_lowercase().as_str() {
                "ctrl" => &mut shortcut.ctrl,
                "alt" => &mut shortcut.alt,
                "shift" => &mut shortcut.shift,
                "super" => &mut shortcut.logo,
                _ => {
                    return Err(format!(
                        "atajo inválido `{text}`: `{part}` no es Ctrl, Alt, Shift ni Super"
                    ));
                }
            };
            *flag = true;
        }
        Ok(shortcut)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, set) in [
            ("Super", self.logo),
            ("Ctrl", self.ctrl),
            ("Alt", self.alt),
            ("Shift", self.shift),
        ] {
            if set {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.key)
    }
}

impl<'de> Deserialize<'de> for Shortcut {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// Anula un atajo por defecto.
    None,
    Close,
    Minimize,
    ToggleMaximize,
    ToggleFullscreen,
    SnapLeft,
    SnapRight,
    SnapUp,
    SnapDown,
    MonitorLeft,
    MonitorRight,
    SystemMenu,
    SnapLayouts,
    ShowDesktop,
    NextWindow,
    PreviousWindow,
    DesktopLeft,
    DesktopRight,
    DesktopNew,
    DesktopClose,
    StartMenu,
    RunDialog,
    /// Menú de administración del botón inicio.
    AdminMenu,
    TaskManager,
    /// Ventanas en miniatura y escritorios virtuales.
    TaskView,
    /// Elemento de la barra, desde 0. En el archivo, de `taskbar-1` a `taskbar-9`.
    #[serde(skip)]
    TaskbarItem(u8),
    /// Pasa a la distribución de teclado siguiente.
    NextLayout,
    VolumeUp,
    VolumeDown,
    Mute,
    BrightnessUp,
    BrightnessDown,
    /// Lo que diga `power.button`.
    PowerButton,
    /// Bloquea la pantalla.
    Lock,
    /// Termina wlwm.
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    Action(Action),
    /// Programa y argumentos. No pasa por una shell.
    Run {
        run: Vec<String>,
    },
}

impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Run {
            run: Vec<String>,
        }

        let value = toml::Value::deserialize(deserializer)?;
        if let Some(action) = value.as_str().and_then(taskbar_item) {
            return Ok(Self::Action(action));
        }
        match value {
            value @ toml::Value::String(_) => Action::deserialize(value)
                .map(Self::Action)
                .map_err(D::Error::custom),
            value => {
                let Run { run } = Run::deserialize(value).map_err(D::Error::custom)?;
                if run.first().is_none_or(String::is_empty) {
                    return Err(D::Error::custom("`run` necesita al menos el programa"));
                }
                Ok(Self::Run { run })
            }
        }
    }
}

fn taskbar_item(name: &str) -> Option<Action> {
    let number: u8 = name.strip_prefix("taskbar-")?.parse().ok()?;
    (1..=9).contains(&number).then(|| Action::TaskbarItem(number - 1))
}

/// Atajos de fábrica.
pub fn defaults() -> BTreeMap<Shortcut, Binding> {
    let shortcut = |key: &str, ctrl, alt, shift, logo| Shortcut {
        ctrl,
        alt,
        shift,
        logo,
        key: key.to_owned(),
    };
    let logo = |key| shortcut(key, false, false, false, true);
    let logo_ctrl = |key| shortcut(key, true, false, false, true);
    let logo_shift = |key| shortcut(key, false, false, true, true);
    let alt = |key| shortcut(key, false, true, false, false);
    let alone = |key| shortcut(key, false, false, false, false);

    let mut bindings: BTreeMap<_, _> = [
        (alt("f4"), Action::Close),
        (alt("space"), Action::SystemMenu),
        (logo("z"), Action::SnapLayouts),
        (alt("tab"), Action::NextWindow),
        (shortcut("tab", false, true, true, false), Action::PreviousWindow),
        (logo("d"), Action::ShowDesktop),
        (logo("left"), Action::SnapLeft),
        (logo("right"), Action::SnapRight),
        (logo("up"), Action::SnapUp),
        (logo("down"), Action::SnapDown),
        (logo_shift("left"), Action::MonitorLeft),
        (logo_shift("right"), Action::MonitorRight),
        (logo_ctrl("left"), Action::DesktopLeft),
        (logo_ctrl("right"), Action::DesktopRight),
        (logo_ctrl("d"), Action::DesktopNew),
        (logo_ctrl("f4"), Action::DesktopClose),
        (logo("r"), Action::RunDialog),
        (logo("l"), Action::Lock),
        (logo("x"), Action::AdminMenu),
        (shortcut("delete", true, true, false, false), Action::TaskManager),
        (shortcut("escape", true, false, true, false), Action::TaskManager),
        (logo("tab"), Action::TaskView),
        (logo("space"), Action::NextLayout),
        (alone("xf86audioraisevolume"), Action::VolumeUp),
        (alone("xf86audiolowervolume"), Action::VolumeDown),
        (alone("xf86audiomute"), Action::Mute),
        (alone("xf86monbrightnessup"), Action::BrightnessUp),
        (alone("xf86monbrightnessdown"), Action::BrightnessDown),
        (alone("xf86poweroff"), Action::PowerButton),
        (shortcut("backspace", true, true, false, false), Action::Quit),
    ]
    .into_iter()
    .map(|(shortcut, action)| (shortcut, Binding::Action(action)))
    .collect();
    for (index, key) in (0..).zip(["1", "2", "3", "4", "5", "6", "7", "8", "9"]) {
        bindings.insert(logo(key), Binding::Action(Action::TaskbarItem(index)));
    }
    for (shortcut, run) in [
        (logo("e"), &["pcmanfm"][..]),
        (alone("print"), &["wlwm-screenshot"]),
        (logo_shift("s"), &["wlwm-screenshot", "--region"]),
    ] {
        let run = run.iter().map(|part| (*part).to_owned()).collect();
        bindings.insert(shortcut, Binding::Run { run });
    }
    bindings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_case_do_not_matter() {
        let parse = |text: &str| text.parse::<Shortcut>().unwrap();
        assert_eq!(parse("Super+Shift+Left"), parse("shift + SUPER + left"));
        assert_eq!(parse("Super+Shift+Left").to_string(), "Super+Shift+left");
        assert_ne!(parse("Super+A"), parse("Super+Shift+A"));
    }

    #[test]
    fn taskbar_items_go_from_1_to_9() {
        let parse = |name: &str| Binding::deserialize(toml::Value::from(name));
        assert_eq!(parse("taskbar-9"), Ok(Binding::Action(Action::TaskbarItem(8))));
        assert!(parse("taskbar-0").is_err());
        assert!(parse("taskbar-10").is_err());
    }

    #[test]
    fn defaults_can_be_written_in_the_file() {
        for shortcut in defaults().keys() {
            assert_eq!(shortcut.to_string().parse().as_ref(), Ok(shortcut));
        }
    }
}
