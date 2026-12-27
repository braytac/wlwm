//! Estado del compositor y ciclo de dibujo.

use std::{
    collections::HashSet,
    ffi::OsString,
    os::unix::net::UnixStream,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType, find_popup_root_surface},
    input::{
        Seat, SeatState,
        keyboard::Keycode,
        pointer::{CursorIcon, CursorImageStatus},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode as PollMode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeMode,
        wayland_server::{
            Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{IsAlive, Logical, Physical, Point, SERIAL_COUNTER, Size, Transform},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{
            kde::decoration::KdeDecorationState,
            xdg::{WmCapabilitySet, XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};
use tracing::{info, warn};

use crate::{
    geometry::{self, FramePart, Rect, frame_part, keep_reachable},
    window,
};

/// Tiempo mínimo entre dos cuadros.
const FRAME_TIME: Duration = Duration::from_micros(16_667);

/// Destino del dibujo.
pub trait Backend {
    /// Dibuja el estado actual. Se llama solo cuando hubo cambios.
    fn render(&mut self, state: &mut Wlwm);
}

/// Datos por cliente conectado.
#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

/// Qué hay bajo un punto de la pantalla.
pub enum Under {
    /// Una superficie de cliente y su posición global.
    Surface(Window, WlSurface, Point<f64, Logical>),
    Frame(Window, FramePart),
    Nothing,
}

pub struct Wlwm {
    pub(crate) start_time: Instant,
    pub(crate) display: DisplayHandle,
    pub(crate) loop_handle: LoopHandle<'static, Wlwm>,
    pub(crate) loop_signal: LoopSignal,

    backend: Option<Box<dyn Backend>>,
    redraw_queued: bool,
    last_frame: Option<Instant>,

    pub(crate) output: Output,
    pub(crate) space: Space<Window>,
    /// Ventanas creadas que todavía no mostraron contenido, o que lo quitaron.
    pub(crate) unmapped: Vec<Window>,
    opened: usize,
    pub(crate) popups: PopupManager,

    pub(crate) seat: Seat<Wlwm>,
    pub(crate) hovered: Option<(Window, FramePart)>,
    /// Ventana cuyo botón de cerrar está pulsado.
    pub(crate) closing: Option<Window>,
    /// Teclas que tomó un atajo: su liberación tampoco llega al cliente.
    pub(crate) swallowed_keys: HashSet<Keycode>,
    pub(crate) client_cursor: CursorImageStatus,
    pub(crate) grab_cursor: Option<CursorIcon>,

    pub(crate) compositor_state: CompositorState,
    pub(crate) xdg_shell_state: XdgShellState,
    pub(crate) kde_decoration_state: KdeDecorationState,
    pub(crate) shm_state: ShmState,
    pub(crate) seat_state: SeatState<Wlwm>,
    pub(crate) data_device_state: DataDeviceState,
    // Mantienen vivos sus globales.
    _output_manager_state: OutputManagerState,
    _xdg_decoration_state: XdgDecorationState,
}

impl Wlwm {
    /// Crea el compositor con una salida de `size` píxeles.
    pub fn new(
        event_loop: &EventLoop<'static, Self>,
        output_name: &str,
        size: Size<i32, Physical>,
        transform: Transform,
    ) -> anyhow::Result<Self> {
        let display: Display<Self> = Display::new().context("no se pudo crear el servidor Wayland")?;
        let dh = display.handle();
        let loop_handle = event_loop.handle();
        dispatch_clients(display, &loop_handle)?;

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        seat.add_keyboard(Default::default(), 500, 30)
            .context("no se pudo cargar la distribución de teclado")?;
        seat.add_pointer();

        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let output = Output::new(
            output_name.to_owned(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "wlwm".into(),
                model: output_name.to_owned(),
                serial_number: String::new(),
            },
        );
        output.create_global::<Self>(&dh);
        let mode = output_mode(size);
        output.change_current_state(Some(mode), Some(transform), None, Some((0, 0).into()));
        output.set_preferred(mode);
        let mut space = Space::default();
        space.map_output(&output, (0, 0));

        Ok(Self {
            start_time: Instant::now(),
            loop_handle,
            loop_signal: event_loop.get_signal(),
            backend: None,
            redraw_queued: false,
            last_frame: None,
            output,
            space,
            unmapped: Vec::new(),
            opened: 0,
            popups: PopupManager::default(),
            seat,
            hovered: None,
            closing: None,
            swallowed_keys: HashSet::new(),
            client_cursor: CursorImageStatus::default_named(),
            grab_cursor: None,
            compositor_state: CompositorState::new::<Self>(&dh),
            // Sin capacidades: maximizar, minimizar y pantalla completa llegan en la Fase 2.
            xdg_shell_state: XdgShellState::new_with_capabilities::<Self>(&dh, WmCapabilitySet::default()),
            kde_decoration_state: KdeDecorationState::new::<Self>(&dh, KdeMode::Server),
            shm_state: ShmState::new::<Self>(&dh, vec![]),
            seat_state,
            data_device_state: DataDeviceState::new::<Self>(&dh),
            _output_manager_state: output_manager_state,
            _xdg_decoration_state: XdgDecorationState::new::<Self>(&dh),
            display: dh,
        })
    }

    /// Abre el socket Wayland `name`, o el primero libre, y devuelve su nombre.
    pub fn listen(&self, name: Option<&str>) -> anyhow::Result<OsString> {
        let source = match name {
            Some(name) => ListeningSocketSource::with_name(name),
            None => ListeningSocketSource::new_auto(),
        }
        .context("no se pudo abrir el socket Wayland; ¿está definida XDG_RUNTIME_DIR?")?;
        let name = source.socket_name().to_os_string();
        self.loop_handle
            .insert_source(source, |stream, _, state| state.connect(stream))
            .map_err(|error| error.error)
            .context("no se pudo atender el socket Wayland")?;
        info!(socket = ?name, "esperando clientes");
        Ok(name)
    }

    /// Suma un cliente que habla por `stream`.
    pub fn connect(&mut self, stream: UnixStream) {
        let client = Arc::new(ClientState::default());
        if let Err(error) = self.display.insert_client(stream, client) {
            warn!(%error, "se rechazó un cliente");
        }
    }

    pub fn set_backend(&mut self, backend: Box<dyn Backend>) {
        self.backend = Some(backend);
        self.queue_redraw();
    }

    /// Atiende eventos hasta que se pide salir.
    pub fn run(&mut self, event_loop: &mut EventLoop<'static, Self>) -> anyhow::Result<()> {
        event_loop
            .run(None, self, Self::after_events)
            .context("falló el bucle de eventos")
    }

    pub fn stop(&self) {
        self.loop_signal.stop();
        self.loop_signal.wakeup();
    }

    fn after_events(&mut self) {
        self.space.refresh();
        self.popups.cleanup();
        if self.hovered.as_ref().is_some_and(|(w, _)| !w.alive()) {
            self.hovered = None;
        }
        if let Err(error) = self.display.flush_clients() {
            warn!(%error, "no se pudieron enviar eventos a los clientes");
        }
    }

    /// Pide un cuadro. Varios pedidos seguidos dan un solo cuadro.
    pub fn queue_redraw(&mut self) {
        if self.redraw_queued || self.backend.is_none() {
            return;
        }
        let wait = self
            .last_frame
            .map_or(Duration::ZERO, |last| FRAME_TIME.saturating_sub(last.elapsed()));
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(wait), |_, _, state| {
                state.redraw();
                TimeoutAction::Drop
            });
        match timer {
            Ok(_) => self.redraw_queued = true,
            Err(error) => warn!(%error, "no se pudo programar el cuadro"),
        }
    }

    fn redraw(&mut self) {
        self.redraw_queued = false;
        self.last_frame = Some(Instant::now());
        let Some(mut backend) = self.backend.take() else {
            return;
        };
        backend.render(self);
        self.backend = Some(backend);

        let time = self.start_time.elapsed();
        let output = &self.output;
        for window in self.space.elements() {
            window.send_frame(output, time, Some(Duration::ZERO), |_, _| Some(output.clone()));
        }
        if let CursorImageStatus::Surface(surface) = &self.client_cursor {
            smithay::desktop::utils::send_frames_surface_tree(
                surface,
                output,
                time,
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
    }

    pub fn resize_output(&mut self, size: Size<i32, Physical>) {
        let mode = output_mode(size);
        self.output.change_current_state(Some(mode), None, None, None);
        self.output.set_preferred(mode);
        let area = self.area();
        let windows: Vec<_> = self.space.elements().cloned().collect();
        for window in windows {
            if let Some(content) = self.space.element_geometry(&window) {
                let loc = keep_reachable(content, window::has_frame(&window), area);
                self.space.relocate_element(&window, loc);
            }
        }
        self.queue_redraw();
    }

    /// Área donde se ubican las ventanas.
    pub fn area(&self) -> Rect {
        self.space.output_geometry(&self.output).unwrap_or_default()
    }

    pub fn window_for(&self, surface: &WlSurface) -> Option<&Window> {
        self.space.elements().find(|w| window::owns(w, surface))
    }

    /// Contenido de las ventanas visibles, de atrás hacia adelante.
    pub fn windows(&self) -> Vec<Rect> {
        self.space
            .elements()
            .filter_map(|w| self.space.element_geometry(w))
            .collect()
    }

    pub fn under(&self, point: Point<f64, Logical>) -> Under {
        for window in self.space.elements().rev() {
            let Some(content) = self.space.element_geometry(window) else {
                continue;
            };
            // `surface_under` cuenta desde el origen de la superficie, no de la geometría.
            let origin = content.loc - window.geometry().loc;
            if let Some((surface, offset)) =
                window.surface_under(point - origin.to_f64(), WindowSurfaceType::ALL)
            {
                return Under::Surface(window.clone(), surface, (offset + origin).to_f64());
            }
            if window::has_frame(window)
                && let Some(part) = frame_part(content, window::is_resizable(window), point)
            {
                return Under::Frame(window.clone(), part);
            }
        }
        Under::Nothing
    }

    /// Muestra una ventana que acaba de adjuntar su primer contenido.
    pub(crate) fn map_window(&mut self, window: Window) {
        let size = window.geometry().size;
        let framed = window::has_frame(&window);
        let area = self.area();
        let parent = window
            .toplevel()
            .and_then(|t| t.parent())
            .and_then(|surface| self.window_for(&surface))
            .and_then(|parent| self.space.element_geometry(parent));
        let loc = match parent {
            Some(parent) => {
                let loc = geometry::centered(size, parent);
                keep_reachable(Rect::new(loc, size), framed, area)
            }
            None => {
                self.opened += 1;
                geometry::cascade(size, framed, area, self.opened - 1)
            }
        };
        self.space.map_element(window.clone(), loc, false);
        self.focus(Some(&window));
        self.refresh_pointer();
    }

    /// Quita una ventana de la pantalla y pasa el foco a la siguiente.
    pub(crate) fn unmap_window(&mut self, window: &Window) {
        self.space.unmap_elem(window);
        window::resize(window).set(None);
        let next = self.space.elements().next_back().cloned();
        self.focus(next.as_ref());
        self.refresh_pointer();
    }

    /// Enfoca una ventana y la trae al frente; `None` quita el foco.
    pub(crate) fn focus(&mut self, window: Option<&Window>) {
        if let Some(window) = window {
            self.space.raise_element(window, false);
        }
        for other in self.space.elements() {
            other.set_activated(Some(other) == window);
            if let Some(toplevel) = other.toplevel()
                && toplevel.is_initial_configure_sent()
            {
                toplevel.send_pending_configure();
            }
        }
        let surface = window.and_then(|w| w.toplevel()).map(|t| t.wl_surface().clone());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
        self.queue_redraw();
    }

    /// Ventana con el teclado, también si lo tiene uno de sus menús.
    pub(crate) fn focused(&self) -> Option<&Window> {
        let surface = self.seat.get_keyboard()?.current_focus()?;
        let root = self
            .popups
            .find_popup(&surface)
            .and_then(|popup| find_popup_root_surface(&popup).ok());
        self.window_for(root.as_ref().unwrap_or(&surface))
    }
}

fn output_mode(size: Size<i32, Physical>) -> Mode {
    Mode {
        size,
        refresh: 60_000,
    }
}

/// Atiende los pedidos de los clientes conectados.
fn dispatch_clients(display: Display<Wlwm>, loop_handle: &LoopHandle<'static, Wlwm>) -> anyhow::Result<()> {
    loop_handle
        .insert_source(
            Generic::new(display, Interest::READ, PollMode::Level),
            |_, display, state| {
                // SAFETY: el `Display` no se reemplaza ni se suelta mientras vive su fuente.
                let result = unsafe { display.get_mut().dispatch_clients(state) };
                if let Err(error) = result {
                    warn!(%error, "falló la atención de un cliente");
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|error| error.error)
        .context("no se pudo atender a los clientes")?;
    Ok(())
}

/// Verdadero si `surface` es del mismo cliente que `other`.
pub(crate) fn same_client(surface: &WlSurface, other: &WlSurface) -> bool {
    surface.id().same_client_as(&other.id())
}
