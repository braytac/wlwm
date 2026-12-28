//! Conexión con el compositor, entrada y comprobación de la contraseña.

use std::{path::PathBuf, sync::mpsc, time::Duration};

use anyhow::{Context, bail};
use jiff::ZonedDateTime;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle, RegistrationToken,
            channel::{self, Channel, Sender},
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{
                wl_keyboard::WlKeyboard,
                wl_output::{Transform, WlOutput},
                wl_pointer::WlPointer,
                wl_seat::WlSeat,
                wl_surface::WlSurface,
            },
        },
        protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{
            BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler, cursor_shape::CursorShapeManager,
        },
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure,
    },
    shm::{Shm, ShmHandler},
};
use tracing::{error, info, warn};
use wlwm_config::{ColorMode, Config, Saver};
use wlwm_theme::{Look, Mode, Skin};
use wlwm_ui::{Fonts, Globals, ScaleHandler, Surface};

use crate::{
    i18n::Texts,
    images::{self, Set},
    pam::{self, Talk, User},
    secret::Secret,
    view::{Msg, Stage, View},
};

/// Sin tocar nada, se borra lo escrito y vuelve la hora.
const PATIENCE: Duration = Duration::from_secs(30);
/// Lo que hay que mover el mouse para salir del protector. Un golpe en la mesa no cuenta.
const NUDGE: f64 = 10.0;

struct Screen {
    output: WlOutput,
    // Va antes que `lock`: se suelta primero, como pide el protocolo de escala.
    content: Surface<Msg>,
    lock: SessionLockSurface,
    images: Option<Set>,
    /// Ya se pidieron las imágenes de este tamaño.
    asked: (u32, u32),
    dirty: bool,
}

/// Una comprobación en curso, en su propio hilo.
struct Check {
    answers: mpsc::Sender<Secret>,
    /// PAM pregunta otra cosa y está esperando.
    question: Option<String>,
}

enum FromPam {
    Question(String),
    Message(String),
    Done(bool),
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shm: Shm,
    ui: Globals,
    cursor_shapes: Option<CursorShapeManager>,
    qh: QueueHandle<Self>,
    handle: LoopHandle<'static, Self>,
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    keyboard: Option<WlKeyboard>,

    lock: SessionLock,
    screens: Vec<Screen>,
    /// Superficie que tiene el teclado: ahí se escribe.
    focused: Option<WlSurface>,

    config: Config,
    skin: Skin,
    fonts: Fonts,
    texts: Texts,
    locale: String,
    user: User,
    images: Sender<Set>,
    from_pam: Sender<FromPam>,

    /// Lo que se muestra cuando nadie toca nada.
    rest: Stage,
    stage: Stage,
    /// El protector sale sin contraseña.
    free: bool,
    moment: (String, String),
    secret: Secret,
    check: Option<Check>,
    notice: Option<String>,
    caps: bool,
    layout: Option<String>,
    at: Option<(f64, f64)>,
    /// Serie de la llegada del puntero.
    entered: Option<u32>,
    /// Dónde estaba el mouse al aparecer el protector.
    start: Option<(f64, f64)>,
    waiting: Option<RegistrationToken>,
    result: Option<anyhow::Result<()>>,
}

