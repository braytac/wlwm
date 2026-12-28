//! Lo que se sabe del equipo y de los demás programas: se muestra junto al reloj y en sus paneles.

use crate::{
    audio::Audio,
    bus::{
        battery::Battery,
        bluetooth::Bluetooth,
        network::Network,
        notify::Notice,
        power::Power,
        tray::{Item, Status},
    },
};

/// Notificaciones que se guardan. Al pasarse se olvida la más vieja.
pub const MAX_NOTICES: usize = 100;

/// Lo que falta o no tiene hardware queda vacío, y no se muestra.
#[derive(Debug, Clone, Default)]
pub struct System {
    pub audio: Option<Audio>,
    pub network: Option<Network>,
    pub bluetooth: Option<Bluetooth>,
    pub battery: Option<Battery>,
    /// Brillo de la pantalla, de 0 a 100.
    pub brightness: Option<u8>,
    pub keyboard: Keyboard,
    /// Íconos de otros programas.
    pub tray: Vec<Item>,
    /// La más nueva primero.
    pub notices: Vec<Saved>,
    /// Llegó una desde la última vez que se miraron.
    pub unread: bool,
    /// Formas de salir que permite el equipo.
    pub power: Vec<Power>,
}

/// Distribuciones de teclado, con su nombre corto.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Keyboard {
    pub layouts: Vec<String>,
    pub active: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub notice: Notice,
    /// Segundos desde 1970.
    pub time: i64,
}

impl System {
    /// Íconos a la vista, en el orden que eligió el usuario, y los del panel de ocultos.
    pub fn split_tray(&self, shown: &[String]) -> (Vec<&Item>, Vec<&Item>) {
        let place = |item: &Item| shown.iter().position(|id| *id == item.id);
        let (mut visible, hidden): (Vec<_>, Vec<_>) = self
            .tray
            .iter()
            .filter(|item| item.status != Status::Passive)
            // El que pide atención se ve aunque esté oculto.
            .partition(|item| place(item).is_some() || item.status == Status::NeedsAttention);
        visible.sort_by_key(|item| place(item).map_or(0, |place| place + 1));
        (visible, hidden)
    }

    /// Guarda una notificación, en lugar de la que tenía el mismo número. Devuelve las que se
    /// olvidan para hacerle lugar.
    pub fn save(&mut self, saved: Saved) -> Vec<u32> {
        self.notices.retain(|other| other.notice.id != saved.notice.id);
        self.notices.insert(0, saved);
        let keep = MAX_NOTICES.min(self.notices.len());
        self.notices.drain(keep..).map(|old| old.notice.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{notice, tray_item};

    #[test]
    fn icons_are_hidden_until_they_are_chosen() {
        let mut system = System {
            tray: ["a", "b", "c", "d"].map(tray_item).to_vec(),
            ..System::default()
        };
        system.tray[3].status = Status::Passive;
        let ids = |items: Vec<&Item>| items.iter().map(|item| item.id.clone()).collect::<Vec<_>>();
        let shown = ["c".to_owned(), "a".to_owned(), "d".to_owned()];
        let (visible, hidden) = system.split_tray(&shown);
        assert_eq!(
            (ids(visible), ids(hidden)),
            (vec!["c".into(), "a".into()], vec!["b".into()])
        );
        system.tray[1].status = Status::NeedsAttention;
        let (visible, hidden) = system.split_tray(&shown);
        assert_eq!((ids(visible)[0].as_str(), hidden.len()), ("b", 0));
    }

    #[test]
    fn old_notices_are_forgotten() {
        let mut system = System::default();
        let mut save = |id| {
            system.save(Saved {
                notice: notice(id, "Hola"),
                time: 0,
            })
        };
        for id in 1..=MAX_NOTICES as u32 {
            assert!(save(id).is_empty());
        }
        // Un reemplazo no ocupa otro lugar.
        assert!(save(5).is_empty());
        assert_eq!(save(500), [1]);
        assert_eq!(system.notices[0].notice.id, 500);
    }
}
