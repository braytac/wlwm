//! Los applets del panel y sus categorías.

mod appearance;
mod clock;
mod defaults;
mod display;
mod keyboard;
mod mouse;
mod network;
pub mod packages;
mod power;
pub mod programs;
mod sound;
mod startup;
mod system;
mod taskbar;
mod unit_dialogs;
mod unit_editor;
pub mod units;
mod users;

use crate::{
    control::Id,
    data::Data,
    dialogs::{Pages, Properties},
    view::{Cx, View},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Applet {
    Appearance,
    Display,
    Taskbar,
    Mouse,
    Keyboard,
    Sound,
    Network,
    Clock,
    Power,
    Users,
    Programs,
    Packages,
    Defaults,
    Startup,
    System,
    Services,
}

impl Applet {
    pub const ALL: [Self; 16] = [
        Self::Appearance,
        Self::Display,
        Self::Taskbar,
        Self::Mouse,
        Self::Keyboard,
        Self::Sound,
        Self::Network,
        Self::Clock,
        Self::Power,
        Self::Users,
        Self::Programs,
        Self::Packages,
        Self::Defaults,
        Self::Startup,
        Self::System,
        Self::Services,
    ];

    /// Nombre del texto que lo nombra, sin la sección en [`Applet::named`].
    pub fn text(self) -> &'static str {
        match self {
            Self::Appearance => "applets.appearance",
            Self::Display => "applets.display",
            Self::Taskbar => "applets.taskbar",
            Self::Mouse => "applets.mouse",
            Self::Keyboard => "applets.keyboard",
            Self::Sound => "applets.sound",
            Self::Network => "applets.network",
            Self::Clock => "applets.clock",
            Self::Power => "applets.power",
            Self::Users => "applets.users",
            Self::Programs => "applets.programs",
            Self::Packages => "applets.packages",
            Self::Defaults => "applets.defaults",
            Self::Startup => "applets.startup",
            Self::System => "applets.system",
            Self::Services => "applets.services",
        }
    }

    /// El que se pide por la línea de comandos, por ejemplo `display`.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|applet| applet.text().split_once('.').is_some_and(|(_, own)| own == name))
    }

    /// Íconos del estándar, en orden de preferencia.
    pub fn icons(self) -> &'static [&'static str] {
        match self {
            Self::Appearance => &["preferences-desktop-theme"],
            Self::Display => &["video-display", "preferences-desktop-display"],
            Self::Taskbar => &["preferences-system-windows", "user-desktop"],
            Self::Mouse => &["input-mouse", "preferences-desktop-mouse"],
            Self::Keyboard => &["input-keyboard", "preferences-desktop-keyboard"],
            Self::Sound => &["audio-speakers", "multimedia-volume-control", "audio-card"],
            Self::Network => &["preferences-system-network", "network-workgroup"],
            Self::Clock => &["preferences-system-time", "clock", "x-office-calendar"],
            Self::Power => &["preferences-system-power", "battery"],
            Self::Users => &["system-users"],
            Self::Programs => &["edit-delete", "user-trash-full", "system-software-install"],
            Self::Packages => &["system-software-install"],
            Self::Defaults => &["preferences-desktop-default-applications", "applications-other"],
            Self::Startup => &["session-properties", "system-run"],
            Self::System => &["computer"],
            Self::Services => &["preferences-system-services", "applications-system", "system-run"],
        }
    }

    /// Si tiene sentido en este equipo.
    pub fn is_available(self, data: &Data) -> bool {
        self != Self::Services || data.units.available
    }

    pub fn id(self) -> Id {
        let index = Self::ALL.iter().position(|applet| *applet == self);
        Id("applet", index.unwrap_or_default() as u32)
    }

    pub fn open(self, cx: &mut Cx) -> Box<dyn View> {
        let pages: Box<dyn Pages> = match self {
            Self::Appearance => Box::new(appearance::Appearance::new(cx)),
            Self::Display => Box::new(display::Display::new(cx)),
            Self::Taskbar => Box::new(taskbar::Taskbar::new(cx)),
            Self::Mouse => Box::new(mouse::Mouse::new(cx)),
            Self::Keyboard => Box::new(keyboard::Keyboard::new(cx)),
            Self::Sound => Box::new(sound::Sound::default()),
            Self::Network => Box::new(network::Network::new()),
            Self::Clock => Box::new(clock::Clock::new(cx)),
            Self::Power => Box::new(power::Power::new(cx)),
            Self::Users => Box::new(users::Users::new(cx)),
            Self::Programs => return Box::new(programs::Programs::default()),
            Self::Packages => return Box::new(packages::Packages::default()),
            Self::Defaults => Box::new(defaults::Defaults::new(cx)),
            Self::Startup => Box::new(startup::Startup::new(cx)),
            Self::System => Box::new(system::System),
            Self::Services => return Box::new(units::Services::new(cx)),
        };
        Box::new(Properties::new(pages))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Look,
    Hardware,
    Network,
    Users,
    Programs,
    Clock,
    Sound,
    Maintenance,
}

impl Category {
    /// En el orden de XP.
    pub const ALL: [Self; 8] = [
        Self::Look,
        Self::Hardware,
        Self::Network,
        Self::Users,
        Self::Programs,
        Self::Clock,
        Self::Sound,
        Self::Maintenance,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Self::Look => "category.look",
            Self::Hardware => "category.hardware",
            Self::Network => "category.network",
            Self::Users => "category.users",
            Self::Programs => "category.programs",
            Self::Clock => "category.clock",
            Self::Sound => "category.sound",
            Self::Maintenance => "category.maintenance",
        }
    }

    pub fn applets(self) -> &'static [Applet] {
        match self {
            Self::Look => &[Applet::Appearance, Applet::Display, Applet::Taskbar],
            Self::Hardware => &[Applet::Mouse, Applet::Keyboard],
            Self::Network => &[Applet::Network],
            Self::Users => &[Applet::Users],
            Self::Programs => &[
                Applet::Packages,
                Applet::Programs,
                Applet::Defaults,
                Applet::Startup,
            ],
            Self::Clock => &[Applet::Clock],
            Self::Sound => &[Applet::Sound],
            Self::Maintenance => &[Applet::Power, Applet::System, Applet::Services],
        }
    }

    /// Su applet, si es uno solo: se abre directo.
    pub fn only(self) -> Option<Applet> {
        match self.applets() {
            [applet] => Some(*applet),
            _ => None,
        }
    }

    pub fn icons(self) -> &'static [&'static str] {
        match self {
            Self::Look => &["preferences-desktop-theme"],
            Self::Hardware => &["input-keyboard"],
            Self::Maintenance => &["preferences-system", "computer"],
            other => other.applets()[0].icons(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_applet_has_one_category() {
        for applet in Applet::ALL {
            let homes = Category::ALL
                .iter()
                .filter(|category| category.applets().contains(&applet));
            assert_eq!(homes.count(), 1, "{applet:?}");
        }
        assert_eq!(Applet::named("display"), Some(Applet::Display));
        assert_eq!(Applet::named("applets"), None);
    }
}
