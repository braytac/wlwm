//! Arrastre de una ventana para moverla o redimensionarla.

use smithay::{
    desktop::Window,
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent, GrabStartData, MotionEvent, PointerGrab, PointerInnerHandle,
        RelativeMotionEvent,
    },
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel, wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point},
};

use crate::{
    Wlwm,
    geometry::{Edges, Layout, Rect, anchored, keep_reachable, resized, snap_at, torn_off},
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
    /// Contenido al que vuelve si termina acoplada.
    pub restore: Option<Rect>,
}

/// Ventana que se soltó sobre una zona de acople. Se acomoda al terminar el evento: durante el
/// arrastre el puntero está en uso y no se puede volver a consultar.
pub struct Dropped {
    window: Window,
    output: Output,
    layout: Layout,
    restore: Option<Rect>,
}

impl Wlwm {
    pub(crate) fn finish_drop(&mut self) {
        let Some(dropped) = self.dropped.take() else {
            return;
        };
        self.set_layout(&dropped.window, dropped.layout, Some(dropped.output));
        if dropped.restore.is_some() {
            window::data(&dropped.window).restore.set(dropped.restore);
        }
    }
}

/// Cuánto hay que arrastrar una ventana acomodada para soltarla.
const TEAR_DISTANCE: f64 = 4.0;

impl WindowGrab {
    fn drag(&mut self, state: &mut Wlwm, pointer: Point<f64, Logical>) {
        let delta = pointer - self.start.location;
        match self.action {
            Action::Move => {
                if window::data(&self.window).layout.get() != Layout::Floating {
                    if delta.x.hypot(delta.y) < TEAR_DISTANCE {
                        return;
                    }
                    self.tear_off(state);
                }
                let mut target = self.initial;
                target.loc += delta.to_i32_round();
                target.size = self.window.geometry().size;
                let loc = keep_reachable(target, state.shape(&self.window).trim, state.bounds(pointer));
                state.place(&self.window, loc);
                state.snap = self.snap_target(state, pointer);
            }
            Action::Resize(edges) => {
                let (min, max) = window::size_limits(&self.window);
                let size = resized(self.initial.size, edges, delta, min, max);
                let Some(toplevel) = self.window.toplevel() else {
                    // X11 no confirma tamaños: se ubica con el que se pide.
                    state.configure(&self.window, Some(size));
                    state.place(&self.window, anchored(self.initial, edges, size));
                    state.queue_redraw();
                    return;
                };
                toplevel.with_pending_state(|pending| {
                    pending.states.set(xdg_toplevel::State::Resizing);
                    pending.size = Some(size);
                });
                toplevel.send_pending_configure();
            }
        }
        state.queue_redraw();
    }

    /// Vuelve al tamaño libre, con el título bajo el puntero.
    fn tear_off(&mut self, state: &mut Wlwm) {
        let data = window::data(&self.window);
        let current = self.initial;
        let size = data.restore.take().map_or(current.size, |rect| rect.size);
        let mut rect = torn_off(current, size, self.start.location);
        data.layout.set(Layout::Floating);
        // Una ventana sin marco se tomó de su contenido; una con marco, del título.
        let title = state.shape(&self.window).trim.title;
        rect.loc.y = rect.loc.y.max(current.loc.y - title);
        state.configure(&self.window, Some(size));
        self.initial = rect;
    }

    fn snap_target(&self, state: &Wlwm, pointer: Point<f64, Logical>) -> Option<(Output, Layout)> {
        if !state.shape(&self.window).maximizable {
            return None;
        }
        let output = state.output_at(pointer)?;
        let layout = snap_at(state.output_rect(&output), pointer)?;
        Some((output, layout))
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
        if self.window.alive() && state.is_shown(&self.window) {
            self.drag(state, event.location);
        } else {
            handle.unset_grab(self, state, event.serial, event.time, true);
        }
    }

    fn button(&mut self, state: &mut Wlwm, handle: &mut PointerInnerHandle<'_, Wlwm>, event: &ButtonEvent) {
        handle.button(state, event);
        if handle.current_pressed().is_empty() {
            let snap = state.snap.take();
            handle.unset_grab(self, state, event.serial, event.time, true);
            if let Some((output, layout)) = snap
                && self.window.alive()
            {
                state.dropped = Some(Dropped {
                    window: self.window.clone(),
                    output,
                    layout,
                    restore: self.restore,
                });
            }
        }
    }

    fn unset(&mut self, state: &mut Wlwm) {
        state.grab_cursor = None;
        state.snap = None;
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
        window::data(&self.window).resize.set(resize);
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
