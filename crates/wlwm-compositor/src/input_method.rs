//! Métodos de entrada, como fcitx o ibus, y teclados virtuales.
//!
//! Con la pantalla bloqueada no participan: no pueden leer la contraseña ni escribir nada.

use smithay::{
    backend::input::{Device as _, Event as _, InputEvent, KeyState, KeyboardKeyEvent},
    desktop::{PopupKind, PopupManager},
    input::keyboard::KeymapFile,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle, SERIAL_COUNTER},
    wayland::{
        input_method::{InputMethodHandler, InputMethodSeat, PopupSurface},
        text_input::TextInputActivation,
        virtual_keyboard::{
            VirtualKeyboardBackend, VirtualKeyboardDevice, VirtualKeyboardHandler,
            VirtualKeyboardSpecialEvent,
        },
    },
};
use tracing::debug;

use crate::Wlwm;

impl TextInputActivation for Wlwm {}

impl InputMethodHandler for Wlwm {
    fn new_popup(&mut self, surface: PopupSurface) {
        if let Err(error) = self.popups.track_popup(PopupKind::from(surface)) {
            debug!(%error, "no se pudo mostrar la lista del método de entrada");
        }
    }

    fn popup_repositioned(&mut self, _: PopupSurface) {
        self.queue_redraw();
    }

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        if let Some(parent) = surface.get_parent().map(|parent| parent.surface.clone())
            && let Err(error) = PopupManager::dismiss_popup(&parent, &PopupKind::from(surface))
        {
            debug!(%error, "la lista del método de entrada ya no estaba");
        }
        self.queue_redraw();
    }

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        let window = self.any_window(parent);
        window.map(|window| window.geometry()).unwrap_or_default()
    }
}

impl VirtualKeyboardHandler for Wlwm {
    fn process_virtual_keyboard_event(&mut self, event: InputEvent<VirtualKeyboardBackend>) {
        match event {
            InputEvent::Keyboard { event } => {
                // Lo que ya estaba apretado al bloquear se suelta igual.
                if self.is_locked() && event.state() == KeyState::Pressed {
                    return;
                }
                let device = event.device();
                self.use_keymap_of(&device);
                if self.is_from_input_method(&device) {
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        // Devuelve lo que no usó. Si pasara por él otra vez no terminaría nunca.
                        let serial = SERIAL_COUNTER.next_serial();
                        let (code, state, time) = (event.key_code(), event.state(), event.time());
                        keyboard.input_forward_bypassing_grab(self, code, state, serial, time, true);
                    }
                } else {
                    let source = Some(device.source());
                    self.key_from(source, event.key_code(), event.state(), event.time());
                }
            }
            InputEvent::Special(VirtualKeyboardSpecialEvent::Modifiers {
                device,
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            }) => {
                // Los del método de entrada son los del teclado de verdad.
                if self.is_locked() || self.is_from_input_method(&device) {
                    return;
                }
                self.use_keymap_of(&device);
                if let Some(keyboard) = self.seat.get_keyboard() {
                    keyboard.with_xkb_state(self, |mut context| {
                        context.set_modifier_mask(mods_depressed, mods_latched, mods_locked, group)
                    });
                }
            }
            InputEvent::DeviceRemoved { .. } => self.forget_virtual_modifiers(),
            _ => {}
        }
    }
}

impl Wlwm {
    fn is_from_input_method(&self, device: &VirtualKeyboardDevice) -> bool {
        let client = self.seat.input_method().keyboard_grab_client();
        client.is_some() && client == device.client()
    }

    /// Los códigos de cada teclado virtual solo tienen sentido con su propio mapa.
    fn use_keymap_of(&mut self, device: &VirtualKeyboardDevice) {
        let (Some(keymap), Some(keyboard)) = (device.keymap(), self.seat.get_keyboard()) else {
            return;
        };
        let current = keyboard.keymap_file();
        if keymap.id() == current.id() {
            return;
        }
        match keyboard.set_keymap_from_keymap_file(self, keymap) {
            Ok(()) => {
                self.replaced_keymap.get_or_insert(current);
            }
            Err(error) => debug!(%error, id = device.id(), "mapa de teclado inválido"),
        }
    }

    /// Un teclado virtual que se fue pudo dejar Shift o Ctrl apretados.
    fn forget_virtual_modifiers(&mut self) {
        self.restore_keymap();
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard.pressed_keys().is_empty() {
            let now = keyboard.modifier_state().serialized;
            keyboard.with_xkb_state(self, |mut context| {
                context.set_modifier_mask(0, 0, now.locked, now.layout_effective)
            });
        }
    }

    /// Vuelve al mapa configurado, con la distribución que estaba en uso.
    pub(crate) fn restore_keymap(&mut self) {
        let Some(keymap) = self.replaced_keymap.take() else {
            return;
        };
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if let Err(error) = keyboard.set_keymap_from_keymap_file(self, keymap) {
            return debug!(%error, "no se pudo volver al mapa de teclado");
        }
        self.set_keyboard_layout(self.keyboard_layouts.1);
    }
}

/// El mapa configurado, mientras un teclado virtual usa el suyo.
pub(crate) type ReplacedKeymap = Option<KeymapFile>;