pub fn run(config_path: Option<PathBuf>, saver: bool) -> anyhow::Result<()> {
    if !pam::is_configured() {
        bail!("falta /etc/pam.d/wlwm-lock: sin ese archivo no habría cómo desbloquear");
    }
    let user = pam::user().context("no se pudo saber qué usuario es")?;
    let connection = Connection::connect_to_env().context("no hay un compositor Wayland")?;
    let (globals, queue) = registry_queue_init(&connection).context("falló la conexión con el compositor")?;
    let qh: QueueHandle<App> = queue.handle();
    let mut event_loop: EventLoop<App> =
        EventLoop::try_new().context("no se pudo crear el bucle de eventos")?;
    let handle = event_loop.handle();
    WaylandSource::new(connection.clone(), queue)
        .insert(handle.clone())
        .map_err(|error| error.error)
        .context("no se pudo atender al compositor")?;

    let config = config_path.as_deref().map_or_else(Config::default, |path| {
        Config::load(path).unwrap_or_else(|error| {
            error!(%error, "configuración inválida; se usan los valores por defecto");
            Config::default()
        })
    });
    let look = Look {
        mode: match config.appearance.mode {
            ColorMode::Light => Mode::Light,
            ColorMode::Dark => Mode::Dark,
        },
        accent: config.appearance.accent.parse().ok(),
        translucent: false,
    };
    let skin = Skin::load(&config.appearance.skin, look, &wlwm_theme::folders())
        .inspect_err(|error| error!(%error, "no se pudo usar la skin"))
        .unwrap_or_else(|_| Skin::builtin(look));
    let (images, loaded) = channel::channel();
    let (from_pam, answers) = channel::channel();
    let lock = SessionLockState::new(&globals, &qh)
        .lock(&qh)
        .context("el compositor no soporta ext-session-lock")?;
    let rest = match config.lock.saver {
        Saver::Blank if saver => Stage::Blank,
        _ => Stage::Clock,
    };
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).context("falta wl_compositor")?,
        shm: Shm::bind(&globals, &qh).context("falta wl_shm")?,
        ui: Globals::bind(&globals, &qh),
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        qh,
        handle: handle.clone(),
        pointer: None,
        keyboard: None,
        lock,
        screens: Vec::new(),
        focused: None,
        fonts: Fonts::new(&skin.fonts),
        free: saver && !config.lock.password,
        config,
        skin,
        texts: Texts::from_env(),
        locale: wlwm_config::time_locale(),
        user,
        images,
        from_pam,
        rest,
        stage: rest,
        moment: Default::default(),
        secret: Secret::default(),
        check: None,
        notice: None,
        caps: false,
        layout: None,
        at: None,
        entered: None,
        start: None,
        waiting: None,
        result: None,
    };
    receive(&handle, loaded, App::use_images)?;
    receive(&handle, answers, App::hear_pam)?;
    app.start_clock();
    listen(&handle);
    let signal = event_loop.get_signal();
    event_loop
        .run(None, &mut app, move |app| {
            app.draw();
            if app.result.is_some() {
                signal.stop();
            }
        })
        .context("se cortó la conexión con el compositor")?;
    // El compositor tiene que recibir el desbloqueo antes de que se corte la conexión.
    connection
        .roundtrip()
        .context("se cortó la conexión con el compositor")?;
    app.result.unwrap_or(Ok(()))
}

fn receive<T: 'static>(
    handle: &LoopHandle<'static, App>,
    receiver: Channel<T>,
    mut each: impl FnMut(&mut App, T) + 'static,
) -> anyhow::Result<()> {
    handle
        .insert_source(receiver, move |event, _, app| {
            if let channel::Event::Msg(message) = event {
                each(app, message);
            }
        })
        .map_err(|error| error.error)
        .context("no se pudo atender a otro hilo")?;
    Ok(())
}

/// Escucha a wlwm: la distribución de teclado, y si hay que pedir la contraseña al salir.
fn listen(handle: &LoopHandle<'static, App>) {
    // Con otro compositor también se puede bloquear, sin esos datos.
    let Ok(mut client) = wlwm_ipc::Client::connect() else {
        return;
    };
    let (sender, receiver) = channel::channel();
    if client.send(&wlwm_ipc::Request::Subscribe).is_err()
        || receive(handle, receiver, App::hear_wlwm).is_err()
    {
        return warn!("no se va a mostrar la distribución de teclado");
    }
    std::thread::spawn(move || client.listen(|event| sender.send(event).is_ok()));
}

/// Le pasa a PAM lo que contesta la persona, desde otro hilo.
struct Relay {
    /// Lo que se escribió antes de empezar.
    first: Option<Secret>,
    answers: mpsc::Receiver<Secret>,
    to: Sender<FromPam>,
}

