//! Quién puede tener el teclado.
//!
//! Una ventana X11 necesita además el foco del lado del servidor X, que se da por su conexión.

use std::borrow::Cow;

use smithay::{
    backend::input::{InputTime, KeyState},
    desktop::PopupKind,
    input::{
        Seat,
        keyboard::{KeyboardTarget, KeysymHandle, ModifiersState},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Serial},
    wayland::seat::WaylandFocus,
    xwayland::X11Surface,
};

use crate::Wlwm;

#[derive(Debug, Clone, PartialEq)]
// Se guarda uno solo, y se copia poco: no vale la pena una indirección.
#[allow(clippy::large_enum_variant)]
pub enum KeyboardFocus {
    Wayland(WlSurface),
    /// Con su superficie, que ya tiene que existir.
    X11(X11Surface, WlSurface),
}

impl KeyboardFocus {
    pub fn surface(&self) -> &WlSurface {
        match self {
            Self::Wayland(surface) | Self::X11(_, surface) => surface,
        }
    }

    fn target(&self) -> &dyn KeyboardTarget<Wlwm> {
        match self {
            Self::Wayland(surface) => surface,
            Self::X11(window, _) => window,
        }
    }
}

impl From<PopupKind> for KeyboardFocus {
    fn from(popup: PopupKind) -> Self {
        Self::Wayland(popup.wl_surface().clone())
    }
}

impl From<KeyboardFocus> for WlSurface {
    fn from(focus: KeyboardFocus) -> Self {
        focus.surface().clone()
    }
}

impl WaylandFocus for KeyboardFocus {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        Some(Cow::Borrowed(self.surface()))
    }
}

impl IsAlive for KeyboardFocus {
    fn alive(&self) -> bool {
        match self {
            Self::Wayland(surface) => surface.alive(),
            Self::X11(window, _) => window.alive(),
        }
    }
}

impl KeyboardTarget<Wlwm> for KeyboardFocus {
    fn enter(&self, seat: &Seat<Wlwm>, data: &mut Wlwm, keys: Vec<KeysymHandle<'_>>, serial: Serial) {
        self.target().enter(seat, data, keys, serial);
    }

    fn leave(&self, seat: &Seat<Wlwm>, data: &mut Wlwm, serial: Serial) {
        self.target().leave(seat, data, serial);
    }

    fn key(
        &self,
        seat: &Seat<Wlwm>,
        data: &mut Wlwm,
        key: KeysymHandle<'_>,
        state: KeyState,
        serial: Serial,
        time: InputTime,
    ) {
        self.target().key(seat, data, key, state, serial, time);
    }

    fn key_repeat(
        &self,
        seat: &Seat<Wlwm>,
        data: &mut Wlwm,
        key: KeysymHandle<'_>,
        serial: Serial,
        time: InputTime,
    ) {
        self.target().key_repeat(seat, data, key, serial, time);
    }

    fn modifiers(&self, seat: &Seat<Wlwm>, data: &mut Wlwm, modifiers: ModifiersState, serial: Serial) {
        self.target().modifiers(seat, data, modifiers, serial);
    }
}
