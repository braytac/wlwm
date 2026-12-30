//! Estado del compositor y ciclo de dibujo.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    os::unix::net::UnixStream,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use smithay::{
    backend::{
        allocator::{Fourcc, dmabuf::Dmabuf},
        egl::EGLDevice,
        renderer::{ImportDma, gles::GlesRenderer},
    },
    desktop::{
        LayerSurface, PopupManager, Space, Window, WindowSurfaceType, find_popup_root_surface,
        layer_map_for_output, utils::OutputPresentationFeedback,
    },
    input::{
        Seat, SeatState,
        keyboard::{Keycode, Keysym, LedState, XkbConfig, xkb},
        pointer::{CursorIcon, CursorImageStatus},
    },
    output::Output,
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode as PollMode, PostAction, RegistrationToken,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind as PresentationKind,
        wayland_server::{
            Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason, GlobalId},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER, Transform},
    wayland::{
        compositor::CompositorClientState,
        dmabuf::DmabufFeedbackBuilder,
        seat::WaylandFocus,
        shell::wlr_layer::{KeyboardInteractivity, Layer},
        socket::ListeningSocketSource,
    },
};
use tracing::{error, info, warn};
use wlwm_config::{Binding, Config};
use wlwm_theme::{Mode, Skin};
use wlwm_ui::Fonts;

use crate::{
    engine::Engine,
    focus::KeyboardFocus,
    geometry::{FramePart, Layout, Rect, Shape, frame_part},
    grab::Dropped,
    i18n::Texts,
    icons::Icons,
    input_method::ReplacedKeymap,
    ipc::{Ipc, KeyboardLayouts},
    menu::SystemMenu,
    overview::Overview,
    protocols::Protocols,
    settings::{Connected, Trial},
    snap::{SnapPanel, Waiting},
    window,
    xwayland::X11State,
};

/// Algo que dibuja fuera de la pantalla, por ejemplo una captura.
pub type Drawing<'a> =
    &'a mut dyn FnMut(&mut GlesRenderer, &mut Wlwm, Option<&mut dyn crate::render::NamedCursor>);

/// Destino del dibujo.
pub trait Backend {
    /// Dibuja lo que se ve en `output`. Se llama solo cuando hubo cambios.
    fn render(&mut self, state: &mut Wlwm, output: &Output) -> Rendered;

    /// Presta el renderizador, con los cursores si los dibuja este backend.
    fn with_renderer(&mut self, _state: &mut Wlwm, _draw: Drawing) {}

    /// Aplica la configuración de mouse, touchpad y monitores.
    fn configure(&mut self, _state: &mut Wlwm) {}

    /// Monitores conectados, si son de verdad.
    fn connected(&self) -> Vec<Connected> {
        Vec::new()
    }

    /// Apaga las pantallas. Vuelven con el próximo dibujo.
    fn turn_off(&mut self) {}

    /// Comprueba que el renderizador puede usar un búfer de GPU de un cliente.
    fn import_dmabuf(&mut self, _dmabuf: &Dmabuf) -> bool {
        false
    }

    /// Enciende o apaga las luces del teclado.
    fn update_leds(&mut self, _leds: LedState) {}

    /// Cambia a otra terminal virtual.
    fn change_vt(&mut self, _vt: i32) {}
}

/// Qué pasó con un cuadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendered {
    /// Está en pantalla, o no hubo nada distinto que mostrar.
    Done,
    /// El backend va a avisar con `frame_shown` cuando se muestre.
    Pending,
    /// No se puede dibujar ahora, por ejemplo porque la sesión está en otra terminal.
    Skipped,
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
    /// Contenido de una ventana: la superficie y su posición global.
    Window(Window, WlSurface, Point<f64, Logical>),
    Frame(Window, FramePart),
    /// La pantalla está bloqueada: lo del bloqueador.
    Lock(WlSurface, Point<f64, Logical>),
    /// Barra, panel o fondo.
    Layer(LayerSurface, WlSurface, Point<f64, Logical>),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Redraw {
    Idle,
    Queued,
    /// Hay un cuadro en camino a la pantalla; `again` pide otro después.
    Waiting {
        again: bool,
    },
}

