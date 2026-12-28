//! Pedidos de los clientes.
//!
//! Todo lo que llega acá lo controla un cliente: los datos que no cierran se ignoran.

use std::os::fd::OwnedFd;

use smithay::{
    backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state},
    desktop::{
        PopupGrab, PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, Window,
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output,
    },
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DnDGrab, DndGrabHandler, DndTarget, GrabType, Source},
        pointer::{CursorImageStatus, Focus, GrabStartData},
    },
    output::Output,
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as XdgMode,
            shell::server::xdg_toplevel::ResizeEdge,
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
            Mode as KdeMode, OrgKdeKwinServerDecoration,
        },
        wayland_server::{
            Client, WEnum,
            protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, Rectangle, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent, is_sync_subsurface,
        },
        input_method::InputMethodSeat,
        output::OutputHandler,
        selection::{
            SelectionHandler, SelectionSource, SelectionTarget,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus},
            primary_selection::set_primary_focus,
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
    xwayland::XWaylandClientData,
};
use tracing::debug;

use crate::{
    Wlwm,
    focus::KeyboardFocus,
    geometry::{Edges, Layout, anchored},
    grab::Action,
    protocols::client_of,
    state::{ClientState, same_client},
    window,
};

smithay::delegate_dispatch2!(Wlwm);

impl CompositorHandler for Wlwm {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.protocols.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        // Los clientes entran solo por `Wlwm::connect`, que siempre les asigna estos datos.
        // Xwayland trae sus propios datos.
        if let Some(xwayland) = client.get_data::<XWaylandClientData>() {
            return &xwayland.compositor_state;
        }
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
        if self.commit_lock(surface) {
            return;
        }
        self.commit_popup(surface);
        if !self.commit_layer(surface) {
            self.commit_toplevel(surface);
        }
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
            } else {
                self.configure_unmapped(index);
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

    /// Responde al primer commit de una ventana, que todavía no tiene contenido.
    fn configure_unmapped(&mut self, index: usize) {
        let window = self.unmapped[index].clone();
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        if toplevel.is_initial_configure_sent() {
            return;
        }
        let bounds = self.usable(self.current_output().as_ref()).size;
        toplevel.with_pending_state(|state| state.bounds = Some(bounds));
        if window::data(&window).layout.get() != Layout::Floating {
            self.arrange(&window);
        }
        toplevel.send_configure();
    }

    /// Ventana de un pedido, ya se muestre o esté por abrirse.
    pub(crate) fn any_window(&self, surface: &WlSurface) -> Option<Window> {
        self.window_for(surface)
            .or_else(|| self.unmapped.iter().find(|w| window::owns(w, surface)))
            .cloned()
    }

    /// Cambia el acomodo que pidió un cliente. Siempre le responde, aunque no cambie nada.
    fn layout_request(&mut self, toplevel: &ToplevelSurface, change: impl FnOnce(&mut Self, &Window)) {
        let Some(window) = self.any_window(toplevel.wl_surface()) else {
            return;
        };
        change(self, &window);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    /// Acomoda la ventana al tamaño que confirmó el cliente.
    fn finish_resize(&mut self, window: &Window) {
        let (Some(resize), Some(toplevel)) = (window::data(window).resize.get(), window.toplevel()) else {
            return;
        };
        let loc = anchored(resize.initial, resize.edges, window.geometry().size);
        self.place(window, loc);
        let acked = toplevel.with_committed_state(|state| state.is_some())
            && toplevel.with_cached_state(|cached| {
                let acked = cached.last_acked.as_ref().map(|configure| configure.serial);
                resize.last_configure.is_some_and(|last| acked >= Some(last))
            });
        if acked {
            window::data(window).resize.set(None);
        }
    }

    fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        match self.popups.find_popup(surface) {
            Some(PopupKind::Xdg(popup)) if !popup.is_initial_configure_sent() => {
                if let Err(error) = popup.send_configure() {
                    debug!(%error, "no se pudo configurar un menú emergente");
                }
            }
            Some(PopupKind::InputMethod(popup)) => self.place_suggestions(&popup),
            _ => {}
        }
    }

    /// Reubica un menú emergente para que entre en la pantalla.
    pub(crate) fn unconstrain_popup(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Some(mut target) = find_popup_root_surface(&kind)
            .ok()
            .and_then(|root| self.monitor_around(&root))
        else {
            return;
        };
        // El posicionador trabaja en coordenadas de la superficie madre.
        target.loc -= get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// El monitor donde está `root`, medido desde el contenido de su ventana o panel.
    pub(crate) fn monitor_around(&self, root: &WlSurface) -> Option<Rectangle<i32, Logical>> {
        let (output, origin) = if let Some(window) = self.window_for(root) {
            (self.output_of(window), self.content(window).loc)
        } else if let Some((output, layer)) = self.layer_for(root) {
            let local = layer_map_for_output(&output).layer_geometry(&layer);
            let loc = self.output_rect(&output).loc + local.map_or_else(Default::default, |rect| rect.loc);
            (Some(output), loc)
        } else {
            return None;
        };
        let mut area = self.output_rect(&output?);
        area.loc -= origin;
        Some(area)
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
        &mut self.protocols.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.unmapped.push(Window::new_wayland_window(surface));
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.layout_request(&surface, |state, window| {
            state.set_layout(window, Layout::Maximized, None);
        });
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.layout_request(&surface, |state, window| {
            if window::data(window).layout.get() == Layout::Maximized {
                state.set_layout(window, Layout::Floating, None);
            }
        });
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, output: Option<WlOutput>) {
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .filter(|output| self.screens.iter().any(|screen| screen.output == *output));
        self.layout_request(&surface, |state, window| {
            state.set_fullscreen(window, true, output)
        });
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.layout_request(&surface, |state, window| {
            state.set_fullscreen(window, false, None)
        });
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()).cloned() {
            self.minimize(&window);
        }
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        _seat: WlSeat,
        _serial: Serial,
        location: Point<i32, Logical>,
    ) {
        if let Some(window) = self.window_for(surface.wl_surface()).cloned()
            && self.is_shown(&window)
        {
            // La posición la elige el cliente: se acota para que no desborde al sumar.
            let content = self.content(&window);
            let x = location.x.clamp(0, content.size.w.max(0));
            let y = location.y.clamp(0, content.size.h.max(0));
            self.open_menu(&window, content.loc + Point::from((x, y)));
        }
    }

    fn title_changed(&mut self, _surface: ToplevelSurface) {
        self.queue_redraw();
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
        // Un menú abierto con la pantalla bloqueada se quedaría con la contraseña.
        let Some(seat) = Seat::<Self>::from_resource(&seat).filter(|_| !self.is_locked()) else {
            return;
        };
        let kind = PopupKind::Xdg(surface);
        let Some(root) = find_popup_root_surface(&kind)
            .ok()
            .filter(|root| self.window_for(root).is_some() || self.layer_for(root).is_some())
        else {
            return;
        };
        let root = KeyboardFocus::Wayland(root);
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
        // Con un método de entrada las teclas pasan por él, y él se las da al programa.
        let taken = seat.input_method().keyboard_grabbed();
        if let Some(keyboard) = seat.get_keyboard().filter(|_| !taken) {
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

    /// Pone o quita el marco, y reacomoda la ventana porque cambia el lugar que ocupa.
    fn set_decorated(&mut self, surface: &WlSurface, decorated: bool) {
        window::set_server_decorated(surface, decorated);
        if let Some(window) = self.any_window(surface) {
            self.arrange(&window);
        }
        self.queue_redraw();
    }

    fn set_xdg_decoration(&mut self, toplevel: &ToplevelSurface, mode: XdgMode) {
        toplevel.with_pending_state(|state| state.decoration_mode = Some(mode));
        self.set_decorated(toplevel.wl_surface(), mode == XdgMode::ServerSide);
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
        self.set_decorated(toplevel.wl_surface(), false);
    }
}

/// Protocolo de KDE. Es el único que entiende GTK3.
impl KdeDecorationHandler for Wlwm {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.protocols.kde_decoration
    }

    fn new_decoration(&mut self, surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        self.set_decorated(surface, true);
        decoration.mode(KdeMode::Server);
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        if let WEnum::Value(mode) = mode {
            self.set_decorated(surface, mode == KdeMode::Server);
            decoration.mode(mode);
        }
    }

    fn release(&mut self, _decoration: &OrgKdeKwinServerDecoration, surface: &WlSurface) {
        self.set_decorated(surface, false);
    }
}

impl SeatHandler for Wlwm {
    type KeyboardFocus = KeyboardFocus;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.protocols.seat
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.client_cursor = image;
        self.queue_redraw();
    }

    fn led_state_changed(&mut self, _seat: &Seat<Self>, leds: smithay::input::keyboard::LedState) {
        self.with_backend(|backend, _| backend.update_leds(leds));
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&KeyboardFocus>) {
        let client = client_of(&self.display, focused.map(KeyboardFocus::surface));
        set_data_device_focus(&self.display, seat, client.clone());
        set_primary_focus(&self.display, seat, client);
    }
}

