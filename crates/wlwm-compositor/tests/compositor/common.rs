//! Compositor sin pantalla y cliente mínimo para las pruebas.

use std::{
    fs::File,
    io::Write,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use smithay::{
    backend::input::{ButtonState, InputTime, KeyState},
    output::Output,
    reexports::calloop::{
        EventLoop,
        channel::{Event as ChannelEvent, Sender, channel},
    },
    utils::Transform,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_registry::WlRegistry,
        wl_seat::WlSeat,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup::XdgPopup,
    xdg_positioner::XdgPositioner,
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};
use wayland_protocols_misc::server_decoration::client::{
    org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
    org_kde_kwin_server_decoration_manager::OrgKdeKwinServerDecorationManager,
};
use wlwm_compositor::{Backend, Rendered, WindowInfo, Wlwm, geometry::Rect};
use wlwm_config::Config;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
const TIMEOUT: Duration = Duration::from_secs(3);

type Task = Box<dyn FnOnce(&mut Wlwm) + Send>;

struct NoScreen;

impl Backend for NoScreen {
    fn render(&mut self, _state: &mut Wlwm, _output: &Output) -> Rendered {
        Rendered::Done
    }
}

/// Compositor corriendo en su propio hilo.
pub struct Server {
    tasks: Sender<Task>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Un monitor de 1280x800.
    pub fn start() -> Self {
        Self::start_with("", &[(1280, 800)])
    }

    /// Un monitor por tamaño, llamados `test-0`, `test-1`...
    pub fn start_with(config: &str, outputs: &[(i32, i32)]) -> Self {
        let config = Config::parse(config).unwrap();
        let outputs = outputs.to_vec();
        let (tasks, receiver) = channel::<Task>();
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let mut event_loop: EventLoop<Wlwm> = EventLoop::try_new().unwrap();
            let mut state = Wlwm::new(&event_loop, config).unwrap();
            for (index, size) in outputs.into_iter().enumerate() {
                state.add_virtual_output(&format!("test-{index}"), size.into(), Transform::Normal);
            }
            state.set_backend(Box::new(NoScreen));
            event_loop
                .handle()
                .insert_source(receiver, |event, _, state| match event {
                    ChannelEvent::Msg(task) => task(state),
                    ChannelEvent::Closed => state.stop(),
                })
                .unwrap();
            ready.send(()).unwrap();
            state.run(&mut event_loop).unwrap();
        });
        started.recv_timeout(TIMEOUT).unwrap();
        Self {
            tasks,
            thread: Some(thread),
        }
    }

    /// Ejecuta `task` en el hilo del compositor. Falla si el compositor murió.
    pub fn run<T: Send + 'static>(&self, task: impl FnOnce(&mut Wlwm) -> T + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        self.tasks
            .send(Box::new(move |state| sender.send(task(state)).unwrap()))
            .expect("el compositor terminó");
        receiver.recv_timeout(TIMEOUT).expect("el compositor no responde")
    }

    pub fn windows(&self) -> Vec<Rect> {
        self.run(|state| state.windows())
    }

    /// Todas las ventanas, de la última usada a la primera.
    pub fn all(&self) -> Vec<WindowInfo> {
        self.run(|state| state.describe())
    }

    /// Espera hasta que las ventanas cumplan `condition`.
    pub fn wait_windows(&self, condition: impl Fn(&[Rect]) -> bool) -> Vec<Rect> {
        let start = Instant::now();
        loop {
            let windows = self.windows();
            if condition(&windows) {
                return windows;
            }
            assert!(start.elapsed() < TIMEOUT, "no se cumplió: {windows:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn motion(&self, x: i32, y: i32) {
        self.run(move |state| state.pointer_motion((f64::from(x), f64::from(y)).into(), InputTime::now()));
    }

    pub fn button(&self, pressed: bool) {
        self.press(BTN_LEFT, pressed);
    }

    pub fn click(&self, code: u32, at: (i32, i32)) {
        self.motion(at.0, at.1);
        self.press(code, true);
        self.press(code, false);
    }

    pub fn press(&self, code: u32, pressed: bool) {
        let button = if pressed {
            ButtonState::Pressed
        } else {
            ButtonState::Released
        };
        self.run(move |state| state.pointer_button(code, button, InputTime::now()));
    }

    pub fn drag(&self, from: (i32, i32), to: (i32, i32)) {
        self.motion(from.0, from.1);
        self.button(true);
        self.motion((from.0 + to.0) / 2, (from.1 + to.1) / 2);
        self.motion(to.0, to.1);
        self.button(false);
    }

    /// `code` es el código de `linux/input-event-codes.h`.
    pub fn key(&self, code: u32, pressed: bool) {
        let key = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        self.run(move |state| state.key((code + 8).into(), key, InputTime::now()));
    }

    /// Pulsa `codes` en orden y los suelta al revés.
    pub fn shortcut(&self, codes: &[u32]) {
        codes.iter().for_each(|code| self.key(*code, true));
        codes.iter().rev().for_each(|code| self.key(*code, false));
    }

    pub fn connect(&self) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();
        self.run(move |state| state.connect(theirs));
        ours
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Durante otro pánico no se encadena un segundo.
        let _ = self.tasks.send(Box::new(|state| state.stop()));
        if let Some(thread) = self.thread.take() {
            let result = thread.join();
            if !std::thread::panicking() {
                result.expect("el compositor entró en pánico");
            }
        }
    }
}