/// Ciclo de dibujo de un monitor.
pub(crate) struct Screen {
    pub output: Output,
    /// Cómo recibe la imagen cuando no está girado.
    pub upright: Transform,
    /// El giro que pide la configuración.
    pub turn: Transform,
    pub global: GlobalId,
    redraw: Redraw,
    last_frame: Option<Instant>,
}

impl Screen {
    pub fn new(output: Output, global: GlobalId) -> Self {
        Self {
            upright: output.current_transform(),
            turn: Transform::Normal,
            output,
            global,
            redraw: Redraw::Idle,
            last_frame: None,
        }
    }
}

/// Modificadores de un atajo, en el orden Ctrl, Alt, Shift, Super.
pub(crate) type Modifiers = [bool; 4];

pub struct Wlwm {
    pub(crate) start_time: Instant,
    pub(crate) display: DisplayHandle,
    pub(crate) loop_handle: LoopHandle<'static, Wlwm>,
    pub(crate) loop_signal: LoopSignal,
    pub(crate) backend: Option<Box<dyn Backend>>,
    socket_name: Option<OsString>,

    pub(crate) config: Config,
    pub(crate) bindings: HashMap<(Modifiers, Keysym), Binding>,
    pub(crate) texts: Texts,
    pub(crate) skin: Skin,
    /// Se cargan con el primer texto, porque leer las del sistema tarda.
    pub(crate) fonts: Option<Fonts>,

    pub(crate) screens: Vec<Screen>,
    /// Ventanas a la vista: las del escritorio actual que no están minimizadas.
    pub(crate) space: Space<Window>,
    /// Todas las que tienen contenido, de la última usada a la primera.
    pub(crate) recent: Vec<Window>,
    /// Ventanas creadas que todavía no mostraron contenido, o que lo quitaron.
    pub(crate) unmapped: Vec<Window>,
    pub(crate) opened: usize,
    pub(crate) desktop: usize,
    pub(crate) desktop_count: usize,
    /// Lo que minimizó "Mostrar escritorio".
    pub(crate) cleared: Vec<Window>,
    pub(crate) popups: PopupManager,

    pub(crate) seat: Seat<Wlwm>,
    /// Ventana activa, aunque una barra o un menú tengan el teclado.
    pub(crate) active: Option<Window>,
    /// Barra o panel que pidió el teclado con un clic.
    pub(crate) focused_layer: Option<LayerSurface>,
    pub(crate) hovered: Option<(Window, FramePart)>,
    /// Parte del marco sobre la que se pulsó.
    pub(crate) pressed: Option<(Window, FramePart, u32)>,
    pub(crate) last_title_click: Option<(Window, Instant, Point<f64, Logical>)>,
    /// Corre en una ventana de otro escritorio.
    pub(crate) nested: bool,
    pub(crate) engine: Engine,
    pub(crate) menu: Option<SystemMenu>,
    pub(crate) snap_panel: Option<SnapPanel>,
    /// El puntero está detenido sobre «maximizar».
    pub(crate) snap_waiting: Option<Waiting>,
    /// Alt+Tab o vista de tareas.
    pub(crate) overview: Option<Overview>,
    pub(crate) icons: Icons,
    /// Dónde quedaría la ventana que se arrastra si se suelta ahora.
    pub(crate) snap: Option<(Output, Layout)>,
    pub(crate) dropped: Option<Dropped>,
    /// Teclas que tomó un atajo: su liberación tampoco llega al cliente.
    pub(crate) swallowed_keys: HashSet<Keycode>,
    pub(crate) swallowed_buttons: HashSet<u32>,
    pub(crate) client_cursor: CursorImageStatus,
    pub(crate) grab_cursor: Option<CursorIcon>,
    pub(crate) drag_icon: Option<WlSurface>,

