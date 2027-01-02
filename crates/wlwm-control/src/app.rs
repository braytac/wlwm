//! Conexión con el compositor: ventanas, entrada y lo que llega de los otros hilos.

use std::{collections::VecDeque, path::PathBuf, sync::Arc, time::Duration};

use anyhow::Context;
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle, LoopSignal,
            channel::{self, Channel},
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
        keyboard::{self, KeyEvent, KeyboardHandler, Keysym, RawModifiers},
        pointer::{
            BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler, cursor_shape::CursorShapeManager,
        },
    },
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell, XdgSurface,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler},
};
use tracing::{error, warn};
use wlwm_config::{Config, Watcher};
use wlwm_ipc::{Event as IpcEvent, OutputSettings, Relay, Request as IpcRequest};
use wlwm_system::{audio, network};
use wlwm_theme::Look;
use wlwm_ui::{Fonts, Globals, Node, ScaleHandler, Scene, Surface};
use wlwm_xdg::{dirs::Dirs, launch::How};

use crate::{
    applets::{
        Applet,
        programs::{ConfirmChange, RemovalWarning, explain},
    },
    control::{Element, Event, Ui, Value},
    data::{Data, Found, Need, Refresh, Work},
    desktop::{Confirm, DesktopIcons, TrashBin},
    dialogs::{KeepScreens, Message},
    frame,
    i18n::Texts,
    icons::Icons,
    packages::Progress,
    panel::Panel,
    services::{self, Services, Update},
    shortcut::ShortcutDialog,
    toolkit::{Modifiers, Toolkit},
    unit_items::Scope,
    units::{self, Units},
    view::{Action, Answer, Cx, View},
    worker::{self, Response, Worker},
};

/// Lo que se espera a un servicio antes de decir que no está.
const PATIENCE: Duration = Duration::from_secs(4);
/// Tamaño mínimo de la ventana principal.
const SMALLEST: (u32, u32) = (480, 320);

struct Open {
    /// Distingue a las ventanas mientras viven.
    id: u32,
    // Va antes que `window`: se suelta primero, como pide el protocolo de escala.
    content: Surface<()>,
    window: Window,
    view: Box<dyn View>,
    toolkit: Toolkit,
    /// Ventana que la abrió, si la tapa.
    parent: Option<u32>,
    size: (u32, u32),
    active: bool,
    configured: bool,
    dirty: bool,
}

/// Lo que espera un permiso para pasar al frente.
enum Waiting {
    Launch(String),
    Typed(String),
    Raise(u32),
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shell: XdgShell,
    shm: Shm,
    ui: Globals,
    cursor_shapes: Option<CursorShapeManager>,
    activation: Option<ActivationState>,
    qh: QueueHandle<Self>,
    handle: LoopHandle<'static, Self>,
    signal: LoopSignal,

    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    keyboard: Option<WlKeyboard>,
    modifiers: Modifiers,
    seat: Option<WlSeat>,
    serial: u32,
    enter_serial: u32,
    shape: Option<Shape>,
    config_path: Option<PathBuf>,
    config: Config,
    /// La última guardada, para volver si falla la siguiente.
    saved: Config,
    /// Monitores que se están probando.
    trial: Vec<OutputSettings>,
    /// Cambios pedidos que todavía no terminaron: el programa no se cierra sin ellos.
    unfinished: usize,
    data: Data,
    texts: Texts,
    fonts: Fonts,
    icons: Icons,
    worker: Worker,
    services: Services,
    units: Units,
    audio: Option<std::sync::mpsc::Sender<audio::Command>>,
    ipc: Option<wlwm_ipc::Client>,
    needs: Vec<Need>,
    waiting: VecDeque<Waiting>,

    windows: Vec<Open>,
    next_id: u32,
    /// Hay un aviso periódico en marcha.
    ticking: bool,
}

/// Tipografía de los diálogos de XP, y las más parecidas que suele haber.
pub fn fonts() -> wlwm_theme::Fonts {
    let names = [
        "Tahoma",
        "Wine Tahoma",
        "Verdana",
        "DejaVu Sans Condensed",
        "Noto Sans",
        "DejaVu Sans",
        "Liberation Sans",
    ];
    wlwm_theme::Fonts {
        family: names.map(String::from).to_vec(),
        size: 11.0,
    }
}

/// Lo que se abre al empezar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Applet(Applet),
    DesktopIcons,
    Trash,
    EmptyTrash,
    NewShortcut,
    /// Edita el acceso directo de esta ruta.
    Shortcut(PathBuf),
}

impl Start {
    /// El que se pide por la línea de comandos.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "desktop-icons" => Some(Self::DesktopIcons),
            "trash" => Some(Self::Trash),
            "new-shortcut" => Some(Self::NewShortcut),
            "empty-trash" => Some(Self::EmptyTrash),
            _ => Applet::named(name).map(Self::Applet),
        }
    }
}

