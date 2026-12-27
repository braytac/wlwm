//! Teclado y puntero.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent, InputTime,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    desktop::Window,
    input::{
        keyboard::{FilterResult, Keycode, Keysym},
        pointer::{AxisFrame, ButtonEvent, CursorIcon, CursorImageStatus, Focus, GrabStartData, MotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER, Serial},
};

use crate::{
    Wlwm,
    geometry::{Edges, FramePart},
    grab::{Action, WindowGrab},
    state::Under,
    window::{self, Resize},
};

/// Botón izquierdo en `linux/input-event-codes.h`.
const BTN_LEFT: u32 = 0x110;

enum Shortcut {
    Close,
    /// Liberación de una tecla que ya tomó un atajo.
    Swallow,
}

impl Wlwm {
    pub fn process_input<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event } => self.key(event.key_code(), event.state(), event.time()),
            InputEvent::PointerMotionAbsolute { event } => {
                let area = self.area();
                let position = event.position_transformed(area.size) + area.loc.to_f64();
                self.pointer_motion(position, event.time());
            }
            InputEvent::PointerButton { event } => {
                self.pointer_button(event.button_code(), event.state(), event.time());
            }
            InputEvent::PointerAxis { event } => self.pointer_axis::<I>(&event),
            _ => {}
        }
    }

    pub fn key(&mut self, code: Keycode, key_state: KeyState, time: InputTime) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let shortcut = keyboard.input(self, code, key_state, serial, time, |state, modifiers, key| {
            if key_state == KeyState::Released {
                return if state.swallowed_keys.remove(&code) {
                    FilterResult::Intercept(Shortcut::Swallow)
                } else {
                    FilterResult::Forward
                };
            }
            if modifiers.alt && key.modified_sym() == Keysym::F4 {
                state.swallowed_keys.insert(code);
                return FilterResult::Intercept(Shortcut::Close);
            }
            FilterResult::Forward
        });
        if let Some(Shortcut::Close) = shortcut
            && let Some(toplevel) = self.focused().and_then(|w| w.toplevel())
        {
            toplevel.send_close();
        }
    }

    pub fn pointer_motion(&mut self, position: Point<f64, Logical>, time: InputTime) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let area = self.area().to_f64();
        let position = position.constrain(area);

        let under = self.under(position);
        let focus = match &under {
            Under::Surface(_, surface, origin) => Some((surface.clone(), *origin)),
            _ => None,
        };
        if focus.is_none() && !pointer.is_grabbed() {
            self.client_cursor = CursorImageStatus::default_named();
        }
        let hovered = match under {
            Under::Frame(window, part) if !pointer.is_grabbed() => Some((window, part)),
            _ => None,
        };
        self.hovered = hovered;

        pointer.motion(
            self,
            focus,
            &MotionEvent {
                location: position,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
        self.queue_redraw();
    }

    /// Recalcula qué hay bajo el puntero después de que cambian las ventanas.
    pub(crate) fn refresh_pointer(&mut self) {
        if let Some(pointer) = self.seat.get_pointer() {
            self.pointer_motion(pointer.current_location(), InputTime::now());
        }
    }

    pub fn pointer_button(&mut self, button: u32, button_state: ButtonState, time: InputTime) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let location = pointer.current_location();

        if button_state == ButtonState::Pressed && !pointer.is_grabbed() {
            match self.under(location) {
                Under::Surface(window, ..) => self.focus(Some(&window)),
                Under::Frame(window, part) => {
                    self.focus(Some(&window));
                    if button == BTN_LEFT {
                        self.press_frame(window, part, location, serial);
                    }
                }
                Under::Nothing => self.focus(None),
            }
        } else if button_state == ButtonState::Released && button == BTN_LEFT {
            // Como en Windows, cierra solo si se suelta sobre el mismo botón.
            if let Some(window) = self.closing.take()
                && matches!(self.under(location), Under::Frame(w, FramePart::Close) if w == window)
                && let Some(toplevel) = window.toplevel()
            {
                toplevel.send_close();
            }
        }

        pointer.button(
            self,
            &ButtonEvent {
                button,
                state: button_state,
                serial,
                time,
            },
        );
        pointer.frame(self);
        if button_state == ButtonState::Released && !pointer.is_grabbed() {
            self.refresh_pointer();
        }
    }

    fn press_frame(
        &mut self,
        window: Window,
        part: FramePart,
        location: Point<f64, Logical>,
        serial: Serial,
    ) {
        let start = GrabStartData {
            focus: None,
            button: BTN_LEFT,
            location,
        };
        match part {
            FramePart::Close => self.closing = Some(window),
            FramePart::Title => self.grab_window(window, start, Action::Move, serial),
            FramePart::Edge(edges) => self.grab_window(window, start, Action::Resize(edges), serial),
        }
    }

    pub(crate) fn grab_window(
        &mut self,
        window: Window,
        start: GrabStartData<Self>,
        action: Action,
        serial: Serial,
    ) {
        let (Some(initial), Some(pointer)) = (self.space.element_geometry(&window), self.seat.get_pointer())
        else {
            return;
        };
        self.hovered = None;
        self.grab_cursor = Some(match action {
            Action::Move => CursorIcon::Default,
            Action::Resize(edges) => edge_cursor(edges),
        });
        if let Action::Resize(edges) = action {
            window::resize(&window).set(Some(Resize {
                edges,
                initial,
                last_configure: None,
            }));
        }
        let cursor = self.grab_cursor;
        let grab = WindowGrab {
            start,
            window,
            initial,
            action,
        };
        pointer.set_grab(self, grab, serial, Focus::Clear);
        // Si reemplazó a otro arrastre, el anterior borró el cursor al terminar.
        self.grab_cursor = cursor;
    }

    fn pointer_axis<I: InputBackend>(&mut self, event: &I::PointerAxisEvent) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let source = event.source();
        let mut frame = AxisFrame::new(event.time()).source(source);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let v120 = event.amount_v120(axis);
            // Un paso de rueda son 120 unidades y 15 píxeles.
            let amount = event
                .amount(axis)
                .or_else(|| v120.map(|steps| steps * 15.0 / 120.0))
                .unwrap_or(0.0);
            if amount != 0.0 {
                frame = frame.value(axis, amount);
                if let Some(steps) = v120 {
                    frame = frame.v120(axis, steps as i32);
                }
            } else if source == AxisSource::Finger && event.amount(axis).is_some() {
                frame = frame.stop(axis);
            }
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// Cursor que corresponde mostrar ahora.
    #[cfg_attr(not(feature = "dev-winit"), expect(dead_code, reason = "lo usa el backend"))]
    pub(crate) fn cursor(&self) -> CursorImageStatus {
        if let Some(icon) = self.grab_cursor {
            return CursorImageStatus::Named(icon);
        }
        match &self.hovered {
            Some((_, FramePart::Edge(edges))) => CursorImageStatus::Named(edge_cursor(*edges)),
            Some(_) => CursorImageStatus::default_named(),
            None => self.client_cursor.clone(),
        }
    }
}

fn edge_cursor(edges: Edges) -> CursorIcon {
    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) | (_, true, _, true) => CursorIcon::NwseResize,
        (_, true, true, _) | (true, _, _, true) => CursorIcon::NeswResize,
        (true, ..) | (_, true, ..) => CursorIcon::EwResize,
        _ => CursorIcon::NsResize,
    }
}