    /// Super está pulsada y no se usó con nada más: al soltarla se abre el menú inicio.
    pub(crate) logo_alone: Option<Keycode>,

    pub(crate) ipc: Ipc,
    pub(crate) keyboard_layouts: KeyboardLayouts,
    pub(crate) replaced_keymap: ReplacedKeymap,
    /// Tecla de volumen o brillo que se mantiene apretada.
    pub(crate) repeating: Option<(Keycode, RegistrationToken)>,
    pub(crate) protocols: Protocols,
    pub(crate) x11: X11State,
    /// Monitores a prueba, hasta que alguien confirme.
    pub(crate) trial: Option<Trial>,
    pub(crate) screens_off: bool,
}

impl Wlwm {
    pub fn new(event_loop: &EventLoop<'static, Self>, config: Config) -> anyhow::Result<Self> {
        let display: Display<Self> = Display::new().context("no se pudo crear el servidor Wayland")?;
        let dh = display.handle();
        let loop_handle = event_loop.handle();
        dispatch_clients(display, &loop_handle)?;

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        seat.add_keyboard(XkbConfig::default(), 500, 30)
            .context("no se pudo cargar la distribución de teclado")?;
        seat.add_pointer();

        let mut state = Self {
            start_time: Instant::now(),
            protocols: Protocols::new(&dh, &loop_handle, seat_state),
            display: dh,
            loop_handle,
            loop_signal: event_loop.get_signal(),
            backend: None,
            socket_name: None,
            config: Config::default(),
            bindings: HashMap::new(),
            texts: Texts::from_env(),
            skin: Skin::builtin(Mode::default()),
            fonts: None,
            screens: Vec::new(),
            space: Space::default(),
            recent: Vec::new(),
            unmapped: Vec::new(),
            opened: 0,
            desktop: 0,
            desktop_count: 1,
            cleared: Vec::new(),
            popups: PopupManager::default(),
            seat,
            active: None,
            focused_layer: None,
            hovered: None,
            pressed: None,
            last_title_click: None,
            nested: false,
            engine: Engine::default(),
            menu: None,
            snap_panel: None,
            snap_waiting: None,
            overview: None,
            icons: Icons::default(),
            snap: None,
            dropped: None,
            swallowed_keys: HashSet::new(),
            swallowed_buttons: HashSet::new(),
            client_cursor: CursorImageStatus::default_named(),
            grab_cursor: None,
            drag_icon: None,
            logo_alone: None,
            ipc: Ipc::default(),
            keyboard_layouts: KeyboardLayouts::default(),
            replaced_keymap: None,
            repeating: None,
            x11: X11State::default(),
            trial: None,
            screens_off: false,
        };
        state.apply_config(config);
        Ok(state)
    }

    /// Aplica una configuración ya validada.
    pub fn apply_config(&mut self, mut config: Config) {
        // Sin esto, cada descarga del primer inicio volvería a aplicar monitores y teclado.
        if self.config.differs_only_in_setup(&config) {
            self.config.setup = config.setup;
            return;
        }
        self.keep_trial(&mut config);
        self.restore_keymap();
        if let Some(keyboard) = self.seat.get_keyboard() {
            let new = &config.keyboard;
            keyboard.change_repeat_info(new.repeat_rate.into(), new.repeat_delay.into());
            let old = &self.config.keyboard;
            if (&new.layout, &new.variant, &new.options) != (&old.layout, &old.variant, &old.options) {
                let xkb = XkbConfig {
                    layout: &new.layout,
                    variant: &new.variant,
                    options: Some(new.options.clone()).filter(|options| !options.is_empty()),
                    ..XkbConfig::default()
                };
                if let Err(error) = keyboard.set_xkb_config(self, xkb) {
                    warn!(%error, layout = new.layout, "se mantiene la distribución de teclado anterior");
                }
            }
            self.notice_keyboard_layout();
        }
        self.bindings = config
            .bindings()
            .into_iter()
            .filter_map(|(shortcut, binding)| {
                let key = xkb::keysym_from_name(&shortcut.key, xkb::KEYSYM_CASE_INSENSITIVE);
                if key == Keysym::NoSymbol {
                    warn!(%shortcut, "se ignora un atajo: esa tecla no existe");
                    return None;
                }
                let modifiers = [shortcut.ctrl, shortcut.alt, shortcut.shift, shortcut.logo];
                Some(((modifiers, key), binding))
            })
            .collect();
        self.config = config;
        self.use_outputs();
    }

