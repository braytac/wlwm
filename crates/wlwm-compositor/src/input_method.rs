//! Métodos de entrada, como fcitx o ibus, y teclados virtuales.
//!
//! Con la pantalla bloqueada no participan: no pueden leer la contraseña ni escribir nada.

use smithay::{
    backend::input::{Device as _, Event as _, InputEvent, KeyState, KeyboardKeyEvent},
    desktop::{PopupKind, PopupManager, utils::bbox_from_surface_tree},
    input::keyboard::KeymapFile,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Size},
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
        self.place_suggestions(&surface);
        if let Err(error) = self.popups.track_popup(PopupKind::from(surface)) {
            debug!(%error, "no se pudo mostrar la lista del método de entrada");
        }
    }

    fn popup_repositioned(&mut self, surface: PopupSurface) {
        self.place_suggestions(&surface);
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

/// Debajo de `text`, o arriba si no entra. Todo se mide desde el mismo punto.
fn beside(
    text: Rectangle<i32, Logical>,
    size: Size<i32, Logical>,
    area: Rectangle<i32, Logical>,
) -> Point<i32, Logical> {
    let (right, bottom) = (
        area.loc.x.saturating_add(area.size.w),
        area.loc.y.saturating_add(area.size.h),
    );
    let x = text.loc.x.min(right.saturating_sub(size.w)).max(area.loc.x);
    let below = text.loc.y.saturating_add(text.size.h);
    let above = text.loc.y.saturating_sub(size.h);
    let fits = below.saturating_add(size.h) <= bottom;
    let y = if fits || above < area.loc.y { below } else { above };
    (x, y).into()
}

impl Wlwm {
    /// Acomoda la lista de opciones del método de entrada al lado de lo que se escribe.
    pub(crate) fn place_suggestions(&self, popup: &PopupSurface) {
        let Some(parent) = popup.get_parent() else {
            return;
        };
        let Some(mut area) = self.monitor_around(&parent.surface) else {
            return;
        };
        // El cursor viene medido desde la superficie, que puede incluir una sombra.
        area.loc += parent.location.loc;
        let size = bbox_from_surface_tree(popup.wl_surface(), (0, 0)).size;
        popup.set_location(beside(popup.text_input_rectangle(), size, area));
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_never_cover_the_text_nor_leave_the_monitor() {
        let rect = |x, y, w, h| Rectangle::new((x, y).into(), (w, h).into());
        let area = rect(-100, -100, 800, 600);
        let size = (200, 30).into();
        assert_eq!(beside(rect(10, 20, 1, 16), size, area), (10, 36).into());
        assert_eq!(beside(rect(650, 480, 1, 16), size, area), (500, 450).into());
        assert_eq!(beside(rect(-300, 0, 1, 16), size, area), (-100, 16).into());
        // Un programa puede mandar cualquier número.
        let extremes = [i32::MIN, -1, 0, i32::MAX];
        for (x, y) in extremes.into_iter().flat_map(|x| extremes.map(|y| (x, y))) {
            beside(rect(x, y, i32::MAX, i32::MAX), size, area);
        }
    }
}
