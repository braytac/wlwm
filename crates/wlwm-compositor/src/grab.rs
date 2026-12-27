//! Arrastre de una ventana para moverla o redimensionarla.

use smithay::{
    desktop::Window,
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent, GrabStartData, MotionEvent, PointerGrab, PointerInnerHandle,
        RelativeMotionEvent,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel, wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point},
};

use crate::{
    Wlwm,
    geometry::{Edges, Rect, keep_reachable, resized},
    window::{self, Resize},
};

pub enum Action {
    Move,
    Resize(Edges),
}

pub struct WindowGrab {
    pub start: GrabStartData<Wlwm>,
    pub window: Window,
    pub initial: Rect,
    pub action: Action,
}

impl WindowGrab {
    fn drag(&mut self, state: &mut Wlwm, pointer: Point<f64, Logical>) {
        let delta = pointer - self.start.location;
        match self.action {
            Action::Move => {
                let mut target = self.initial;
                target.loc += delta.to_i32_round();
                target.size = self.window.geometry().size;
                let loc = keep_reachable(target, window::has_frame(&self.window), state.area());
                state.space.map_element(self.window.clone(), loc, false);
            }
            Action::Resize(edges) => {
                let Some(toplevel) = self.window.toplevel() else {
                    return;
                };
                let (min, max) = window::size_limits(&self.window);
                let size = resized(self.initial.size, edges, delta, min, max);
                toplevel.with_pending_state(|pending| {
                    pending.states.set(xdg_toplevel::State::Resizing);
                    pending.size = Some(size);
                });
                toplevel.send_pending_configure();
            }
        }
        state.queue_redraw();
    }
}

impl PointerGrab<Wlwm> for WindowGrab {
    fn motion(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // Durante el arrastre ningún cliente recibe el puntero.
        handle.motion(state, None, event);
        if self.window.alive() && state.space.elements().any(|w| *w == self.window) {
            self.drag(state, event.location);
        } else {
            handle.unset_grab(self, state, event.serial, event.time, true);
        }
    }

    fn button(&mut self, state: &mut Wlwm, handle: &mut PointerInnerHandle<'_, Wlwm>, event: &ButtonEvent) {
        handle.button(state, event);
        if handle.current_pressed().is_empty() {
            handle.unset_grab(self, state, event.serial, event.time, true);
        }
    }

    fn unset(&mut self, state: &mut Wlwm) {
        state.grab_cursor = None;
        state.queue_redraw();
        let (Action::Resize(edges), Some(toplevel)) = (&self.action, self.window.toplevel()) else {
            return;
        };
        if !self.window.alive() {
            return;
        }
        toplevel.with_pending_state(|pending| {
            pending.states.unset(xdg_toplevel::State::Resizing);
        });
        // El borde opuesto sigue fijo hasta que el cliente confirme el último tamaño.
        let resize = toplevel.send_pending_configure().map(|serial| Resize {
            edges: *edges,
            initial: self.initial,
            last_configure: Some(serial),
        });
        window::resize(&self.window).set(resize);
    }

    fn start_data(&self) -> &GrabStartData<Wlwm> {
        &self.start
    }

    fn relative_motion(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(state, None, event);
    }

    fn axis(&mut self, state: &mut Wlwm, handle: &mut PointerInnerHandle<'_, Wlwm>, details: AxisFrame) {
        handle.axis(state, details);
    }

    fn frame(&mut self, state: &mut Wlwm, handle: &mut PointerInnerHandle<'_, Wlwm>) {
        handle.frame(state);
    }

    fn gesture_swipe_begin(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(state, event);
    }

    fn gesture_swipe_update(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(state, event);
    }

    fn gesture_swipe_end(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(state, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(state, event);
    }

    fn gesture_pinch_update(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(state, event);
    }

    fn gesture_pinch_end(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(state, event);
    }

    fn gesture_hold_begin(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(state, event);
    }

    fn gesture_hold_end(
        &mut self,
        state: &mut Wlwm,
        handle: &mut PointerInnerHandle<'_, Wlwm>,
        event: &GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(state, event);
    }
}