    pub fn skin(&self) -> &Skin {
        &self.skin
    }

    /// Cambia el aspecto y acomoda las ventanas a las medidas nuevas.
    pub fn set_skin(&mut self, skin: Skin) {
        if self.skin == skin {
            return;
        }
        if let Some(fonts) = &mut self.fonts {
            fonts.set_theme(&skin.fonts);
        }
        self.skin = skin;
        self.icons.reset(&self.skin.themes.icons);
        for window in &self.recent {
            window::data(window).frame.take();
        }
        self.close_menu();
        self.close_snap_panel();
        self.close_overview();
        self.arrange_all();
        self.refresh_pointer();
        self.queue_redraw();
        wlwm_ui::memory::trim();
    }

    pub(crate) fn shape(&self, window: &Window) -> Shape {
        window::shape(window, &self.skin.window)
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Abre el socket Wayland `name`, o el primero libre, y devuelve su nombre.
    pub fn listen(&mut self, name: Option<&str>) -> anyhow::Result<OsString> {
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
        self.listen_ipc(&name);
        self.socket_name = Some(name.clone());
        Ok(name)
    }

    /// Suma un cliente que habla por `stream`.
    pub fn connect(&mut self, stream: UnixStream) {
        let client = Arc::new(ClientState::default());
        if let Err(error) = self.display.insert_client(stream, client) {
            warn!(%error, "se rechazó un cliente");
        }
    }

    /// Abre un programa dentro del compositor, sin pasar por una shell.
    pub fn spawn(&mut self, command: &[String]) {
        let (Some((program, args)), Some(socket)) = (command.split_first(), &self.socket_name) else {
            return;
        };
        let mut command = std::process::Command::new(program);
        command
            .args(args)
            .env("WAYLAND_DISPLAY", socket)
            .env_remove("DISPLAY")
            .env_remove(wlwm_ipc::NESTED);
        if let Some(display) = self.x11_display() {
            command.env("DISPLAY", display);
        }
        // Que wlwm dibuje por CPU no obliga a los programas que abre.
        for (name, value) in &self.engine.before {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        if self.nested {
            command.env(wlwm_ipc::NESTED, "1");
        }
        match command.spawn() {
            // Se espera en un hilo aparte para no dejar un proceso zombi.
            Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
            Err(error) => {
                error!(%error, program, "no se pudo abrir el programa");
                self.broadcast(&wlwm_ipc::Event::NotOpened(program.clone()));
            }
        }
    }

    pub fn set_backend(&mut self, backend: Box<dyn Backend>) {
        self.backend = Some(backend);
        self.with_backend(|backend, state| backend.configure(state));
        self.queue_redraw();
    }

    pub(crate) fn with_backend<T>(&mut self, f: impl FnOnce(&mut dyn Backend, &mut Self) -> T) -> Option<T> {
        let mut backend = self.backend.take()?;
        let result = f(backend.as_mut(), self);
        self.backend = Some(backend);
        Some(result)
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
        for screen in &self.screens {
            layer_map_for_output(&screen.output).cleanup();
        }
        if self.hovered.as_ref().is_some_and(|(w, _)| !w.alive()) {
            self.hovered = None;
        }
        if self.menu.as_ref().is_some_and(|menu| !menu.window.alive()) {
            self.menu = None;
            self.queue_redraw();
        }
        self.watch_lock();
        self.place_overview();
        self.update_scales();
        self.update_idle_inhibition();
        crate::foreign::refresh(self);
        if let Err(error) = self.display.flush_clients() {
            warn!(%error, "no se pudieron enviar eventos a los clientes");
        }
    }

    /// Pide un cuadro en todos los monitores. Varios pedidos seguidos dan un solo cuadro.
    pub fn queue_redraw(&mut self) {
        if self.backend.is_none() {
            return;
        }
        for screen in &mut self.screens {
            match &mut screen.redraw {
                Redraw::Queued => continue,
                Redraw::Waiting { again } => {
                    *again = true;
                    continue;
                }
                Redraw::Idle => {}
            }
            let frame_time = frame_time(&screen.output);
            let wait = screen
                .last_frame
                .map_or(Duration::ZERO, |last| frame_time.saturating_sub(last.elapsed()));
            let output = screen.output.clone();
            let timer = self
                .loop_handle
                .insert_source(Timer::from_duration(wait), move |_, _, state| {
                    state.redraw(&output);
                    TimeoutAction::Drop
                });
            match timer {
                Ok(_) => screen.redraw = Redraw::Queued,
                Err(error) => warn!(%error, "no se pudo programar el cuadro"),
            }
        }
    }

    fn screen_mut(&mut self, output: &Output) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|screen| screen.output == *output)
    }