pub fn run(config_path: Option<PathBuf>, start: Option<Start>) -> anyhow::Result<()> {
    let connection = Connection::connect_to_env().context("no hay un compositor Wayland")?;
    let (globals, queue) = registry_queue_init(&connection).context("falló la conexión con el compositor")?;
    let qh: QueueHandle<App> = queue.handle();
    let mut event_loop: EventLoop<App> =
        EventLoop::try_new().context("no se pudo crear el bucle de eventos")?;
    let handle = event_loop.handle();
    WaylandSource::new(connection, queue)
        .insert(handle.clone())
        .map_err(|error| error.error)
        .context("no se pudo atender al compositor")?;

    let mut broken = None;
    let config = config_path.as_deref().map_or_else(Config::default, |path| {
        Config::load(path).unwrap_or_else(|error| {
            error!(%error, "configuración inválida; no se va a poder guardar");
            broken = Some(error.to_string());
            Config::default()
        })
    });
    let (responses, receiver) = channel::channel();
    let (updates, update_receiver) = channel::channel();
    let (unit_responses, unit_receiver) = channel::channel();
    let dirs = Dirs::from_env();
    let texts = Texts::from_env();
    let classic = worker::remembered(&dirs);
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).context("falta wl_compositor")?,
        shell: XdgShell::bind(&globals, &qh).context("falta xdg_wm_base")?,
        shm: Shm::bind(&globals, &qh).context("falta wl_shm")?,
        ui: Globals::bind(&globals, &qh),
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        activation: ActivationState::bind(&globals, &qh).ok(),
        qh,
        handle: handle.clone(),
        signal: event_loop.get_signal(),
        pointer: None,
        keyboard: None,
        modifiers: Modifiers::default(),
        seat: None,
        serial: 0,
        enter_serial: 0,
        shape: None,
        saved: config.clone(),
        config,
        trial: Vec::new(),
        unfinished: 0,
        data: Data {
            pictures: dirs
                .user("PICTURES", "Pictures")
                .unwrap_or_else(|| dirs.home.clone()),
            units: units::State::new(units::is_available()),
            ..Data::default()
        },
        texts,
        fonts: Fonts::new(&fonts()),
        icons: Icons::default(),
        worker: worker::start(dirs, config_path.clone(), responses),
        services: Services::new(updates),
        units: Units::new(unit_responses),
        audio: None,
        ipc: None,
        needs: Vec::new(),
        waiting: VecDeque::new(),
        windows: Vec::new(),
        next_id: 0,
        ticking: false,
        config_path: config_path.clone(),
    };
    receive(&handle, receiver, App::respond)?;
    receive(&handle, update_receiver, App::updated)?;
    receive(&handle, unit_receiver, App::units_answered)?;
    app.connect_ipc();
    let _watcher = config_path.and_then(|path| watch_config(&handle, path));
    match start {
        Some(Start::Applet(applet)) => app.open_applet(applet, None),
        Some(Start::Trash) => app.open(Box::new(TrashBin::default()), None),
        Some(Start::NewShortcut) => app.open(Box::new(ShortcutDialog::default()), None),
        Some(Start::Shortcut(path)) => app.open(Box::new(ShortcutDialog::edit(path)), None),
        Some(Start::DesktopIcons) => {
            let view = DesktopIcons::new(&Cx::new(&app.config, &app.data, &app.texts));
            app.open(Box::new(view), None);
        }
        Some(Start::EmptyTrash) => {
            let view = Confirm::empty(&Cx::new(&app.config, &app.data, &app.texts));
            app.open(Box::new(view), None);
        }
        None => {
            let panel = Panel::new(classic, &app.texts);
            app.open(Box::new(panel), None);
        }
    }
    if let Some(reason) = broken {
        let text = app.texts.with("dialog.broken_config", &reason);
        let parent = app.windows.last().map(|open| open.id);
        app.open_message(text, parent);
    }
    event_loop
        .run(None, &mut app, App::draw)
        .context("se cortó la conexión con el compositor")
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

fn watch_config(handle: &LoopHandle<'static, App>, path: PathBuf) -> Option<Watcher> {
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch(&path, &wlwm_theme::folders(), move || {
        // Solo falla si el programa ya está cerrando.
        let _ = sender.send(());
    })
    .inspect_err(|error| warn!(%error, "no se van a ver los cambios de otros programas"))
    .ok()?;
    receive(handle, receiver, move |app, ()| match Config::load(&path) {
        Ok(config) => app.reloaded(config),
        Err(error) => error!(%error, "configuración inválida; sigue la anterior"),
    })
    .ok()?;
    Some(watcher)
}

/// Lo que se probó, como se escribe en la configuración.
fn saved(output: OutputSettings) -> wlwm_config::Output {
    wlwm_config::Output {
        name: output.name,
        enabled: output.enabled,
        mode: output.mode.and_then(|mode| mode.parse().ok()),
        scale: output.scale,
        rotation: output.rotation,
        position: output.position,
    }
}

/// Una ventana entera: fondo, controles y lo desplegado.
pub fn compose(
    view: &mut dyn View,
    toolkit: &mut Toolkit,
    size: (f32, f32),
    cx: &Cx,
    ui: &mut Ui,
) -> Element {
    let controls = frame::build(view, ui, size, cx);
    toolkit.set(controls, size);
    Node::stack(toolkit.draw(ui))
}