/// Lo que el compositor le dijo al cliente.
#[derive(Default)]
pub struct Events {
    pub configures: u32,
    pub size: (i32, i32),
    pub active: bool,
    pub close_requested: bool,
    pub states: Vec<xdg_toplevel::State>,
    pub has_keyboard: bool,
    pub keys: Vec<(u32, bool)>,
    /// Largo del mapa de teclado.
    pub keymap: u32,
    pub press_serial: u32,
    /// Permiso de activación recibido.
    pub token: Option<String>,
    pub pointer_inside: bool,
    pub shell: crate::shell::ShellEvents,
    pub lock: crate::lock::LockEvents,
    pub capture: crate::capture::CaptureEvents,
    pub method: crate::input_method::MethodEvents,
    pub monitors: crate::output_management::OutputEvents,
}

pub struct TestClient {
    queue: EventQueue<Events>,
    pub handle: QueueHandle<Events>,
    pub globals: GlobalList,
    pub events: Events,
    pub compositor: WlCompositor,
    pub shm: WlShm,
    pub wm_base: XdgWmBase,
    pub seat: WlSeat,
    kde: OrgKdeKwinServerDecorationManager,
}

pub struct TestWindow {
    pub surface: WlSurface,
    pub xdg_surface: XdgSurface,
    pub toplevel: XdgToplevel,
}

