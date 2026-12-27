//! Pedidos de los clientes.
//!
//! Todo lo que llega acá lo controla un cliente: los datos que no cierran se ignoran.

use smithay::{
    backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state},
    desktop::{
        PopupGrab, PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, Window,
        find_popup_root_surface, get_popup_toplevel_coords,
    },
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DnDGrab, DndGrabHandler, GrabType, Source},
        pointer::{CursorImageStatus, Focus, GrabStartData},
    },
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as XdgMode,
            shell::server::xdg_toplevel::ResizeEdge,
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
            Mode as KdeMode, OrgKdeKwinServerDecoration,
        },
        wayland_server::{
            Client, Resource, WEnum,
            protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent, is_sync_subsurface,
        },
        output::OutputHandler,
        pointer_constraints::PointerConstraintsHandler,
        selection::{
            SelectionHandler,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus},
        },
        shell::{
            kde::decoration::{KdeDecorationHandler, KdeDecorationState},
            xdg::{
                PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
                decoration::XdgDecorationHandler,
            },
        },
        shm::{ShmHandler, ShmState},
    },
};
use tracing::debug;

use crate::{
    Wlwm,
    geometry::{Edges, anchored},
    grab::Action,
    state::{ClientState, same_client},
    window,
};

smithay::delegate_dispatch2!(Wlwm);

impl CompositorHandler for Wlwm {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        // Los clientes entran solo por `state::listen`, que siempre les asigna estos datos.
        &client
            .get_data::<ClientState>()
            .expect("cliente sin ClientState")
            .compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.queue_redraw();
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.window_for(&root) {
                window.on_commit();
            }
        }
        self.commit_toplevel(surface);
        self.commit_popup(surface);
    }
}

impl Wlwm {
    fn commit_toplevel(&mut self, surface: &WlSurface) {
        let has_content =
            with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false);

        if let Some(index) = self.unmapped.iter().position(|w| window::owns(w, surface)) {
            if has_content {
                let window = self.unmapped.remove(index);
                window.on_commit();
                self.map_window(window);
            } else if let Some(toplevel) = self.unmapped[index].toplevel()
                && !toplevel.is_initial_configure_sent()
            {
                toplevel.send_configure();
            }
            return;
        }

        let Some(window) = self.window_for(surface).cloned() else {
            return;
        };
        if has_content {
            self.finish_resize(&window);
        } else {
            self.unmap_window(&window);
            self.unmapped.push(window);
        }
    }

    /// Acomoda la ventana al tamaño que confirmó el cliente.
    fn finish_resize(&mut self, window: &Window) {
        let (Some(resize), Some(toplevel)) = (window::resize(window).get(), window.toplevel()) else {
            return;
        };
        let loc = anchored(resize.initial, resize.edges, window.geometry().size);
        self.space.relocate_element(window, loc);
        let acked = toplevel.with_committed_state(|state| state.is_some())
            && toplevel.with_cached_state(|cached| {
                let acked = cached.last_acked.as_ref().map(|configure| configure.serial);
                resize.last_configure.is_some_and(|last| acked >= Some(last))
            });
        if acked {
            window::resize(window).set(None);
        }
    }

    fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
            && let Err(error) = popup.send_configure()
        {
            debug!(%error, "no se pudo configurar un menú emergente");
        }
    }

    /// Reubica un menú emergente para que entre en la pantalla.
    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Some(content) = find_popup_root_surface(&kind)
            .ok()
            .and_then(|root| self.window_for(&root))
            .and_then(|window| self.space.element_geometry(window))
        else {
            return;
        };
        // El posicionador trabaja en coordenadas de la superficie madre.
        let mut target = self.area();
        target.loc -= content.loc + get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// Datos del arrastre que pidió un cliente, si el botón sigue pulsado sobre él.
    fn requested_grab(&self, surface: &WlSurface, serial: Serial) -> Option<(Window, GrabStartData<Self>)> {
        let pointer = self.seat.get_pointer()?;
        if !pointer.has_grab(serial) {
            return None;
        }
        let start = pointer.grab_start_data()?;
        let (focus, _) = start.focus.as_ref()?;
        if !same_client(focus, surface) {
            return None;
        }
        Some((self.window_for(surface)?.clone(), start))
    }
}