impl App {
    fn connect_ipc(&mut self) {
        let connected = wlwm_ipc::Client::connect().and_then(|mut client| {
            client.send(&IpcRequest::Subscribe)?;
            Ok((client.try_clone()?, client))
        });
        let (reader, client) = match connected {
            Ok(both) => both,
            Err(error) => return warn!(%error, "no se va a poder cambiar la pantalla"),
        };
        let (sender, receiver) = channel::channel();
        if let Err(error) = receive(&self.handle, receiver, App::told) {
            return warn!(%error, "no se pudo escuchar al compositor");
        }
        std::thread::spawn(move || {
            if let Err(error) = reader.listen(|event| sender.send(event).is_ok()) {
                warn!(%error, "se cortó la conexión con wlwm");
            }
        });
        self.ipc = Some(client);
    }

    fn told(&mut self, event: IpcEvent) {
        match event {
            IpcEvent::Outputs(outputs) => self.data.outputs = Found::Ready(outputs),
            IpcEvent::Render(render) => self.data.render = Found::Ready(render),
            IpcEvent::Relay(Relay::Tray(icons)) => self.data.tray = Found::Ready(icons),
            IpcEvent::Error(reason) => {
                warn!(reason, "wlwm rechazó un pedido");
                return;
            }
            _ => return,
        }
        self.data_changed();
    }

    fn tell(&mut self, request: &IpcRequest) {
        if let Some(ipc) = &mut self.ipc
            && let Err(error) = ipc.send(request)
        {
            warn!(%error, "wlwm no recibió el pedido");
            self.ipc = None;
        }
    }

    /// Arranca lo que hace falta para una ventana, una sola vez cada cosa.
    fn need(&mut self, needs: &[Need]) {
        for need in needs {
            if self.needs.contains(need) {
                continue;
            }
            self.needs.push(*need);
            self.start(*need);
        }
    }

    fn start(&mut self, need: Need) {
        let data = &mut self.data;
        match need {
            Need::Audio => {
                data.audio = Found::Waiting;
                let (sender, receiver) = channel::channel();
                let received = receive(&self.handle, receiver, |app, audio| {
                    app.data.audio = Found::from_option(audio);
                    app.data_changed();
                });
                if received.is_ok() {
                    self.audio = Some(audio::start(move |state| sender.send(state).is_ok()));
                }
            }
            Need::Network => {
                data.network = Found::Waiting;
                self.services.ask(services::Request::Start(need));
                self.services
                    .ask(services::Request::Network(network::Request::Scan));
            }
            Need::Battery => {
                data.battery = Found::Waiting;
                self.services.ask(services::Request::Start(need));
            }
            Need::Clock => {
                data.clock = Found::Waiting;
                self.services.ask(services::Request::Start(need));
            }
            Need::Account => {
                data.account = Found::Waiting;
                self.services.ask(services::Request::Start(need));
            }
            Need::Outputs => {
                data.outputs = Found::Waiting;
                self.tell(&IpcRequest::Outputs);
            }
            Need::Render => {
                data.render = Found::Waiting;
                self.tell(&IpcRequest::Render);
            }
            Need::Tray => {
                data.tray = Found::Waiting;
                self.tell(&IpcRequest::Relay(Relay::AskTray));
            }
            Need::Skins => self
                .worker
                .ask(worker::Request::Skins(Look::from(&self.config.appearance))),
            Need::Programs => self.worker.ask(worker::Request::Programs),
            Need::Inventory => self.worker.ask(worker::Request::Inventory),
            Need::Catalog => self.worker.ask(worker::Request::Catalog),
            Need::Wallpapers => self.worker.ask(worker::Request::Wallpapers),
            Need::Layouts => self.worker.ask(worker::Request::Layouts),
            Need::Machine => self.worker.ask(worker::Request::Machine),
            Need::Zones => self.worker.ask(worker::Request::Zones),
            Need::Startup => self.worker.ask(worker::Request::Startup),
            Need::Trash => self.worker.ask(worker::Request::Trash(None)),
            Need::Units => {
                for scope in Scope::ALL {
                    self.ask_units(units::Request::List(scope));
                }
            }
        }
        let timer = Timer::from_duration(PATIENCE);
        let waiting = self.handle.insert_source(timer, |_, _, app| {
            app.give_up();
            TimeoutAction::Drop
        });
        if let Err(error) = waiting {
            warn!(%error, "no se pudo programar una espera");
        }
    }

    /// Lo que no contestó hasta ahora, no está.
    fn give_up(&mut self) {
        fn check<T>(found: &mut Found<T>) -> bool {
            let late = matches!(found, Found::Waiting);
            if late {
                *found = Found::Missing;
            }
            late
        }
        let data = &mut self.data;
        let late = [
            check(&mut data.audio),
            check(&mut data.network),
            check(&mut data.battery),
            check(&mut data.clock),
            check(&mut data.account),
            check(&mut data.outputs),
            check(&mut data.render),
            check(&mut data.tray),
        ];
        if late.contains(&true) {
            self.data_changed();
        }
    }

    fn reloaded(&mut self, config: Config) {
        if self.needs.contains(&Need::Skins) {
            self.worker
                .ask(worker::Request::Skins(Look::from(&config.appearance)));
        }
        self.saved.clone_from(&config);
        self.config = config;
        self.data_changed();
    }