    fn redraw(&mut self, output: &Output) {
        let Some(screen) = self.screen_mut(output) else {
            return;
        };
        screen.redraw = Redraw::Idle;
        screen.last_frame = Some(Instant::now());
        if self.screens_off {
            self.cover(output, true);
            self.serve_captures();
            return;
        }
        let rendered = self
            .with_backend(|backend, state| backend.render(state, output))
            .unwrap_or(Rendered::Skipped);
        match rendered {
            Rendered::Skipped => {
                self.cover(output, true);
                return;
            }
            Rendered::Done => self.cover(output, true),
            Rendered::Pending => {
                self.cover(output, false);
                if let Some(screen) = self.screen_mut(output) {
                    screen.redraw = Redraw::Waiting { again: false };
                }
            }
        }
        self.send_frames(output);
        self.serve_captures();
    }

    /// El último cuadro de `output` ya está en pantalla. Falso si no se esperaba ninguno.
    pub fn frame_shown(&mut self, output: &Output) -> bool {
        self.cover_shown(output);
        let Some(screen) = self.screen_mut(output) else {
            return false;
        };
        let expected = matches!(screen.redraw, Redraw::Waiting { .. });
        let again = matches!(screen.redraw, Redraw::Waiting { again: true });
        if expected {
            screen.redraw = Redraw::Idle;
            // Una pantalla virtual avisa al instante: igual se limita a dos cuadros por período.
            let early = frame_time(&screen.output) / 2;
            screen.last_frame = screen.last_frame.and_then(|last| last.checked_sub(early));
        }
        if again {
            self.queue_redraw();
        }
        expected
    }

    /// Olvida los cuadros en camino: el backend perdió la pantalla y ya no va a avisar.
    pub fn reset_frames(&mut self) {
        for screen in &mut self.screens {
            if matches!(screen.redraw, Redraw::Waiting { .. }) {
                screen.redraw = Redraw::Idle;
            }
        }
    }

    /// Avisa a los clientes que pueden preparar el próximo cuadro.
    fn send_frames(&self, output: &Output) {
        let time = self.start_time.elapsed();
        let once = Some(Duration::ZERO);
        let locked = self.is_locked();
        // Lo que está tapado no necesita dibujarse.
        if !locked {
            for window in self.space.elements_for_output(output) {
                window.send_frame(output, time, once, |_, _| Some(output.clone()));
            }
            for layer in layer_map_for_output(output).layers() {
                layer.send_frame(output, time, once, |_, _| Some(output.clone()));
            }
        }
        let cursor = match &self.client_cursor {
            CursorImageStatus::Surface(surface) => Some(surface),
            _ => None,
        };
        let lock = self.protocols.lock.surface_on(output);
        for surface in cursor.into_iter().chain(&self.drag_icon).chain(lock) {
            smithay::desktop::utils::send_frames_surface_tree(surface, output, time, once, |_, _| {
                Some(output.clone())
            });
        }
    }