impl Talk for Relay {
    fn ask(&mut self, question: &str) -> Option<Secret> {
        if let Some(first) = self.first.take() {
            return Some(first);
        }
        self.to.send(FromPam::Question(question.trim().to_owned())).ok()?;
        self.answers.recv().ok()
    }

    fn tell(&mut self, message: &str) {
        // Solo falla si el programa ya está cerrando.
        let _ = self.to.send(FromPam::Message(message.trim().to_owned()));
    }
}

impl App {
    fn redraw(&mut self) {
        for screen in &mut self.screens {
            screen.dirty = true;
        }
    }

    fn start_clock(&mut self) {
        let tick = |app: &mut Self| {
            let now = ZonedDateTime::now();
            app.moment = app.texts.moment(&now, app.config.clock, &app.locale);
            if app.stage == Stage::Clock {
                app.redraw();
            }
            let passed = Duration::new(now.second() as u64, now.subsec_nanosecond() as u32);
            Duration::from_secs(60).saturating_sub(passed) + Duration::from_millis(5)
        };
        let timer = Timer::from_duration(tick(self));
        let added = self
            .handle
            .insert_source(timer, move |_, _, app| TimeoutAction::ToDuration(tick(app)));
        if let Err(error) = added {
            warn!(%error, "el reloj no va a avanzar");
        }
    }

    fn add_screen(&mut self, output: WlOutput) {
        if self.screens.iter().any(|screen| screen.output == output) {
            return;
        }
        let surface = self.compositor.create_surface(&self.qh);
        let content = Surface::new(surface.clone(), &self.ui, &self.qh);
        let lock = self.lock.create_lock_surface(surface, &output, &self.qh);
        self.screens.push(Screen {
            output,
            content,
            lock,
            images: None,
            asked: (0, 0),
            dirty: true,
        });
    }

    fn resized(&mut self, surface: &WlSurface, change: impl FnOnce(&mut Surface<Msg>)) {
        let found = self
            .screens
            .iter_mut()
            .find(|screen| screen.lock.wl_surface() == surface);
        let Some(screen) = found else {
            return;
        };
        change(&mut screen.content);
        screen.dirty = true;
        let pixels = screen.content.pixels();
        if pixels != screen.asked && pixels.0 > 0 && pixels.1 > 0 {
            screen.asked = pixels;
            let (scale, to) = (screen.content.scale(), self.images.clone());
            images::load(&self.user, &self.config.desktop, &self.skin, pixels, scale, to);
        }
    }

    fn use_images(&mut self, set: Set) {
        let pixels = set.pixels;
        let mut waiting: Vec<_> = self
            .screens
            .iter_mut()
            .filter(|screen| {
                screen.asked == pixels && screen.images.as_ref().is_none_or(|i| i.pixels != pixels)
            })
            .collect();
        // Cada monitor pidió las suyas: otro igual espera las que siguen.
        if let Some(screen) = waiting.first_mut() {
            screen.images = Some(set);
            screen.dirty = true;
        }
    }

    fn draw(&mut self) {
        // El teclado llega después del primer cuadro. Hasta entonces, el primer monitor.
        let main = self
            .focused
            .as_ref()
            .and_then(|focused| {
                let mut screens = self.screens.iter();
                screens.position(|screen| screen.lock.wl_surface() == focused)
            })
            .unwrap_or(0);
        for (index, screen) in self.screens.iter_mut().enumerate() {
            if !screen.dirty || !screen.content.ready() {
                continue;
            }
            screen.dirty = false;
            let images = screen.images.as_ref();
            let question = self.check.as_ref().and_then(|check| check.question.as_deref());
            let view = View {
                skin: &self.skin,
                texts: &self.texts,
                stage: self.stage,
                aside: index != main,
                wallpaper: images.and_then(|images| images.wallpaper.as_ref()),
                time: &self.moment.0,
                date: &self.moment.1,
                name: &self.user.name,
                picture: images.and_then(|images| images.picture.as_ref()),
                arrow: images.and_then(|images| images.arrow.as_ref()),
                typed: self.secret.len(),
                checking: self.check.is_some() && question.is_none(),
                question,
                notice: self.notice.as_deref(),
                caps: self.caps,
                layout: self.layout.as_deref(),
            };
            let scene = view.scene(screen.content.size(), &mut self.fonts, self.at);
            if let Err(error) = screen.content.show(scene, &mut self.fonts, &self.shm, &self.qh) {
                warn!(%error, "no se pudo dibujar");
            }
        }
    }