    fn respond(&mut self, response: Response) {
        let data = &mut self.data;
        match response {
            Response::Saved(Ok(())) => {
                self.saved.clone_from(&self.config);
                return;
            }
            Response::Saved(Err(reason)) => {
                self.config.clone_from(&self.saved);
                let text = self.texts.with("dialog.not_saved", &reason);
                self.open_message(text, None);
            }
            Response::Icon(wanted, image) => {
                self.icons.arrived(wanted, image);
                self.redraw();
                return;
            }
            Response::Preview(preview, image) => data.preview = Some((preview, image)),
            Response::Skins(skins) => data.skins = Found::Ready(skins),
            Response::Themes(themes) => data.themes = Found::Ready(themes),
            Response::Samples(names, images) => data.samples = Some((names, images)),
            Response::Fetched(id, result) => {
                data.fetching.retain(|other| *other != id);
                if let Err(reason) = result {
                    let name = data.skin_name(&id).to_owned();
                    let text = self.texts.with("look.not_fetched", &name) + " " + &reason;
                    self.open_message(text, None);
                }
            }
            Response::Programs(programs) => data.programs = Found::Ready(programs),
            Response::Inventory(inventory) => {
                data.inventory = Found::Ready(Arc::new(inventory));
                if data.work == Work::Reading && !self.needs.contains(&Need::Catalog) {
                    data.work = Work::Idle;
                }
            }
            Response::Catalog(catalog) => {
                data.catalog = Found::from_option(catalog.map(Arc::new));
                if data.work == Work::Reading {
                    data.work = Work::Idle;
                }
            }
            Response::Refreshed(result) => {
                data.refresh = result.map_or_else(Refresh::Failed, |_| Refresh::Idle);
            }
            Response::Planned(removing, result) => {
                data.work = Work::Idle;
                let applet = Some(if removing {
                    Applet::Programs
                } else {
                    Applet::Packages
                });
                let parent = self.windows.iter().find(|open| open.view.applet() == applet);
                // Si se cerró el applet, ya no interesa.
                if let Some(parent) = parent.map(|open| open.id) {
                    match result {
                        // Si nada depende de lo elegido, se quita sin preguntar.
                        Ok(plan) if removing && plan.gone.is_empty() => {
                            self.perform(parent, Action::Ask(worker::Request::Change(plan)));
                        }
                        Ok(plan) if removing => {
                            self.open(Box::new(RemovalWarning::new(*plan)), Some(parent));
                        }
                        Ok(plan) => self.open(Box::new(ConfirmChange::new(*plan)), Some(parent)),
                        Err(problem) => {
                            let text = explain(&problem, &self.texts);
                            self.open_message(text, Some(parent));
                        }
                    }
                }
            }
            Response::Progress(now) => {
                if let Work::Changing(_, progress) = &mut data.work {
                    *progress = now;
                }
            }
            Response::Changed(result) => {
                data.work = Work::Idle;
                if let Err(problem) = &result {
                    let text = explain(problem, &self.texts);
                    self.open_message(text, None);
                }
                // También si falló: pudo haber cambiado una parte.
                if result != Ok(false) {
                    self.data.work = Work::Reading;
                    self.worker.ask(worker::Request::Programs);
                    for (need, request) in [
                        (Need::Inventory, worker::Request::Inventory),
                        (Need::Catalog, worker::Request::Catalog),
                    ] {
                        if self.needs.contains(&need) {
                            self.worker.ask(request);
                        }
                    }
                }
                self.finished();
            }
            Response::Wallpapers(paths) => data.wallpapers = Found::Ready(paths),
            Response::Layouts(layouts) => data.layouts = Found::Ready(layouts),
            Response::Machine(machine) => data.machine = Found::Ready(machine),
            Response::Startup(items) => data.startup = Found::Ready(items),
            Response::Trash(items, error) => {
                data.trash = Found::Ready(items);
                if let Some(reason) = error {
                    let text = self.texts.with("dialog.failed", &reason);
                    self.open_message(text, None);
                }
            }
            Response::Zones(zones) => data.zones = Found::Ready(zones),
            Response::Finished => return self.finished(),
            Response::ReadShortcut(result) => data.read_shortcut = Some(result),
            Response::Shortcut(result) => data.shortcut = Some(result),
            Response::Folder(folder) => data.folder = Found::Ready(folder),
            Response::Failed(reason) => {
                let text = self.texts.with("dialog.failed", &reason);
                self.open_message(text, None);
            }
            Response::NotOpened(name) => {
                let text = self.texts.with("dialog.not_opened", &name);
                self.open_message(text, None);
            }
        }
        self.data_changed();
    }

    fn updated(&mut self, update: Update) {
        let data = &mut self.data;
        match update {
            Update::Network(network) => data.network = Found::from_option(network),
            Update::Battery(battery) => data.battery = Found::from_option(battery),
            Update::Clock(clock) => data.clock = Found::from_option(clock),
            Update::Account(account) => data.account = Found::from_option(account),
            Update::Done => return self.finished(),
            // Sin ventanas ya no hay a quién pedirle otra clave.
            Update::NetworkFailed(_) if self.windows.is_empty() => {}
            Update::NetworkFailed(failure) => self.network_failed(&failure),
            Update::Failed(reason) => {
                let text = self.texts.with("dialog.failed", &reason);
                self.open_message(text, None);
            }
        }
        self.data_changed();
    }