    /// Pedidos de aviso de presentación de todo lo que se ve en `output`.
    pub(crate) fn presentation_feedback(&self, output: &Output) -> OutputPresentationFeedback {
        let mut feedback = OutputPresentationFeedback::new(output);
        if self.is_locked() {
            return feedback;
        }
        for window in self.space.elements_for_output(output) {
            window.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| PresentationKind::empty(),
            );
        }
        for layer in layer_map_for_output(output).layers() {
            layer.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| PresentationKind::empty(),
            );
        }
        feedback
    }

    /// Ofrece a los clientes los formatos de búfer de GPU que entiende el renderizador.
    pub(crate) fn enable_dmabuf(&mut self, renderer: &GlesRenderer) {
        if self.engine.forced {
            // Con una GPU presente los programas dibujarían en su memoria, que el procesador no
            // siempre puede leer. Sin esta oferta mandan memoria común.
            return;
        }
        let formats = renderer.dmabuf_formats();
        let mut writable = renderer.egl_context().dmabuf_render_formats().iter();
        self.protocols.capture.gpu = writable.any(|format| format.code == Fourcc::Xrgb8888);
        let device = EGLDevice::device_for_display(renderer.egl_context().display())
            .and_then(|device| device.try_get_render_node())
            .ok()
            .flatten();
        // Mesa necesita saber cuál es la GPU para usarla; sin ese dato dibuja por CPU.
        let feedback = device.and_then(|node| {
            DmabufFeedbackBuilder::new(node.dev_id(), formats.clone())
                .build()
                .ok()
        });
        let dmabuf = &mut self.protocols.dmabuf;
        if let Some(feedback) = feedback {
            dmabuf.create_global_with_default_feedback::<Self>(&self.display, &feedback);
        } else if formats.iter().next().is_some() {
            dmabuf.create_global::<Self>(&self.display, formats);
        }
    }

    pub fn window_for(&self, surface: &WlSurface) -> Option<&Window> {
        self.recent.iter().find(|w| window::owns(w, surface))
    }

    /// Contenido de las ventanas visibles, de atrás hacia adelante.
    pub fn windows(&self) -> Vec<Rect> {
        self.space
            .elements()
            .filter(|w| !window::is_popup(w))
            .filter_map(|w| self.space.element_geometry(w))
            .collect()
    }

    /// La ventana de adelante en `output` está en pantalla completa: tapa la barra de tareas.
    ///
    /// Una que está siempre encima no la destapa.
    pub(crate) fn is_covered(&self, output: &Output) -> bool {
        self.space
            .elements_for_output(output)
            .rev()
            .filter(|window| !window::is_popup(window))
            .map(window::data)
            .find(|data| !data.on_top.get() || data.layout.get() == Layout::Fullscreen)
            .is_some_and(|data| data.layout.get() == Layout::Fullscreen)
    }

    pub fn under(&self, point: Point<f64, Logical>) -> Under {
        if self.is_locked() {
            return self
                .lock_under(point)
                .map_or(Under::Nothing, |(surface, origin)| Under::Lock(surface, origin));
        }
        let Some(output) = self.output_at(point) else {
            return Under::Nothing;
        };
        let layers: &[Layer] = if self.is_covered(&output) {
            &[Layer::Overlay]
        } else {
            &[Layer::Overlay, Layer::Top]
        };
        self.layer_under(&output, layers, point)
            .or_else(|| self.window_under(point))
            .or_else(|| self.layer_under(&output, &[Layer::Top, Layer::Bottom, Layer::Background], point))
            .unwrap_or(Under::Nothing)
    }

    fn layer_under(&self, output: &Output, order: &[Layer], point: Point<f64, Logical>) -> Option<Under> {
        let origin = self.output_rect(output).loc;
        let map = layer_map_for_output(output);
        let local = point - origin.to_f64();
        order
            .iter()
            .flat_map(|layer| map.layers_on(*layer).rev())
            .find_map(|layer| {
                let loc = map.layer_geometry(layer)?.loc;
                let (surface, offset) = layer.surface_under(local - loc.to_f64(), WindowSurfaceType::ALL)?;
                Some(Under::Layer(
                    layer.clone(),
                    surface,
                    (offset + loc + origin).to_f64(),
                ))
            })
    }

    fn window_under(&self, point: Point<f64, Logical>) -> Option<Under> {
        self.space.elements().rev().find_map(|window| {
            let content = self.space.element_geometry(window)?;
            // `surface_under` cuenta desde el origen de la superficie, no de la geometría.
            let origin = content.loc - window.geometry().loc;
            if let Some((surface, offset)) =
                window.surface_under(point - origin.to_f64(), WindowSurfaceType::ALL)
            {
                return Some(Under::Window(window.clone(), surface, (offset + origin).to_f64()));
            }
            let part = frame_part(content, self.shape(window), point)?;
            Some(Under::Frame(window.clone(), part))
        })
    }

    /// Ventana activa que además tiene el teclado, ella o uno de sus menús.
    pub(crate) fn focused(&self) -> Option<&Window> {
        let surface = self.seat.get_keyboard()?.current_focus()?.surface().clone();
        let root = self
            .popups
            .find_popup(&surface)
            .and_then(|popup| find_popup_root_surface(&popup).ok());
        self.window_for(root.as_ref().unwrap_or(&surface))
    }

    /// Ventana que se está usando: ninguna si el último clic fue en el escritorio.
    ///
    /// Sigue siendo la misma mientras un panel, como el menú inicio, tiene el teclado.
    pub(crate) fn in_use(&self) -> Option<&Window> {
        let on_desktop = self
            .focused_layer
            .as_ref()
            .is_some_and(|layer| matches!(layer.layer(), Layer::Background | Layer::Bottom));
        self.active.as_ref().filter(|_| !on_desktop)
    }

    /// Da el teclado a quien le corresponde: un panel que lo exige, uno que lo pidió, o la
    /// ventana activa.
    pub(crate) fn refresh_keyboard_focus(&mut self) {
        let accepts = |layer: &LayerSurface, kind| {
            layer.alive()
                && layer.cached_state().keyboard_interactivity == kind
                && layer.bbox().size != Default::default()
        };
        let exclusive = self.screens.iter().find_map(|screen| {
            let map = layer_map_for_output(&screen.output);
            [Layer::Overlay, Layer::Top]
                .into_iter()
                .flat_map(|layer| map.layers_on(layer).rev())
                .find(|layer| accepts(layer, KeyboardInteractivity::Exclusive))
                .map(|layer| layer.wl_surface().clone())
        });
        if self
            .focused_layer
            .as_ref()
            .is_some_and(|layer| !accepts(layer, KeyboardInteractivity::OnDemand))
        {
            self.focused_layer = None;
        }
        let target = exclusive
            .or_else(|| {
                self.focused_layer
                    .as_ref()
                    .map(|layer| layer.wl_surface().clone())
            })
            .map(KeyboardFocus::Wayland)
            .or_else(|| {
                let window = self.active.as_ref()?;
                let surface = window.wl_surface()?.into_owned();
                Some(match window.x11_surface() {
                    Some(x11) => KeyboardFocus::X11(x11.clone(), surface),
                    None => KeyboardFocus::Wayland(surface),
                })
            });
        let target = if self.is_locked() {
            self.lock_focus().map(KeyboardFocus::Wayland)
        } else {
            target
        };
        if let Some(keyboard) = self.seat.get_keyboard()
            && keyboard.current_focus() != target
        {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
            self.queue_redraw();
        }
    }
}

pub(crate) fn frame_time(output: &Output) -> Duration {
    let refresh = output
        .current_mode()
        .map_or(60_000, |mode| mode.refresh.max(1_000));
    Duration::from_secs_f64(1_000.0 / f64::from(refresh))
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