    fn unlock(&mut self) {
        info!("se desbloquea");
        self.lock.unlock();
        self.result = Some(Ok(()));
    }

    /// Alguien está usando el equipo.
    fn wake(&mut self) {
        if self.free {
            // Antes de la confirmación no hay nada que desbloquear.
            if self.lock.is_locked() {
                self.unlock();
            }
            return;
        }
        if self.stage != Stage::SignIn {
            self.stage = Stage::SignIn;
            self.show_cursor(None);
            self.redraw();
        }
        self.wait();
    }

    /// Vuelve a contar el tiempo sin tocar nada.
    fn wait(&mut self) {
        if let Some(waiting) = self.waiting.take() {
            self.handle.remove(waiting);
        }
        let timer = Timer::from_duration(PATIENCE);
        let added = self.handle.insert_source(timer, |_, _, app| {
            if app.check.as_ref().is_some_and(|check| check.question.is_none()) {
                return TimeoutAction::ToDuration(PATIENCE);
            }
            app.waiting = None;
            app.rest();
            TimeoutAction::Drop
        });
        self.waiting = added
            .inspect_err(|error| warn!(%error, "lo escrito va a quedar hasta que se borre"))
            .ok();
    }

    fn rest(&mut self) {
        self.secret = Secret::default();
        self.notice = None;
        self.start = self.at;
        // Al soltar el canal, PAM abandona su pregunta.
        self.check.take_if(|check| check.question.is_some());
        self.stage = self.rest;
        self.redraw();
    }

    fn submit(&mut self) {
        let secret = std::mem::take(&mut self.secret);
        self.notice = None;
        self.redraw();
        if let Some(check) = &mut self.check {
            if check.question.take().is_some() {
                // Si PAM ya se fue, `Done` llega enseguida.
                let _ = check.answers.send(secret);
            }
            return;
        }
        let (answers, receiver) = mpsc::channel();
        let mut talk = Relay {
            first: Some(secret),
            answers: receiver,
            to: self.from_pam.clone(),
        };
        self.check = Some(Check {
            answers,
            question: None,
        });
        let login = self.user.login.clone();
        std::thread::spawn(move || {
            let passed = pam::authenticate(&login, &mut talk);
            let _ = talk.to.send(FromPam::Done(passed));
        });
    }

    fn hear_pam(&mut self, event: FromPam) {
        match event {
            FromPam::Question(question) => {
                if let Some(check) = &mut self.check {
                    check.question = Some(question);
                }
            }
            FromPam::Message(message) => self.notice = Some(message),
            FromPam::Done(true) => return self.unlock(),
            FromPam::Done(false) => {
                info!("la contraseña no es correcta");
                self.check = None;
                self.notice.get_or_insert_with(|| self.texts.wrong.clone());
            }
        }
        self.redraw();
    }

    fn hear_wlwm(&mut self, event: wlwm_ipc::Event) {
        match event {
            wlwm_ipc::Event::Keyboard { layouts, active } => {
                self.layout = layouts.get(active).filter(|_| layouts.len() > 1).cloned();
                self.redraw();
            }
            wlwm_ipc::Event::LockAgain => self.free = false,
            _ => {}
        }
    }