    fn ask_units(&mut self, request: units::Request) {
        if self.data.units.asked(&request) {
            self.unfinished += usize::from(request.is_change());
            self.units.ask(request);
            // El candado y lo que está en marcha se ven en todas sus ventanas.
            self.redraw();
        }
    }

    fn units_answered(&mut self, response: units::Response) {
        let state = &mut self.data.units;
        let (list, problem) = match response {
            units::Response::Listed(scope, result) => (state.listed(scope, result).then_some(scope), None),
            units::Response::Unlocked(result) => {
                state.unlocking = false;
                state.unlocked = matches!(result, Ok(true));
                self.finished();
                // Se cerró la ventana mientras se escribía la contraseña.
                self.lock_units();
                (None, result.err())
            }
            units::Response::Changed(scope, result) => {
                state.busy = None;
                self.finished();
                (Some(scope), result.err())
            }
            units::Response::Saved(scope, name, result) => {
                state.saved = Some((name, result.is_ok()));
                self.finished();
                (Some(scope), result.err())
            }
            units::Response::Locked => {
                state.unlocked = false;
                (None, None)
            }
            units::Response::Read(path, text) => {
                state.text = Some((path, text));
                (None, None)
            }
            units::Response::Checked(name, found) => {
                state.checked = Some((name, found));
                (None, None)
            }
            units::Response::Log(name, lines) => {
                state.log = Some((name, lines));
                (None, None)
            }
        };
        if let Some(scope) = list {
            self.ask_units(units::Request::List(scope));
        }
        if let Some(problem) = problem {
            let text = explain(&problem, &self.texts);
            self.open_message(text, None);
        }
        self.data_changed();
    }

    /// El permiso para cambiar las unidades del sistema dura lo que su ventana.
    fn lock_units(&mut self) {
        let open = self
            .windows
            .iter()
            .any(|open| open.view.applet() == Some(Applet::Services));
        if self.data.units.unlocked && !open {
            self.ask_units(units::Request::Lock);
        }
    }

    fn network_failed(&mut self, failure: &network::Failure) {
        let (id, needs) = match failure {
            network::Failure::NeedsPassword(id) => (id, true),
            network::Failure::Rejected(id) => (id, false),
        };
        let parent = self
            .windows
            .iter()
            .find(|open| open.view.applet() == Some(Applet::Network));
        // Ya se cerró el applet: no hay a quién preguntarle.
        let Some(parent) = parent.map(|open| open.id) else {
            return;
        };
        let wifi = self
            .data
            .network
            .ready()
            .and_then(|network| network.wifi.as_ref());
        let Some(point) = wifi.and_then(|wifi| wifi.points.iter().find(|point| point.id == *id)) else {
            return;
        };
        let password = crate::dialogs::Password {
            network: id.clone(),
            name: point.name.clone(),
            text: String::new(),
            failed: !needs,
        };
        if needs || point.security == network::Security::Password {
            self.open(Box::new(password), Some(parent));
        } else {
            let text = self.texts.get("network.rejected").to_owned();
            self.open_message(text, Some(parent));
        }
    }

    fn redraw(&mut self) {
        for open in &mut self.windows {
            open.dirty = true;
        }
    }

    /// Le avisa a todas las ventanas que hay algo nuevo.
    fn data_changed(&mut self) {
        let ids: Vec<u32> = self.windows.iter().map(|open| open.id).collect();
        for id in ids {
            self.with_view(id, |view, cx| view.changed(cx));
        }
    }

    /// Llama a una ventana y hace lo que pida.
    fn with_view(&mut self, id: u32, call: impl FnOnce(&mut dyn View, &mut Cx)) {
        let Some(open) = self.windows.iter_mut().find(|open| open.id == id) else {
            return;
        };
        open.dirty = true;
        let mut cx = Cx::new(&self.config, &self.data, &self.texts);
        call(open.view.as_mut(), &mut cx);
        for action in cx.actions {
            self.perform(id, action);
        }
    }

