//! `ext-session-lock`: la pantalla bloqueada.
//!
//! Mientras está bloqueada solo se dibuja lo del bloqueador y solo él recibe el teclado y el
//! puntero. Si se cae, la pantalla sigue bloqueada y se abre otro.

use std::time::{Duration, Instant};

use smithay::{
    backend::{input::InputTime, renderer::utils::with_renderer_surface_state},
    desktop::PopupManager,
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{
            DisplayHandle, Resource,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
};
use tracing::{info, warn};
use wlwm_ipc::Event;

use crate::Wlwm;

/// Si un monitor no muestra nada en este tiempo, no hay nada que tapar en él.
const PATIENCE: Duration = Duration::from_secs(1);
/// Espera máxima antes de volver a abrir un bloqueador que se cae.
const LONGEST: Duration = Duration::from_secs(30);

pub struct LockState {
    manager: SessionLockManagerState,
    phase: Phase,
    /// Dueño del bloqueo.
    owner: Option<ExtSessionLockV1>,
    surfaces: Vec<(Output, LockSurface)>,
    /// Veces seguidas que se cayó, y la última.
    falls: (u32, Option<Instant>),
}

enum Phase {
    Open,
    /// Ya no se ve ni se usa nada de la sesión, pero falta que lo muestren estos monitores.
    Closing {
        locker: SessionLocker,
        waiting: Vec<(Output, Cover)>,
    },
    Locked,
}

/// Qué falta para que un monitor deje de mostrar la sesión.
#[derive(Clone, Copy, PartialEq)]
enum Cover {
    Undrawn,
    Drawn,
}

impl LockState {
    pub fn new(display: &DisplayHandle) -> Self {
        Self {
            manager: SessionLockManagerState::new::<Wlwm, _>(display, |_| true),
            phase: Phase::Open,
            owner: None,
            surfaces: Vec::new(),
            falls: (0, None),
        }
    }

    /// Verdadero desde que se pide el bloqueo hasta la contraseña correcta.
    pub fn is_on(&self) -> bool {
        !matches!(self.phase, Phase::Open)
    }

    pub fn surface_on(&self, output: &Output) -> Option<&WlSurface> {
        self.surfaces
            .iter()
            .find(|(other, surface)| other == output && surface.alive())
            .map(|(_, surface)| surface.wl_surface())
    }

    fn has_owner(&self) -> bool {
        self.owner.as_ref().is_some_and(Resource::is_alive)
    }
}

impl SessionLockHandler for Wlwm {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.protocols.lock.manager
    }

    fn lock(&mut self, locker: SessionLocker) {
        let lock = &mut self.protocols.lock;
        if matches!(lock.phase, Phase::Closing { .. }) || (lock.is_on() && lock.has_owner()) {
            // Al soltar `locker`, el segundo bloqueador se entera de que llegó tarde.
            return;
        }
        info!("se bloquea la pantalla");
        lock.owner = Some(locker.ext_session_lock().clone());
        let again = lock.is_on();
        lock.surfaces.clear();
        if again {
            // Reemplaza a uno que se cayó: la sesión ya estaba tapada.
            locker.lock();
            return;
        }
        let waiting = self.outputs().map(|output| (output.clone(), Cover::Undrawn));
        self.protocols.lock.phase = Phase::Closing {
            waiting: waiting.collect(),
            locker,
        };
        self.leave_session();
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(PATIENCE), |_, _, state| {
                state.confirm_lock();
                TimeoutAction::Drop
            });
        if let Err(error) = timer {
            warn!(%error, "no se pudo programar el bloqueo");
            self.confirm_lock();
        }
        self.queue_redraw();
    }

    fn unlock(&mut self) {
        info!("se desbloquea la pantalla");
        self.open_session();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let lock = &mut self.protocols.lock;
        if lock.owner.as_ref() != Some(surface.ext_session_lock()) {
            return;
        }
        let Some(output) = Output::from_resource(&output) else {
            return;
        };
        lock.surfaces.retain(|(other, _)| *other != output);
        lock.surfaces.push((output, surface));
        self.size_lock();
    }

    fn lock_destroyed(&mut self, lock: &ExtSessionLockV1) {
        // Se arrepintió antes de que se confirmara.
        let state = &self.protocols.lock;
        if state.owner.as_ref() == Some(lock) && matches!(state.phase, Phase::Closing { .. }) {
            self.open_session();
        }
    }
}

impl Wlwm {
    pub fn is_locked(&self) -> bool {
        self.protocols.lock.is_on()
    }

    /// Pide el bloqueo de la pantalla al programa configurado.
    pub fn lock_screen(&mut self) {
        if self.is_locked() {
            self.broadcast(&Event::LockAgain);
        } else {
            let command = self.config.lock.command.clone();
            self.spawn(&command);
        }
    }

    /// Abre el protector de pantalla, que también tapa la sesión.
    pub(crate) fn start_saver(&mut self) {
        if !self.is_locked() {
            let command = self.config.lock.saver_command();
            self.spawn(&command);
        }
    }

