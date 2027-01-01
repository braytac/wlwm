//! Programas de X11, por medio de Xwayland.
//!
//! Es opcional: sin `Xwayland` instalado, `DISPLAY` queda sin definir y todo lo demás anda igual.
//! Las ventanas X11 se manejan como las otras. Sus menús y globos (`override-redirect`) se ubican
//! solos: van al espacio para que se vean, y no cuentan como ventanas.

use std::{io, os::fd::OwnedFd, process::Stdio, thread};

use smithay::{
    desktop::{Window, space::RenderZindex},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Size},
    wayland::{
        selection::{
            SelectionTarget,
            data_device::{
                clear_data_device_selection, current_data_device_selection_userdata,
                request_data_device_client_selection, set_data_device_selection,
            },
            primary_selection::{
                clear_primary_selection, current_primary_selection_userdata,
                request_primary_client_selection, set_primary_selection,
            },
        },
        xwayland_keyboard_grab::XWaylandKeyboardGrabHandler,
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler,
        xwm::{Reorder, ResizeEdge, WmWindowProperty, X11Window, XwmId},
    },
};
use tracing::{debug, info, warn};
use wlwm_xdg::launch::is_installed;
use x11rb::{
    errors::{ConnectionError, ReplyError},
    protocol::xproto::{ConnectionExt, Family, HostMode},
};

use crate::{
    Wlwm, cursor,
    focus::KeyboardFocus,
    geometry::{Edges, Layout},
    grab::Action,
    window::{self, data},
};

#[derive(Default)]
pub struct X11State {
    pub wm: Option<X11Wm>,
    /// Número del servidor X, si hay uno.
    pub display: Option<u32>,
}

/// Deja que root abra ventanas. Xwayland solo admite al usuario de la sesión, y los programas que
/// piden la contraseña con `pkexec`, como Synaptic, terminaban sin mostrar nada.
fn welcome_root(display: u32) -> Result<(), ReplyError> {
    let (x11, _) = x11rb::connect(Some(&format!(":{display}")))
        .map_err(|error| io::Error::new(io::ErrorKind::NotConnected, error))
        .map_err(ConnectionError::from)?;
    x11.change_hosts(HostMode::INSERT, Family::SERVER_INTERPRETED, b"localuser\0root")?
        .check()
}

impl Wlwm {
    /// Arranca Xwayland, si está instalado. Los que se conecten antes de que termine esperan.
    pub fn start_xwayland(&mut self) {
        if !is_installed("Xwayland") {
            info!("sin Xwayland instalado: los programas de X11 no se pueden abrir");
            return;
        }
        let spawned = XWayland::spawn(
            &self.display,
            None,
            std::iter::empty::<(&str, &str)>(),
            std::iter::empty::<&str>(),
            true,
            Stdio::null(),
            // La salida de wlwm lleva el nombre del socket; los errores van al registro.
            Stdio::inherit(),
            |_| (),
        );
        let (xwayland, client) = match spawned {
            Ok(spawned) => spawned,
            Err(error) => {
                warn!(%error, "no se pudo abrir Xwayland");
                return;
            }
        };
        let number = xwayland.display_number();
        let inserted = self
            .loop_handle
            .insert_source(xwayland, move |event, _, state| match event {
                XWaylandEvent::Ready { x11_socket, .. } => {
                    let wm = X11Wm::start_wm(
                        state.loop_handle.clone(),
                        &state.display,
                        x11_socket,
                        client.clone(),
                    );
                    match wm {
                        Ok(mut wm) => {
                            let (pixels, size, hotspot) = cursor::root_cursor();
                            if let Err(error) = wm.set_cursor(&pixels, size.into(), hotspot.into()) {
                                debug!(%error, "Xwayland queda con su puntero");
                            }
                            state.x11.wm = Some(wm);
                            // Aparte: no puede demorar el dibujo.
                            thread::spawn(move || {
                                if let Err(error) = welcome_root(number) {
                                    warn!(%error, "los programas de X11 de root no van a abrir");
                                }
                            });
                        }
                        Err(error) => {
                            warn!(%error, "no se pudieron manejar las ventanas de X11");
                            state.x11.display = None;
                        }
                    }
                }
                XWaylandEvent::Error => {
                    warn!("Xwayland terminó al arrancar");
                    state.x11.display = None;
                }
            });
        match inserted {
            Ok(_) => self.x11.display = Some(number),
            Err(error) => warn!(%error, "no se pudo atender a Xwayland"),
        }
    }