impl TestClient {
    pub fn new(server: &Server) -> Self {
        let connection = Connection::from_socket(server.connect()).unwrap();
        let (globals, queue) = registry_queue_init::<Events>(&connection).unwrap();
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=5, ()).unwrap();
        seat.get_keyboard(&handle, ());
        seat.get_pointer(&handle, ());
        Self {
            events: Events::default(),
            compositor: globals.bind(&handle, 1..=5, ()).unwrap(),
            shm: globals.bind(&handle, 1..=1, ()).unwrap(),
            wm_base: globals.bind(&handle, 1..=3, ()).unwrap(),
            kde: globals.bind(&handle, 1..=1, ()).unwrap(),
            seat,
            globals,
            queue,
            handle,
        }
    }

    pub fn sync(&mut self) {
        self.queue.roundtrip(&mut self.events).unwrap();
    }

    /// Como `sync`, pero devuelve si la conexión sigue viva.
    pub fn try_sync(&mut self) -> bool {
        self.queue.roundtrip(&mut self.events).is_ok()
    }

    #[track_caller]
    pub fn wait(&mut self, condition: impl Fn(&Events) -> bool) {
        let start = Instant::now();
        while !condition(&self.events) {
            assert!(
                start.elapsed() < TIMEOUT,
                "el evento esperado no llegó: {:?}",
                self.events.keys
            );
            self.sync();
        }
    }

    pub fn create_window(&mut self, framed: bool) -> TestWindow {
        let surface = self.compositor.create_surface(&self.handle, ());
        if framed {
            self.kde.create(&surface, &self.handle, ());
        }
        let xdg_surface = self.wm_base.get_xdg_surface(&surface, &self.handle, ());
        let toplevel = xdg_surface.get_toplevel(&self.handle, ());
        TestWindow {
            surface,
            xdg_surface,
            toplevel,
        }
    }

    /// Crea una ventana y le pone contenido de `width` x `height`.
    pub fn open_window(&mut self, framed: bool, width: i32, height: i32) -> TestWindow {
        let window = self.create_window(framed);
        let before = self.events.configures;
        window.surface.commit();
        self.wait(|events| events.configures > before);
        self.draw(&window, width, height);
        window
    }

    /// Dibuja la ventana al tamaño que pidió el compositor, como hace un cliente común.
    pub fn follow_size(&mut self, window: &TestWindow) {
        self.sync();
        let (width, height) = self.events.size;
        assert!(width > 0 && height > 0, "el compositor no pidió un tamaño");
        self.draw(window, width, height);
    }

    pub fn draw(&mut self, window: &TestWindow, width: i32, height: i32) {
        let buffer = self.buffer(width, height);
        window.surface.attach(Some(&buffer), 0, 0);
        window.surface.damage(0, 0, i32::MAX, i32::MAX);
        window.surface.commit();
        self.sync();
    }

    pub fn buffer(&self, width: i32, height: i32) -> WlBuffer {
        let size = width * height * 4;
        let mut file: File = tempfile::tempfile().unwrap();
        file.write_all(&vec![0xff; size as usize]).unwrap();
        let pool = self.shm.create_pool(file.as_fd(), size, &self.handle, ());
        pool.create_buffer(0, width, height, width * 4, Format::Argb8888, &self.handle, ())
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for Events {
    fn event(
        _: &mut Self,
        base: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for Events {
    fn event(
        state: &mut Self,
        surface: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            state.configures += 1;
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Events {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                state.size = (width, height);
                state.states = states
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter_map(|value| xdg_toplevel::State::try_from(u32::from_ne_bytes(*value)).ok())
                    .collect();
                state.active = state.states.contains(&xdg_toplevel::State::Activated);
            }
            xdg_toplevel::Event::Close => state.close_requested = true,
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Events {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { .. } => state.has_keyboard = true,
            wl_keyboard::Event::Keymap { size, .. } => state.keymap = size,
            wl_keyboard::Event::Leave { .. } => state.has_keyboard = false,
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(value),
                ..
            } => state.keys.push((key, value == wl_keyboard::KeyState::Pressed)),
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for Events {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { .. } => state.pointer_inside = true,
            wl_pointer::Event::Leave { .. } => state.pointer_inside = false,
            wl_pointer::Event::Button { serial, .. } => state.press_serial = serial,
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for Events {
    fn event(
        state: &mut Self,
        _: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            state.token = Some(token);
        }
    }
}

delegate_noop!(Events: XdgActivationV1);
delegate_noop!(Events: ignore WlSeat);
delegate_noop!(Events: ignore WlShm);
delegate_noop!(Events: ignore WlBuffer);
delegate_noop!(Events: ignore WlSurface);
delegate_noop!(Events: ignore XdgPopup);
delegate_noop!(Events: ignore OrgKdeKwinServerDecoration);
delegate_noop!(Events: ignore OrgKdeKwinServerDecorationManager);
delegate_noop!(Events: WlCompositor);
delegate_noop!(Events: WlShmPool);
delegate_noop!(Events: XdgPositioner);