impl SelectionHandler for Wlwm {
    type SelectionUserData = ();

    /// Lo copiado en Wayland se ofrece a X11.
    fn new_selection(&mut self, target: SelectionTarget, source: Option<SelectionSource>, _seat: Seat<Self>) {
        if let Some(wm) = &mut self.x11.wm
            && let Err(error) = wm.new_selection(target, source.map(|source| source.mime_types()))
        {
            debug!(%error, "X11 no se enteró de lo copiado");
        }
    }

    /// Pegar en Wayland algo copiado en X11.
    fn send_selection(
        &mut self,
        target: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        _data: &(),
    ) {
        if let Some(wm) = &mut self.x11.wm
            && let Err(error) = wm.send_selection(target, mime_type, fd)
        {
            debug!(%error, "no se pudo pasar lo copiado en X11");
        }
    }
}

impl DataDeviceHandler for Wlwm {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.protocols.data_device
    }
}

impl DndGrabHandler for Wlwm {
    fn dropped(
        &mut self,
        _target: Option<DndTarget<'_, Self>>,
        _validated: bool,
        _seat: Seat<Self>,
        _location: Point<f64, Logical>,
    ) {
        self.drag_icon = None;
        self.queue_redraw();
    }

    fn cancelled(&mut self, _seat: Seat<Self>, _location: Point<f64, Logical>) {
        self.drag_icon = None;
        self.queue_redraw();
    }
}

impl WaylandDndGrabHandler for Wlwm {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        icon: Option<WlSurface>,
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
                self.drag_icon = icon;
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
        &self.protocols.shm
    }
}

impl OutputHandler for Wlwm {}