    /// Lo que va en `DISPLAY`.
    pub fn x11_display(&self) -> Option<String> {
        self.x11.display.map(|number| format!(":{number}"))
    }

    /// Le dice a una ventana X11 dónde está su contenido y cuánto mide. `None` no cambia esa parte.
    ///
    /// X11 necesita saber la posición: con ella ubica los menús.
    pub(crate) fn configure_x11(
        &self,
        window: &Window,
        loc: Option<Point<i32, Logical>>,
        size: Option<Size<i32, Logical>>,
    ) {
        let Some(x11) = window.x11_surface().filter(|x11| !x11.is_override_redirect()) else {
            return;
        };
        // Los programas que dibujan su marco declaran cuánto de la superficie es sombra.
        let (bbox, geometry, last) = (x11.bbox(), x11.geometry(), x11.last_configure());
        let offset = geometry.loc - bbox.loc;
        let extra = bbox.size - geometry.size;
        let loc = loc.unwrap_or_else(|| data(window).loc.get());
        let size = size.unwrap_or_else(|| last.size - extra);
        let rect = Rectangle::new(loc - offset, size + extra);
        if let Err(error) = x11.configure(rect) {
            debug!(%error, "no se pudo acomodar una ventana de X11");
        }
    }

    /// Ordena las ventanas del lado de X como se ven: X decide con eso a cuál va el puntero.
    pub(crate) fn stack_x11(&mut self) {
        let Some(wm) = &mut self.x11.wm else {
            return;
        };
        // Subirlas una por una, de atrás hacia adelante, las deja también por encima de las
        // minimizadas, que siguen abiertas del lado de X.
        for window in self.space.elements().filter_map(|window| window.x11_surface()) {
            if let Err(error) = wm.raise_window(window) {
                debug!(%error, "no se pudieron ordenar las ventanas de X11");
            }
        }
    }

    /// Ventana, a la vista o por abrirse, de una superficie de X11.
    fn x11_window(&self, surface: &X11Surface) -> Option<Window> {
        self.recent
            .iter()
            .chain(&self.unmapped)
            .find(|window| window.x11_surface() == Some(surface))
            .cloned()
    }

    fn x11_parent(&self, child: &X11Surface) -> Option<X11Surface> {
        let id: X11Window = child.is_transient_for()?;
        self.recent
            .iter()
            .filter_map(|window| window.x11_surface())
            .find(|x11| x11.window_id() == id && *x11 != child)
            .cloned()
    }

    /// Cambia el acomodo que pidió una ventana X11.
    fn x11_request(&mut self, surface: &X11Surface, change: impl FnOnce(&mut Self, &Window)) {
        if let Some(window) = self.x11_window(surface) {
            change(self, &window);
        }
    }

    fn remove_x11(&mut self, surface: &X11Surface) {
        let is_it = |window: &Window| window.x11_surface() == Some(surface);
        self.unmapped.retain(|window| !is_it(window));
        if let Some(window) = self.recent.iter().find(|window| is_it(window)).cloned() {
            self.unmap_window(&window);
        }
        let popup = self.space.elements().find(|window| is_it(window)).cloned();
        if let Some(popup) = popup {
            self.space.unmap_elem(&popup);
            self.queue_redraw();
            self.refresh_pointer();
        }
    }
}