impl XdgShellHandler for Wlwm {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.unmapped.push(Window::new_wayland_window(surface));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.unmapped.retain(|w| !window::owns(w, surface.wl_surface()));
        if let Some(window) = self.window_for(surface.wl_surface()).cloned() {
            self.unmap_window(&window);
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            debug!(%error, "se ignoró un menú emergente");
        }
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn popup_destroyed(&mut self, _surface: PopupSurface) {
        self.queue_redraw();
    }

    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        let kind = PopupKind::Xdg(surface);
        let Some(root) = find_popup_root_surface(&kind)
            .ok()
            .filter(|root| self.window_for(root).is_some())
        else {
            return;
        };
        let Ok(mut grab) = self.popups.grab_popup(root, kind, &seat, serial) else {
            return;
        };
        self.start_popup_grab(&seat, &mut grab, serial);
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: WlSeat, serial: Serial) {
        if let Some((window, start)) = self.requested_grab(surface.wl_surface(), serial) {
            self.grab_window(window, start, Action::Move, serial);
        }
    }

    fn resize_request(&mut self, surface: ToplevelSurface, _seat: WlSeat, serial: Serial, edge: ResizeEdge) {
        let edges = Edges {
            left: matches!(
                edge,
                ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
            ),
            right: matches!(
                edge,
                ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight
            ),
            top: matches!(edge, ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight),
            bottom: matches!(
                edge,
                ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight
            ),
        };
        if edges.any()
            && let Some((window, start)) = self.requested_grab(surface.wl_surface(), serial)
        {
            self.grab_window(window, start, Action::Resize(edges), serial);
        }
    }
}

impl Wlwm {
    fn start_popup_grab(&mut self, seat: &Seat<Self>, grab: &mut PopupGrab<Self>, serial: Serial) {
        let previous = grab.previous_serial().unwrap_or(serial);
        if let Some(keyboard) = seat.get_keyboard() {
            if keyboard.is_grabbed() && !keyboard.has_grab(serial) && !keyboard.has_grab(previous) {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(grab), serial);
        }
        if let Some(pointer) = seat.get_pointer() {
            if pointer.is_grabbed() && !pointer.has_grab(serial) && !pointer.has_grab(previous) {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            pointer.set_grab(self, PopupPointerGrab::new(grab), serial, Focus::Keep);
        }
    }

    fn set_xdg_decoration(&mut self, toplevel: &ToplevelSurface, mode: XdgMode) {
        window::set_server_decorated(toplevel.wl_surface(), mode == XdgMode::ServerSide);
        toplevel.with_pending_state(|state| state.decoration_mode = Some(mode));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.queue_redraw();
    }
}

impl XdgDecorationHandler for Wlwm {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        self.set_xdg_decoration(&toplevel, XdgMode::ServerSide);
    }

    /// Respeta a la aplicación que insiste en dibujar su propio marco.
    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: XdgMode) {
        self.set_xdg_decoration(&toplevel, mode);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.set_xdg_decoration(&toplevel, XdgMode::ServerSide);
    }

    fn decoration_destroyed(&mut self, toplevel: ToplevelSurface) {
        window::set_server_decorated(toplevel.wl_surface(), false);
        self.queue_redraw();
    }
}

/// Protocolo de KDE. Es el único que entiende GTK3.
impl KdeDecorationHandler for Wlwm {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.kde_decoration_state
    }

    fn new_decoration(&mut self, surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        window::set_server_decorated(surface, true);
        decoration.mode(KdeMode::Server);
        self.queue_redraw();
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        if let WEnum::Value(mode) = mode {
            window::set_server_decorated(surface, mode == KdeMode::Server);
            decoration.mode(mode);
            self.queue_redraw();
        }
    }

    fn release(&mut self, _decoration: &OrgKdeKwinServerDecoration, surface: &WlSurface) {
        window::set_server_decorated(surface, false);
        self.queue_redraw();
    }
}

impl SeatHandler for Wlwm {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.client_cursor = image;
        self.queue_redraw();
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|surface| self.display.get_client(surface.id()).ok());
        set_data_device_focus(&self.display, seat, client);
    }
}

impl SelectionHandler for Wlwm {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Wlwm {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

impl DndGrabHandler for Wlwm {}

impl WaylandDndGrabHandler for Wlwm {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        _icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        kind: GrabType,
    ) {
        let start = seat
            .get_pointer()
            .and_then(|pointer| Some((pointer.grab_start_data()?, pointer)));
        match (kind, start) {
            (GrabType::Pointer, Some((start, pointer))) => {
                let grab = DnDGrab::new_pointer(&self.display, start, source, seat);
                pointer.set_grab(self, grab, serial, Focus::Keep);
            }
            _ => source.cancel(),
        }
    }
}

impl BufferHandler for Wlwm {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for Wlwm {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl OutputHandler for Wlwm {}
impl PointerConstraintsHandler for Wlwm {}