    fn key(&mut self, event: &KeyEvent) {
        let checking = self.check.as_ref().is_some_and(|check| check.question.is_none());
        let asleep = self.stage != Stage::SignIn;
        self.wake();
        if checking || self.result.is_some() {
            return;
        }
        match event.keysym {
            // La tecla que despierta la pantalla no manda una contraseña vacía.
            Keysym::Return | Keysym::KP_Enter | Keysym::BackSpace if asleep => {}
            Keysym::Escape if asleep => {}
            Keysym::Return | Keysym::KP_Enter => self.submit(),
            Keysym::BackSpace => self.secret.pop(),
            Keysym::Escape => self.rest(),
            // Lo que cierra el protector suele ser una barra espaciadora o un Ctrl.
            Keysym::space if asleep => {}
            _ => {
                if let Some(text) = &event.utf8 {
                    self.secret.push(text);
                }
            }
        }
        self.redraw();
    }

    /// Muestra el puntero, salvo en el protector. `serial` es el de su llegada a la superficie.
    fn show_cursor(&mut self, serial: Option<u32>) {
        let Some((pointer, shape)) = &self.pointer else {
            return;
        };
        let serial = *self.entered.insert(serial.or(self.entered).unwrap_or_default());
        if self.stage == Stage::Blank {
            pointer.set_cursor(serial, None, 0, 0);
        } else if let Some(shape) = shape {
            shape.set_shape(serial, Shape::Default);
        }
    }
}

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        info!("pantalla bloqueada");
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        info!("ya había otro bloqueador");
        self.result = Some(Ok(()));
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        self.resized(surface.wl_surface(), |content| content.resize(configure.new_size));
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        scale: i32,
    ) {
        self.resized(surface, |content| content.set_integer_scale(scale));
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        for screen in &mut self.screens {
            if screen.lock.wl_surface() == surface {
                screen.content.frame_done();
            }
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl ScaleHandler for App {
    fn scale_changed(&mut self, surface: &WlSurface, scale: f64) {
        self.resized(surface, |content| content.set_scale(scale));
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.add_screen(output);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.screens.retain(|screen| screen.output != output);
        self.redraw();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer if self.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                    let shape = self
                        .cursor_shapes
                        .as_ref()
                        .map(|shapes| shapes.get_shape_device(&pointer, qh));
                    self.pointer = Some((pointer, shape));
                }
            }
            Capability::Keyboard if self.keyboard.is_none() => {
                self.keyboard = self
                    .seats
                    .get_keyboard(qh, &seat, None)
                    .inspect_err(|error| warn!(%error, "no hay teclado"))
                    .ok();
            }
            _ => {}
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer => {
                if let Some((pointer, shape)) = self.pointer.take() {
                    if let Some(shape) = shape {
                        shape.destroy();
                    }
                    pointer.release();
                }
            }
            Capability::Keyboard => {
                if let Some(keyboard) = self.keyboard.take() {
                    keyboard.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.at = Some(event.position);
                    self.start = self.start.or(self.at);
                    self.show_cursor(Some(serial));
                }
                PointerEventKind::Motion { .. } => {
                    self.at = Some(event.position);
                    let (x, y) = event.position;
                    let far = self
                        .start
                        .is_none_or(|start| (x - start.0).hypot(y - start.1) > NUDGE);
                    if self.stage == Stage::SignIn {
                        self.redraw();
                    } else if far && (self.free || self.stage == Stage::Blank) {
                        self.wake();
                    }
                }
                PointerEventKind::Leave { .. } => self.at = None,
                PointerEventKind::Press { button, .. } => {
                    let screen = self
                        .screens
                        .iter()
                        .find(|screen| screen.lock.wl_surface() == &event.surface);
                    let clicked = screen.and_then(|screen| screen.content.scene().at(event.position));
                    let submit = button == BTN_LEFT && clicked == Some(&Msg::Submit);
                    self.wake();
                    if submit && self.result.is_none() {
                        self.submit();
                    }
                }
                _ => {}
            }
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.focused = Some(surface.clone());
        self.redraw();
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        // Mantener apretado Intro no prueba la misma contraseña muchas veces.
        if !matches!(event.keysym, Keysym::Return | Keysym::KP_Enter) {
            self.key(&event);
        }
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        if self.caps != modifiers.caps_lock {
            self.caps = modifiers.caps_lock;
            self.redraw();
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
delegate_dispatch2!(App);