impl XwmHandler for Wlwm {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        // Solo lo llama el propio administrador, así que existe.
        self.x11.wm.as_mut().expect("sin administrador de ventanas X11")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(error) = surface.set_mapped(true) {
            warn!(%error, "no se pudo mostrar una ventana de X11");
            return;
        }
        if self.x11_window(&surface).is_some() {
            return;
        }
        let parent = self.x11_parent(&surface);
        let layout = if surface.is_fullscreen() {
            Layout::Fullscreen
        } else if surface.is_maximized() {
            Layout::Maximized
        } else {
            Layout::Floating
        };
        let window = Window::new_x11_window(surface);
        data(&window).layout.set(layout);
        *data(&window).x11_parent.borrow_mut() = parent;
        // Se muestra con su primer contenido, como las demás.
        self.unmapped.push(window);
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        let loc = surface.geometry().loc + surface.last_configure().loc;
        let popup = Window::new_x11_window(surface);
        popup.override_z_index(RenderZindex::Overlay.into());
        data(&popup).loc.set(loc);
        self.space.map_element(popup, loc, false);
        self.stack_x11();
        self.queue_redraw();
        self.refresh_pointer();
    }

    fn unmapped_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.remove_x11(&surface);
        if !surface.is_override_redirect()
            && let Err(error) = surface.set_mapped(false)
        {
            debug!(%error, "la ventana de X11 ya no está");
        }
    }

    fn destroyed_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.remove_x11(&surface);
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        let mut rect = surface.last_configure();
        // Lo que manda el programa se acota, para que las cuentas no desborden.
        let side = |value: u32| value.clamp(1, u32::from(u16::MAX)) as i32;
        rect.size.w = w.map_or(rect.size.w, side);
        rect.size.h = h.map_or(rect.size.h, side);
        let window = self.x11_window(&surface);
        let shown = window.as_ref().is_some_and(|window| self.recent.contains(window));
        if !shown {
            let limit = i32::from(i16::MAX);
            rect.loc.x = x.map_or(rect.loc.x, |x| x.clamp(-limit, limit));
            rect.loc.y = y.map_or(rect.loc.y, |y| y.clamp(-limit, limit));
        } else if window.is_some_and(|window| data(&window).layout.get() != Layout::Floating) {
            // Acomodada: se le repite el lugar que tiene.
            rect = surface.last_configure();
        }
        // Una vez a la vista, la posición la decide wlwm.
        if let Err(error) = surface.configure(rect) {
            debug!(%error, "no se pudo acomodar una ventana de X11");
        }
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<X11Window>,
    ) {
        if !surface.is_override_redirect() {
            self.queue_redraw();
            return;
        }
        let popup = self
            .space
            .elements()
            .find(|window| window.x11_surface() == Some(&surface))
            .cloned();
        if let Some(popup) = popup {
            self.place(&popup, geometry.loc + surface.geometry().loc);
        }
    }

    fn property_notify(&mut self, _xwm: XwmId, _surface: X11Surface, _property: WmWindowProperty) {
        self.queue_redraw();
    }

    fn maximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| {
            state.set_layout(window, Layout::Maximized, None);
        });
    }

    fn unmaximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| {
            if data(window).layout.get() == Layout::Maximized {
                state.set_layout(window, Layout::Floating, None);
            }
        });
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| state.set_fullscreen(window, true, None));
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| {
            state.set_fullscreen(window, false, None)
        });
    }

    fn minimize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| {
            if state.recent.contains(window) {
                state.minimize(window);
            }
        });
    }

    fn unminimize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| state.activate(window));
    }

    fn above_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| state.set_on_top(window, true));
    }

    fn unabove_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.x11_request(&surface, |state, window| state.set_on_top(window, false));
    }

    /// Solo otro programa de X11 que se está usando puede pasar el frente: entre ellos ya se ven
    /// todo, y a los demás no les pueden quitar el foco.
    fn active_window_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        _timestamp: u32,
        _current: Option<X11Surface>,
    ) {
        if self.in_use().is_some_and(Window::is_x11) {
            self.x11_request(&surface, |state, window| state.activate(window));
        }
    }

    fn resize_request(&mut self, _xwm: XwmId, surface: X11Surface, _button: u32, edge: ResizeEdge) {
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
        self.x11_grab(&surface, Action::Resize(edges));
    }

    fn move_request(&mut self, _xwm: XwmId, surface: X11Surface, _button: u32) {
        self.x11_grab(&surface, Action::Move);
    }

    /// Un programa de X11 lee el portapapeles solo mientras se lo está usando.
    fn allow_selection_access(&mut self, _xwm: XwmId, _selection: SelectionTarget) -> bool {
        matches!(
            self.seat
                .get_keyboard()
                .and_then(|keyboard| keyboard.current_focus()),
            Some(KeyboardFocus::X11(..))
        )
    }

    fn send_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_type: String, fd: OwnedFd) {
        let result = match selection {
            SelectionTarget::Clipboard => {
                request_data_device_client_selection(&self.seat, mime_type, fd).map_err(|e| e.to_string())
            }
            SelectionTarget::Primary => {
                request_primary_client_selection(&self.seat, mime_type, fd).map_err(|e| e.to_string())
            }
        };
        if let Err(error) = result {
            debug!(error, "no se pudo pasar lo copiado a X11");
        }
    }

    fn new_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_types: Vec<String>) {
        match selection {
            SelectionTarget::Clipboard => {
                set_data_device_selection(&self.display, &self.seat, mime_types, ());
            }
            SelectionTarget::Primary => set_primary_selection(&self.display, &self.seat, mime_types, ()),
        }
    }

    fn cleared_selection(&mut self, _xwm: XwmId, selection: SelectionTarget) {
        match selection {
            SelectionTarget::Clipboard => {
                if current_data_device_selection_userdata(&self.seat).is_some() {
                    clear_data_device_selection(&self.display, &self.seat);
                }
            }
            SelectionTarget::Primary => {
                if current_primary_selection_userdata(&self.seat).is_some() {
                    clear_primary_selection(&self.display, &self.seat);
                }
            }
        }
    }

    fn disconnected(&mut self, _xwm: XwmId) {
        warn!("se cerró Xwayland: se pierden sus programas");
        let windows: Vec<X11Surface> = self
            .space
            .elements()
            .chain(&self.recent)
            .chain(&self.unmapped)
            .filter_map(|window| window.x11_surface().cloned())
            .collect();
        for window in windows {
            self.remove_x11(&window);
        }
        self.x11 = X11State::default();
    }
}