    fn perform(&mut self, id: u32, action: Action) {
        match action {
            Action::Close => self.close(id),
            Action::Open(applet) => self.open_applet(applet, Some(id)),
            Action::Show(view) => self.open(view, Some(id)),
            Action::Answer(answer) => self.answer(id, &answer),
            Action::Configure(config) => self.configure(*config),
            Action::Ask(request) => {
                if let worker::Request::FetchIcons(id, _) = &request {
                    if self.data.fetching.contains(id) {
                        return;
                    }
                    self.data.fetching.push(id.clone());
                }
                if let worker::Request::Shortcut(_) = &request {
                    self.data.shortcut = None;
                }
                match &request {
                    worker::Request::PlanRemoval(..) | worker::Request::PlanChange(..) => {
                        if self.data.work != Work::Idle {
                            return;
                        }
                        self.data.work = Work::Checking;
                    }
                    worker::Request::Change(plan) => {
                        if self.data.work != Work::Idle {
                            return;
                        }
                        self.data.work = Work::Changing(!plan.remove.is_empty(), Progress::default());
                        // Aunque se cierren las ventanas, se espera para contar si falló.
                        self.unfinished += 1;
                    }
                    worker::Request::Refresh(_) => {
                        if self.data.refresh == Refresh::Running {
                            return;
                        }
                        self.data.refresh = Refresh::Running;
                    }
                    _ => {}
                }
                self.worker.ask(request);
            }
            Action::Service(request) => {
                self.unfinished += usize::from(request.is_change());
                self.services.ask(request);
            }
            Action::Units(request) => self.ask_units(request),
            Action::Audio(command) => {
                if let Some(audio) = &self.audio {
                    // Solo falla si se cortó, y entonces el applet ya lo muestra.
                    let _ = audio.send(command);
                }
            }
            Action::Compositor(request) => {
                self.tell(&request);
                if let IpcRequest::TryOutputs(outputs) = request {
                    self.trial = outputs;
                    self.tell(&IpcRequest::Outputs);
                    self.open(Box::new(KeepScreens::new()), Some(id));
                }
            }
            Action::Launch(program) => self.with_token(Waiting::Launch(program)),
            Action::Typed(text) => self.with_token(Waiting::Typed(text)),
            Action::Focus(control) => {
                if let Some(open) = self.window(id) {
                    open.toolkit.focus_on(control);
                }
            }
            Action::Reveal(control, row) => {
                if let Some(open) = self.window(id) {
                    open.toolkit.reveal(control, row);
                }
            }
        }
    }

    fn window(&mut self, id: u32) -> Option<&mut Open> {
        self.windows.iter_mut().find(|open| open.id == id)
    }

    fn answer(&mut self, from: u32, answer: &Answer) {
        if let Answer::KeepScreens(keep) = answer {
            self.tell(&IpcRequest::EndTrial { keep: *keep });
            let outputs = std::mem::take(&mut self.trial).into_iter().map(saved).collect();
            if *keep {
                match self.config.with_outputs(outputs) {
                    Ok(config) => self.configure(config),
                    Err(error) => warn!(error, "no se guardaron los monitores"),
                }
            }
            self.tell(&IpcRequest::Outputs);
        }
        let parent = self.window(from).and_then(|open| open.parent);
        if let Some(parent) = parent {
            self.with_view(parent, |view, cx| view.answered(answer, cx));
        }
    }