    /// Suelta todo lo que un programa o wlwm tenían agarrado.
    fn leave_session(&mut self) {
        self.close_menu();
        self.close_snap_panel();
        self.close_overview();
        self.stop_repeating(None);
        (self.logo_alone, self.pressed, self.hovered) = (None, None, None);
        (self.snap, self.dropped, self.drag_icon) = (None, None, None);
        let serial = SERIAL_COUNTER.next_serial();
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.unset_grab(self, serial, InputTime::now());
        }
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.unset_grab(self);
        }
        for window in self.recent.clone() {
            if let Some(toplevel) = window.toplevel() {
                self.dismiss_popups(toplevel.wl_surface());
            }
        }
        self.grab_cursor = None;
        self.refresh_keyboard_focus();
        self.refresh_pointer();
    }

    fn dismiss_popups(&mut self, root: &WlSurface) {
        let popups: Vec<_> = PopupManager::popups_for_surface(root)
            .map(|(popup, _)| popup)
            .collect();
        for popup in popups.iter().rev() {
            if let Err(error) = PopupManager::dismiss_popup(root, popup) {
                warn!(%error, "quedó un menú abierto al bloquear");
            }
        }
    }

    fn open_session(&mut self) {
        let lock = &mut self.protocols.lock;
        (lock.phase, lock.owner) = (Phase::Open, None);
        lock.falls = (0, None);
        lock.surfaces.clear();
        self.refresh_keyboard_focus();
        self.refresh_pointer();
        self.queue_redraw();
        self.broadcast(&Event::Locked(false));
    }

    /// `output` acaba de dibujar un cuadro. `shown` si ya se ve.
    pub(crate) fn cover(&mut self, output: &Output, shown: bool) {
        let Phase::Closing { waiting, .. } = &mut self.protocols.lock.phase else {
            return;
        };
        if shown {
            waiting.retain(|(other, _)| other != output);
        } else if let Some((_, cover)) = waiting.iter_mut().find(|(other, _)| other == output) {
            *cover = Cover::Drawn;
        }
        if waiting.is_empty() {
            self.confirm_lock();
        }
    }

    /// Llegó a la pantalla un cuadro de `output`. No cuenta si se dibujó antes del bloqueo.
    pub(crate) fn cover_shown(&mut self, output: &Output) {
        if let Phase::Closing { waiting, .. } = &self.protocols.lock.phase
            && waiting.contains(&(output.clone(), Cover::Drawn))
        {
            self.cover(output, true);
        }
    }

    fn confirm_lock(&mut self) {
        let lock = &mut self.protocols.lock;
        if !matches!(lock.phase, Phase::Closing { .. }) {
            return;
        }
        if let Phase::Closing { locker, .. } = std::mem::replace(&mut lock.phase, Phase::Locked) {
            locker.lock();
        }
        self.broadcast(&Event::Locked(true));
    }

    /// Les da a las superficies del bloqueador el tamaño de su monitor.
    pub(crate) fn size_lock(&mut self) {
        let known: Vec<Output> = self.outputs().cloned().collect();
        self.protocols
            .lock
            .surfaces
            .retain(|(output, surface)| surface.alive() && known.contains(output));
        for (output, surface) in &self.protocols.lock.surfaces {
            let size = self.output_rect(output).size;
            let size = (size.w.max(1) as u32, size.h.max(1) as u32);
            surface.with_pending_state(|state| state.size = Some(size.into()));
            surface.send_configure();
        }
    }

    /// Verdadero si `surface` es del bloqueador.
    pub(crate) fn commit_lock(&mut self, surface: &WlSurface) -> bool {
        let ours = |(_, lock): &(Output, LockSurface)| lock.wl_surface() == surface;
        if !self.protocols.lock.surfaces.iter().any(ours) {
            return false;
        }
        self.refresh_keyboard_focus();
        if self
            .seat
            .get_pointer()
            .is_some_and(|pointer| pointer.current_focus().is_none())
        {
            self.refresh_pointer();
        }
        true
    }

    /// A quién le toca el teclado: a la superficie donde está el puntero, si ya muestra algo.
    pub(crate) fn lock_focus(&self) -> Option<WlSurface> {
        let lock = &self.protocols.lock;
        let shown = |surface: &&WlSurface| {
            with_renderer_surface_state(surface, |state| state.buffer().is_some()) == Some(true)
        };
        self.current_output()
            .and_then(|output| lock.surface_on(&output))
            .filter(shown)
            .or_else(|| {
                let mut all = self.outputs().filter_map(|output| lock.surface_on(output));
                all.find(shown)
            })
            .cloned()
    }

    pub(crate) fn lock_under(&self, point: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_at(point)?;
        let surface = self.protocols.lock.surface_on(&output)?;
        Some((surface.clone(), self.output_rect(&output).loc.to_f64()))
    }

    /// Abre otro bloqueador si el que había se cayó.
    pub(crate) fn watch_lock(&mut self) {
        let lock = &mut self.protocols.lock;
        if !lock.is_on() || lock.owner.is_none() || lock.has_owner() {
            return;
        }
        lock.owner = None;
        lock.surfaces.clear();
        // Que se caiga antes de confirmarse tampoco abre la sesión.
        let (falls, last) = lock.falls;
        let falls = if last.is_none_or(|last| last.elapsed() > LONGEST) {
            0
        } else {
            falls
        };
        let wait = match falls {
            0 => Duration::ZERO,
            falls => Duration::from_secs(1 << falls.min(5)).min(LONGEST),
        };
        lock.falls = (falls + 1, Some(Instant::now()));
        warn!(espera = ?wait, "el bloqueador se cayó: la pantalla sigue bloqueada y se abre otro");
        self.confirm_lock();
        self.reopen_lock(wait);
        self.queue_redraw();
    }

    fn reopen_lock(&mut self, wait: Duration) {
        let timer = Timer::from_duration(wait);
        let source = self.loop_handle.insert_source(timer, |_, _, state| {
            let lock = &mut state.protocols.lock;
            if !lock.is_on() || lock.has_owner() {
                return TimeoutAction::Drop;
            }
            let command = state.config.lock.command.clone();
            state.spawn(&command);
            // Pudo no llegar a bloquear, por ejemplo si se cayó al arrancar.
            TimeoutAction::ToDuration(LONGEST)
        });
        if let Err(error) = source {
            warn!(%error, "no se pudo volver a abrir el bloqueador");
        }
    }
}