impl Wlwm {
    fn x11_grab(&mut self, surface: &X11Surface, action: Action) {
        let Some(surface) = surface.wl_surface() else {
            return;
        };
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        // El pedido de X11 no trae número de serie: vale el del botón que sigue pulsado.
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        if start.focus.as_ref().map(|(focus, _)| focus) != Some(&surface) {
            return;
        }
        if let Some(window) = self.window_for(&surface).cloned() {
            self.grab_window(window, start, action, SERIAL_COUNTER.next_serial());
        }
    }
}

impl XWaylandShellHandler for Wlwm {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.protocols.xwayland_shell
    }

    /// La superficie puede llegar después de su contenido.
    fn surface_associated(&mut self, _xwm: XwmId, surface: WlSurface, window: X11Surface) {
        if window::has_content(&surface)
            && let Some(index) = self
                .unmapped
                .iter()
                .position(|w| w.x11_surface() == Some(&window))
        {
            let window = self.unmapped.remove(index);
            window.on_commit();
            self.map_window(window);
        }
    }
}

/// Las máquinas virtuales y el escritorio remoto se quedan con todo el teclado.
impl XWaylandKeyboardGrabHandler for Wlwm {
    fn keyboard_focus_for_xsurface(&self, surface: &WlSurface) -> Option<KeyboardFocus> {
        if self.is_locked() {
            return None;
        }
        let window = self
            .window_for(surface)
            .or_else(|| self.space.elements().find(|w| window::owns(w, surface)))?;
        Some(KeyboardFocus::X11(window.x11_surface()?.clone(), surface.clone()))
    }
}