    fn configure(&mut self, config: Config) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        self.worker.ask(worker::Request::Save {
            path,
            old: Box::new(self.config.clone()),
            new: Box::new(config.clone()),
        });
        let looks = Look::from(&config.appearance);
        if looks != Look::from(&self.config.appearance) && self.needs.contains(&Need::Skins) {
            self.worker.ask(worker::Request::Skins(looks));
        }
        self.config = config;
        self.data_changed();
    }

    fn open_message(&mut self, text: String, parent: Option<u32>) {
        let active = self.windows.iter().find(|open| open.active);
        let parent = parent.or(active.or(self.windows.last()).map(|open| open.id));
        let cx = Cx::new(&self.config, &self.data, &self.texts);
        let message = Message::error(&cx, text);
        self.open(message, parent);
    }

    fn open_applet(&mut self, applet: Applet, parent: Option<u32>) {
        let same = self
            .windows
            .iter()
            .find(|open| open.view.applet() == Some(applet));
        if let Some(open) = same {
            let id = open.id;
            return self.with_token(Waiting::Raise(id));
        }
        let mut cx = Cx::new(&self.config, &self.data, &self.texts);
        let view = applet.open(&mut cx);
        let actions = cx.actions;
        self.open(view, parent);
        let id = self.next_id - 1;
        for action in actions {
            self.perform(id, action);
        }
    }

    fn open(&mut self, view: Box<dyn View>, parent: Option<u32>) {
        self.need(view.needs());
        let surface = self.compositor.create_surface(&self.qh);
        let content = Surface::new(surface.clone(), &self.ui, &self.qh);
        // El marco es el de la apariencia elegida.
        let window = self
            .shell
            .create_window(surface, WindowDecorations::RequestServer, &self.qh);
        let size = frame::size(view.as_ref());
        window.set_app_id("wlwm-control");
        window.set_title(view.title(&self.texts));
        if view.is_main() {
            window.set_min_size(Some(SMALLEST));
        } else if view.is_resizable() {
            // Sin máximo: se agranda y se maximiza.
            window.set_min_size(Some(size));
        } else {
            window.set_min_size(Some(size));
            window.set_max_size(Some(size));
        }
        let above = parent.and_then(|id| self.windows.iter().find(|open| open.id == id));
        window.set_parent(above.map(|open| &open.window));
        window.commit();
        let id = self.next_id;
        self.next_id += 1;
        self.windows.push(Open {
            id,
            content,
            window,
            view,
            toolkit: Toolkit::default(),
            parent,
            size,
            active: false,
            configured: false,
            dirty: true,
        });
        // Lo que necesitaba pudo haber llegado antes, por otra ventana.
        self.with_view(id, |view, cx| view.changed(cx));
    }

    /// Cierra una ventana y los cuadros que abrió. Los applets que se abrieron desde la principal
    /// siguen, como en Windows.
    fn close(&mut self, id: u32) {
        let from_main = self.window(id).is_some_and(|open| open.view.is_main());
        let children: Vec<u32> = self
            .windows
            .iter()
            .filter(|open| {
                let stays = open.view.outlives_parent() || (from_main && open.view.applet().is_some());
                open.parent == Some(id) && !stays
            })
            .map(|open| open.id)
            .collect();
        for child in children {
            self.close(child);
        }
        // Los que siguen pasan a la ventana que había abierto a esta: si no, podían quedar detrás.
        let above = self.window(id).and_then(|open| open.parent);
        let window = above
            .and_then(|above| self.window(above))
            .map(|open| open.window.clone());
        for open in &mut self.windows {
            if open.parent == Some(id) {
                open.parent = above;
                open.window.set_parent(window.as_ref());
            }
        }
        self.windows.retain(|open| open.id != id);
        self.lock_units();
        if self.windows.is_empty() {
            self.unfinished += 1;
            self.worker.ask(worker::Request::Finish);
        }
    }

    fn finished(&mut self) {
        self.unfinished = self.unfinished.saturating_sub(1);
        if self.unfinished == 0 && self.windows.is_empty() {
            self.signal.stop();
        }
    }

    /// Consigue el permiso para que lo que se abre pase al frente, y después lo abre.
    fn with_token(&mut self, waiting: Waiting) {
        let surface = self
            .windows
            .iter()
            .find(|open| open.active)
            .map(|open| open.window.wl_surface().clone());
        let seat = self.seat.clone();
        let Some(activation) = &self.activation else {
            return self.permitted(waiting, None);
        };
        activation.request_token(
            &self.qh,
            RequestData {
                app_id: None,
                seat_and_serial: seat.map(|seat| (seat, self.serial)),
                surface,
                udata: (),
            },
        );
        self.waiting.push_back(waiting);
    }

    fn permitted(&mut self, waiting: Waiting, token: Option<String>) {
        let how = |token| How {
            terminal: self.config.programs.terminal.clone(),
            token,
            ..How::default()
        };
        match waiting {
            Waiting::Launch(id) => self.worker.ask(worker::Request::Open(id, how(token))),
            Waiting::Typed(text) => self.worker.ask(worker::Request::Typed(text, how(token))),
            Waiting::Raise(id) => {
                let found = self.windows.iter().find(|open| open.id == id);
                if let (Some(activation), Some(open), Some(token)) = (&self.activation, found, token) {
                    activation.activate::<Self>(open.window.wl_surface(), token);
                }
            }
        }
    }

    fn draw(&mut self) {
        for open in &mut self.windows {
            if !open.dirty || !open.configured || !open.content.ready() {
                continue;
            }
            open.dirty = false;
            let size = (open.size.0 as f32, open.size.1 as f32);
            open.window.set_title(open.view.title(&self.texts));
            let cx = Cx::new(&self.config, &self.data, &self.texts);
            let mut ui = Ui::new(&mut self.fonts, &mut self.icons, open.content.scale());
            open.toolkit.double_click = Duration::from_millis(self.config.mouse.double_click.into());
            let root = compose(open.view.as_mut(), &mut open.toolkit, size, &cx, &mut ui);
            let scene = Scene::new(root, size, &mut self.fonts, None);
            if let Err(error) = open.content.show(scene, &mut self.fonts, &self.shm, &self.qh) {
                warn!(%error, "no se pudo mostrar una ventana");
            }
        }
        for wanted in self.icons.take_asked() {
            self.worker.ask(worker::Request::Icon(wanted));
        }
        self.keep_ticking();
    }

    /// Mientras alguna ventana lo pida, le avisa cada tanto. Si no, no hay ningún reloj andando.
    fn keep_ticking(&mut self) {
        let wakes = |app: &Self| app.windows.iter().filter_map(|open| open.view.wakes()).min();
        if self.ticking {
            return;
        }
        let Some(every) = wakes(self) else {
            return;
        };
        let timer = Timer::from_duration(every);
        let added = self.handle.insert_source(timer, move |_, _, app| {
            let ids: Vec<u32> = app
                .windows
                .iter()
                .filter(|open| open.view.wakes().is_some())
                .map(|open| open.id)
                .collect();
            for id in ids {
                app.with_view(id, |view, cx| view.tick(cx));
            }
            app.ticking = wakes(app).is_some();
            wakes(app).map_or(TimeoutAction::Drop, TimeoutAction::ToDuration)
        });
        self.ticking = added
            .inspect_err(|error| warn!(%error, "no se pudo programar un aviso"))
            .is_ok();
    }

    fn find(&mut self, surface: &WlSurface) -> Option<&mut Open> {
        self.windows
            .iter_mut()
            .find(|open| open.content.wl_surface() == surface)
    }

    /// Lo que hizo el usuario en una ventana: primero el marco, y lo demás es de su contenido.
    fn events(&mut self, id: u32, events: Vec<Event>) {
        for (control, value) in events {
            let Some(open) = self.window(id) else {
                return;
            };
            open.dirty = true;
            self.with_view(id, |view, cx| view.event(control, value, cx));
        }
    }

    fn cancel(&mut self, id: u32) {
        self.with_view(id, |view, cx| view.event("cancel".into(), Value::Press, cx));
    }

    fn set_shape(&mut self, shape: Shape) {
        if self.shape != Some(shape)
            && let Some((_, Some(device))) = &self.pointer
        {
            device.set_shape(self.enter_serial, shape);
            self.shape = Some(shape);
        }
    }

    fn key(&mut self, event: &KeyEvent) {
        let modifiers = self.modifiers;
        let Some(open) = self.windows.iter_mut().find(|open| open.active) else {
            return;
        };
        let id = open.id;
        open.dirty = true;
        let text = event
            .utf8
            .as_deref()
            .filter(|text| !text.chars().any(char::is_control));
        let events = open.toolkit.key(event.keysym, text, modifiers);
        self.events(id, events);
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window) {
        let Some(open) = self.windows.iter().find(|open| open.window == *window) else {
            return;
        };
        let (id, main) = (open.id, open.view.is_main());
        if main {
            self.close(id);
        } else {
            self.cancel(id);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let Some(open) = self.windows.iter_mut().find(|open| open.window == *window) else {
            return;
        };
        let own = frame::size(open.view.as_ref());
        let (width, height) = configure.new_size;
        let size = if open.view.is_main() || open.view.is_resizable() {
            (
                width.map_or(own.0, |width| width.get()),
                height.map_or(own.1, |height| height.get()),
            )
        } else {
            own
        };
        open.active = configure.is_activated();
        open.toolkit.set_active(open.active);
        open.size = size;
        open.content.resize(size);
        window.set_window_geometry(0, 0, size.0, size.1);
        open.configured = true;
        open.dirty = true;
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
        if let Some(open) = self.find(surface) {
            open.content.set_integer_scale(scale);
            open.dirty = true;
        }
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some(open) = self.find(surface) {
            open.content.frame_done();
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl ScaleHandler for App {
    fn scale_changed(&mut self, surface: &WlSurface, scale: f64) {
        if let Some(open) = self.find(surface) {
            open.content.set_scale(scale);
            open.dirty = true;
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed();
    }
}

impl App {
    fn outputs_changed(&mut self) {
        if self.needs.contains(&Need::Outputs) {
            self.tell(&IpcRequest::Outputs);
        }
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
        self.seat = Some(seat.clone());
        match capability {
            Capability::Pointer if self.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                    let shapes = self.cursor_shapes.as_ref();
                    let shape = shapes.map(|shapes| shapes.get_shape_device(&pointer, qh));
                    self.pointer = Some((pointer, shape));
                }
            }
            Capability::Keyboard if self.keyboard.is_none() => {
                let handle = self.handle.clone();
                self.keyboard = self
                    .seats
                    .get_keyboard_with_repeat(
                        qh,
                        &seat,
                        None,
                        handle,
                        Box::new(|app: &mut Self, _: &WlKeyboard, event| app.repeated(&event)),
                    )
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
            if let PointerEventKind::Enter { serial } = event.kind {
                self.enter_serial = serial;
                self.shape = None;
            }
            if let PointerEventKind::Press { serial, .. } = event.kind {
                self.serial = serial;
            }
            let mut fonts = &mut self.fonts;
            let Some(open) = self
                .windows
                .iter_mut()
                .find(|open| *open.content.wl_surface() == event.surface)
            else {
                continue;
            };
            let id = open.id;
            open.dirty = true;
            let at = (event.position.0 as f32, event.position.1 as f32);
            let mut shape = None;
            let events = match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    shape = Some(Shape::Default);
                    open.toolkit.motion(Some(at))
                }
                PointerEventKind::Leave { .. } => open.toolkit.motion(None),
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => open.toolkit.pressed(fonts),
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => open.toolkit.released(),
                PointerEventKind::Axis { vertical, .. } => {
                    // Un paso de la rueda son 120; un touchpad manda píxeles.
                    let steps = if vertical.value120 == 0 {
                        vertical.absolute as f32 / 15.0
                    } else {
                        vertical.value120 as f32 / 120.0
                    };
                    open.toolkit.wheel(steps)
                }
                _ => Vec::new(),
            };
            let _ = &mut fonts;
            if let Some(shape) = shape {
                self.set_shape(shape);
            }
            self.events(id, events);
        }
    }
}

impl App {
    fn repeated(&mut self, event: &KeyEvent) {
        // Mantener apretado Intro no aprieta el mismo botón muchas veces.
        if !matches!(event.keysym, Keysym::Return | Keysym::KP_Enter | Keysym::space) {
            self.key(event);
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.serial = serial;
        self.key(&event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.repeated(&event);
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: keyboard::Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = Modifiers {
            ctrl: modifiers.ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
        };
    }
}

impl ActivationHandler for App {
    type RequestUdata = ();

    fn new_token(&mut self, token: String, _: &RequestData<()>) {
        // Los permisos llegan en el orden en que se piden.
        if let Some(waiting) = self.waiting.pop_front() {
            self.permitted(waiting, Some(token));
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
