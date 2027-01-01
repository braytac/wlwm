//! Estado de la barra y sus paneles, y qué hace cada pedido.

mod energy;
mod floating;
mod handlers;
mod hover;
mod leave;
mod panels;
mod system;
mod tray;

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    time::Duration,
};

use anyhow::Context;
use jiff::{Timestamp, ZonedDateTime};
use smithay_client_toolkit::{
    activation::{ActivationState, RequestData},
    compositor::CompositorState,
    output::OutputState,
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            channel::{self, Channel},
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
        client::{Connection, QueueHandle, globals::registry_queue_init, protocol::wl_output::WlOutput},
    },
    registry::RegistryState,
    seat::{SeatState, pointer::cursor_shape::CursorShapeManager},
    shell::wlr_layer::LayerShell,
    shm::Shm,
};
use tracing::{error, info, warn};
use wlwm_config::{Config, Monitors, ProgramList, Watcher};
use wlwm_ipc::{Command, Event, Request as IpcRequest};
use wlwm_protocols::preview::client::wlwm_preview_manager_v1::WlwmPreviewManagerV1;
use wlwm_theme::{Alignment, Look, Mode, Skin};
use wlwm_ui::{Fonts, Globals};
use wlwm_xdg::{dirs::Dirs, launch::How, matching};

use self::{
    energy::{Energy, IdleData},
    handlers::{Input, Previews},
    hover::Hovering,
    leave::Leaving,
    panels::{Bar, Content, Popup},
    system::Waiting,
    tray::TrayMenu,
};
use crate::{
    audio,
    bus::{self, Bus, power::Power},
    catalog::Catalog,
    flyout::Kind,
    gtk,
    i18n::Texts,
    images::{Images, Symbol},
    menu::{Icon, Item, Menu},
    recent::Recent,
    run::Run,
    start::{self, Outcome, StartMenuLayout, StartMsg},
    store::{self, Store, TileSize},
    system::{Keyboard, System},
    tasks::{self, Click, Task, Window},
    toplevels::Toplevels,
    view::{CONTROL_PANEL, Ctx, Msg, User},
    worker::{self, Request, Response, Start, Worker},
};

/// El historial del portapapeles (CopyQ) queda a la vista desde el primer inicio.
const CLIPBOARD: &str = "CopyQ_copyq";

/// Lo que devuelve `Icons::stamp`.
type ThemeStamp = Vec<(PathBuf, Option<std::time::SystemTime>)>;

/// Al instalar un paquete llegan muchos cambios juntos.
const QUIET: Duration = Duration::from_millis(300);

/// Lo que se muestra, sin nada de Wayland.
struct Model {
    skin: Skin,
    texts: Texts,
    catalog: Catalog,
    store: Store,
    images: Images,
    user: User,
    recent: Vec<Recent>,
    programs: ProgramList,
    show_recent: bool,
    system: System,
}

impl Model {
    fn ctx(&mut self) -> Ctx<'_> {
        Ctx {
            skin: &self.skin,
            texts: &self.texts,
            catalog: &self.catalog,
            store: &self.store,
            images: &mut self.images,
            user: &self.user,
            recent: &self.recent,
            programs: self.programs,
            show_recent: self.show_recent,
            system: &self.system,
            now: Timestamp::now().as_second(),
            pointer: None,
        }
    }
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    ui: Globals,
    cursor_shapes: Option<CursorShapeManager>,
    activation: Option<ActivationState>,
    /// A la espera de su permiso.
    waiting: VecDeque<Waiting>,
    previews: Option<WlwmPreviewManagerV1>,
    qh: QueueHandle<Self>,
    handle: LoopHandle<'static, Self>,
    input: Input,

    config: Config,
    model: Model,
    fonts: Fonts,
    worker: Worker,
    bus: Bus,
    audio: Sender<audio::Command>,
    ipc: Option<wlwm_ipc::Client>,
    energy: Energy,
    toplevels: Toplevels,

    /// Falta elegir qué se ancla la primera vez.
    suggest: bool,
    tasks: Vec<Task>,
    /// Orden de los programas abiertos sin anclar.
    order: Vec<String>,
    /// Ventana con el foco, para notar cuando cambia.
    active: Option<u32>,
    clock: (String, String),

    bars: Vec<Bar>,
    /// De atrás hacia adelante.
    popups: Vec<Popup>,
    /// Lo que se ve sin tomar el teclado: avisos, volumen y el ícono que se arrastra.
    floating: Vec<Popup>,
    /// Lo elegido con el teclado en un panel de los que están junto al reloj.
    focus: Option<Msg>,
    /// Menú abierto de otro programa.
    tray_menu: Option<TrayMenu>,
    /// Avisos propios que se mostraron.
    warnings: u32,
    start: Box<dyn StartMenuLayout>,
    /// Hilo que cambia el aspecto de los programas GTK.
    gtk: Option<Sender<gtk::Request>>,
    hovering: Hovering,
    leaving: Leaving,
    dirs: Dirs,
    /// Temas de íconos en uso, para no recargar cuando se instala otro.
    theme_stamp: ThemeStamp,
}

pub fn run(config_path: Option<PathBuf>) -> anyhow::Result<()> {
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

    let mut bad_config = None;
    let config = config_path.as_deref().map_or_else(Config::default, |path| {
        Config::load(path).unwrap_or_else(|error| {
            error!(%error, "configuración inválida; se usan los valores por defecto");
            bad_config = Some(error.to_string());
            Config::default()
        })
    });
    let mut bad_skin = None;
    let (skin, start) = match load_skin(&config) {
        Ok(loaded) => loaded,
        Err(error) => {
            bad_skin = Some(error);
            let skin = Skin::builtin(Look::from(&config.appearance));
            let start = start::layout(&skin.start_menu).map_err(anyhow::Error::msg)?;
            (skin, start)
        }
    };

    let dirs = Dirs::from_env();
    let (setup_dirs, setup_path) = (dirs.clone(), config_path.clone());
    let user = User::from_env(&dirs);
    let store_path = store::default_path();
    let setup_log = store_path
        .as_deref()
        .map(|store| store.with_file_name("setup.log"));
    let (store, suggest) = load_store(store_path.as_deref());
    let recent = wlwm_xdg::recent::file(&dirs);
    let icon_themes = dirs.data.first().map(|data| data.join("icons"));
    let folders: Vec<PathBuf> = dirs.data.iter().map(|data| data.join("applications")).collect();
    let (responses, receiver) = channel::channel();
    let (bus_updates, bus_receiver) = channel::channel();
    let (audio_updates, audio_receiver) = channel::channel();
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).context("falta wl_compositor")?,
        layer_shell: LayerShell::bind(&globals, &qh).context("el compositor no soporta wlr-layer-shell")?,
        shm: Shm::bind(&globals, &qh).context("falta wl_shm")?,
        ui: Globals::bind(&globals, &qh),
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        activation: ActivationState::bind(&globals, &qh).ok(),
        waiting: VecDeque::new(),
        // Sin miniaturas queda el título de cada ventana.
        previews: globals.bind(&qh, 1..=1, Previews).ok(),
        toplevels: Toplevels::bind::<App>(&globals, &qh),
        energy: Energy::new(globals.bind(&qh, 1..=1, IdleData(None)).ok()),
        qh,
        handle: handle.clone(),
        input: Input::default(),
        fonts: Fonts::new(&skin.fonts),
        model: Model {
            skin,
            texts: Texts::from_env(config.clock),
            catalog: Catalog::default(),
            store,
            images: Images::default(),
            user,
            recent: Vec::new(),
            programs: config.start_menu.programs,
            show_recent: config.start_menu.recent,
            system: System {
                power: vec![Power::SignOut],
                ..System::default()
            },
        },
        config,
        gtk: store_path
            .as_deref()
            .map(|path| gtk::start(dirs.clone(), gtk::backup_path(path))),
        theme_stamp: Vec::new(),
        dirs: dirs.clone(),
        worker: worker::start(dirs, store_path, responses),
        bus: bus::start(bus_updates),
        audio: audio::start(move |state| audio_updates.send(state).is_ok()),
        ipc: None,
        suggest,
        tasks: Vec::new(),
        order: Vec::new(),
        active: None,
        clock: Default::default(),
        bars: Vec::new(),
        popups: Vec::new(),
        floating: Vec::new(),
        focus: None,
        tray_menu: None,
        warnings: 0,
        start,
        hovering: Hovering::default(),
        leaving: Leaving::default(),
    };
    receive(&handle, receiver, |app, response| app.respond(response))?;
    receive(&handle, bus_receiver, App::system_changed)?;
    receive(&handle, audio_receiver, App::audio_changed)?;
    app.theme_stamp = app.theme_stamp();
    app.connect_ipc();
    app.start_clock();
    app.watch_idle();
    app.take_buttons();
    let _config_watcher = config_path.and_then(|path| watch_config(&handle, path));
    let _apps_watcher = watch_apps(&handle, &folders);
    let _icons_watcher = icon_themes.and_then(|folder| watch_icons(&handle, &folder));
    let _recent_watcher = recent.and_then(|path| watch_recent(&handle, &path));
    app.dress_programs();
    app.scan();
    if let Some(path) = setup_path {
        let (sender, events) = channel::channel();
        receive(&handle, events, App::setup_event)?;
        let log = setup_log.unwrap_or_else(|| path.with_file_name("setup.log"));
        crate::setup::start(setup_dirs, path, log, move |event| {
            // Solo falla si el programa ya está cerrando.
            let _ = sender.send(event);
        });
    }
    app.warn_config(bad_config);
    app.warn_skin(bad_skin);
    event_loop
        .run(None, &mut app, App::draw)
        .context("se cortó la conexión con el compositor")
}

/// Lo guardado, y si es la primera vez que se usa.
fn load_store(path: Option<&Path>) -> (Store, bool) {
    let Some(path) = path else {
        return (Store::default(), true);
    };
    match store::load(path) {
        Ok(Some(store)) => (store, false),
        Ok(None) => (Store::default(), true),
        Err(error) => {
            // Se aparta para no pisar lo que se pueda recuperar.
            let aside = path.with_extension("toml.invalido");
            error!(%error, aside = %aside.display(), "no se pudieron leer los anclados; se empieza de nuevo");
            if let Err(error) = std::fs::rename(path, &aside) {
                warn!(%error, "no se pudo apartar el archivo");
            }
            (Store::default(), true)
        }
    }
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
    .inspect_err(|error| warn!(%error, "los cambios de configuración van a pedir un reinicio"))
    .ok()?;
    receive(handle, receiver, move |app, ()| match Config::load(&path) {
        Ok(config) => {
            app.warn_config(None);
            app.configure(config);
        }
        Err(error) => {
            error!(%error, "configuración inválida; sigue la anterior");
            app.warn_config(Some(error.to_string()));
        }
    })
    .ok()?;
    Some(watcher)
}

/// Agrega `folder` y sus subcarpetas, hasta `depth` niveles y sin seguir enlaces.
fn with_subfolders(folder: PathBuf, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    found.push(folder);
    if depth > 0 {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                with_subfolders(entry.path(), depth - 1, found);
            }
        }
    }
}

/// `folders` va de la del usuario a las del sistema.
fn watch_apps(handle: &LoopHandle<'static, App>, folders: &[PathBuf]) -> Option<Watcher> {
    // Sin la carpeta del usuario no se sabría cuándo aparece su primera aplicación.
    if let Some(folder) = folders.first()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        warn!(folder = %folder.display(), %error, "no se pudo crear");
    }
    let mut present = Vec::new();
    for folder in folders {
        with_subfolders(folder.clone(), 3, &mut present);
    }
    let present: Vec<&Path> = present.iter().map(PathBuf::as_path).collect();
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch_folders(&present, QUIET, move || {
        let _ = sender.send(());
    })
    .inspect_err(|error| warn!(%error, "las aplicaciones nuevas van a pedir un reinicio"))
    .ok()?;
    receive(handle, receiver, |app, ()| app.scan()).ok()?;
    Some(watcher)
}

/// El tema de íconos que faltaba puede aparecer con la sesión abierta: se activa solo.
fn watch_icons(handle: &LoopHandle<'static, App>, folder: &Path) -> Option<Watcher> {
    let created = std::fs::create_dir_all(folder);
    created
        .inspect_err(|error| warn!(folder = %folder.display(), %error, "no se pudo crear"))
        .ok()?;
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch_folders(&[folder], QUIET, move || {
        let _ = sender.send(());
    })
    .inspect_err(|error| warn!(%error, "los temas de íconos nuevos van a pedir un reinicio"))
    .ok()?;
    receive(handle, receiver, |app, ()| {
        // Un tema de otro aspecto no cambia nada de lo que se ve.
        let stamp = app.theme_stamp();
        if stamp != app.theme_stamp {
            app.theme_stamp = stamp;
            app.scan();
            app.dress_programs();
        }
    })
    .ok()?;
    Some(watcher)
}

/// Los programas anotan en este archivo lo que abren.
fn watch_recent(handle: &LoopHandle<'static, App>, path: &Path) -> Option<Watcher> {
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch_folders(&[path.parent()?], QUIET, move || {
        let _ = sender.send(());
    })
    .inspect_err(|error| warn!(%error, "lo recomendado no se va a actualizar"))
    .ok()?;
    receive(handle, receiver, |app, ()| app.read_recent()).ok()?;
    Some(watcher)
}

fn load_skin(config: &Config) -> Result<(Skin, Box<dyn StartMenuLayout>), String> {
    let mut skin = Skin::load(
        &config.appearance.skin,
        Look::from(&config.appearance),
        &wlwm_theme::folders(),
    )
    .inspect_err(|error| error!(%error, "no se pudo usar la skin; sigue la anterior"))
    .map_err(|error| error.to_string())?;
    skin.taskbar.alignment = match config.taskbar.alignment {
        wlwm_config::Alignment::Skin => skin.taskbar.alignment,
        wlwm_config::Alignment::Left => Alignment::Left,
        wlwm_config::Alignment::Center => Alignment::Center,
    };
    let start = start::layout(&skin.start_menu)
        .inspect_err(|error| error!(%error, "no se pudo usar la skin; sigue la anterior"))
        .map_err(|error| error.to_string())?;
    Ok((skin, start))
}

impl App {
    fn connect_ipc(&mut self) {
        let connected = wlwm_ipc::Client::connect().and_then(|mut client| {
            client.send(&IpcRequest::Subscribe)?;
            Ok((client.try_clone()?, client))
        });
        let (reader, client) = match connected {
            Ok(both) => both,
            Err(error) => return warn!(%error, "sin atajos: no se pudo hablar con wlwm"),
        };
        let (sender, receiver) = channel::channel();
        if let Err(error) = receive(&self.handle, receiver, App::command) {
            return warn!(%error, "sin atajos");
        }
        std::thread::spawn(move || {
            if let Err(error) = reader.listen(|event| sender.send(event).is_ok()) {
                warn!(%error, "se cortó la conexión con wlwm");
            }
        });
        self.ipc = Some(client);
    }

    fn tell(&mut self, request: &IpcRequest) {
        if let Some(ipc) = &mut self.ipc
            && let Err(error) = ipc.send(request)
        {
            warn!(%error, "wlwm no recibió el pedido");
            self.ipc = None;
        }
    }

    fn command(&mut self, event: Event) {
        let (command, output) = match event {
            Event::Shell { command, output } => (command, output),
            Event::ClickedOutside | Event::Locked(true) => return self.close_popups(),
            Event::Locked(false) | Event::LockAgain => return,
            Event::Keyboard { layouts, active } => {
                self.model.system.keyboard = Keyboard { layouts, active };
                return self.redraw_bars();
            }
            Event::Outputs(_) | Event::Render(_) => return,
            Event::Relay(relay) => return self.relayed(relay),
            Event::NotOpened(name) => return self.warn_not_opened(&name),
            Event::FileFailed(name) => return self.warn_file_failed(&name),
            Event::Captured(path) => return self.worker.ask(Request::Captured(path)),
            Event::Error(error) => return warn!(error, "wlwm no entendió un pedido"),
        };
        let output = output
            .and_then(|name| self.output_named(&name))
            .filter(|output| self.bars.iter().any(|bar| bar.output == *output))
            .or_else(|| self.primary());
        let Some(output) = output else {
            return;
        };
        match command {
            Command::StartMenu => self.toggle_start(&output, false),
            Command::RunDialog => self.open_run(&output),
            Command::AdminMenu => self.open_admin_menu(&output),
            Command::TaskManager => self.open_task_manager(),
            Command::VolumeUp => self.step_volume(audio::STEP),
            Command::VolumeDown => self.step_volume(-audio::STEP),
            Command::Mute => self.toggle_mute(),
            Command::BrightnessUp => self.step_brightness(true),
            Command::BrightnessDown => self.step_brightness(false),
            Command::PowerButton => self.power_button(),
            Command::LidClosed => self.lid_closed(),
            Command::TaskbarItem(index) => {
                if let Some(task) = self.tasks.get(usize::from(index)).cloned() {
                    self.close_popups();
                    match task.click() {
                        // Repetir el atajo recorre las ventanas.
                        Click::Choose => {
                            if let Some(id) = task.next(true) {
                                self.activate(id);
                            }
                        }
                        click => self.click_task(&task, click),
                    }
                }
            }
        }
    }

    /// La hora cambia una vez por minuto; el resto del tiempo no hay nada que hacer.
    fn start_clock(&mut self) {
        let until_next = |app: &mut App| {
            let now = ZonedDateTime::now();
            let clock = app.model.texts.clock(&now);
            if app.clock != clock {
                app.clock = clock;
                app.redraw_bars();
            }
            let passed = Duration::new(now.second() as u64, now.subsec_nanosecond() as u32);
            Duration::from_secs(60).saturating_sub(passed) + Duration::from_millis(5)
        };
        let timer = Timer::from_duration(until_next(self));
        let added = self
            .handle
            .insert_source(timer, move |_, _, app| TimeoutAction::ToDuration(until_next(app)));
        if let Err(error) = added {
            warn!(%error, "el reloj no va a avanzar");
        }
    }

    fn scan(&mut self) {
        self.worker.ask(Request::Scan {
            icon_themes: self.model.skin.themes.icons.clone(),
            suggest: self.suggest.then(|| self.terminal()),
        });
        // Sus íconos también salen del tema.
        self.read_recent();
    }

    /// Lee los archivos recientes, si se muestran.
    fn read_recent(&mut self) {
        if self.model.show_recent {
            self.worker.ask(Request::Recent);
        } else {
            self.model.recent = Vec::new();
        }
    }

    fn theme_stamp(&self) -> ThemeStamp {
        wlwm_xdg::icons::Icons::new(&self.dirs, &self.model.skin.themes.icons).stamp()
    }

    fn terminal(&self) -> Vec<String> {
        self.config.programs.terminal.clone()
    }

    fn configure(&mut self, config: Config) {
        // Pudo cambiar el archivo de la skin y no este.
        let (loaded, error) = match load_skin(&config) {
            Ok(loaded) => (Some(loaded).filter(|(skin, _)| *skin != self.model.skin), None),
            Err(error) => (None, Some(error)),
        };
        self.warn_skin(error);
        if config == self.config && loaded.is_none() {
            return;
        }
        // Lo que anota el primer inicio no cambia nada de lo que se ve: que no cierre los menús.
        if loaded.is_none()
            && (Config {
                setup: self.config.setup,
                ..config.clone()
            }) == self.config
        {
            self.config = config;
            return;
        }
        info!("se aplicó la configuración nueva");
        let old = std::mem::replace(&mut self.config, config);
        self.close_popups();
        self.model.programs = self.config.start_menu.programs;
        self.model.show_recent = self.config.start_menu.recent;
        if old.start_menu.recent != self.config.start_menu.recent {
            self.read_recent();
        }
        let dressed = loaded.is_some();
        if let Some((skin, start)) = loaded {
            self.fonts.set_theme(&skin.fonts);
            self.model.skin = skin;
            self.start = start;
            self.model.images = Images::default();
            self.theme_stamp = self.theme_stamp();
            self.scan();
        }
        if dressed || old.appearance != self.config.appearance {
            self.dress_programs();
        }
        if dressed || old.taskbar != self.config.taskbar {
            // Puede haber cambiado el alto o el lugar que reservan.
            self.bars.clear();
            self.refresh_tasks();
        }
        if old.clock != self.config.clock {
            self.model.texts.set_clock(self.config.clock);
            self.clock = self.model.texts.clock(&ZonedDateTime::now());
        }
        self.watch_idle();
        self.take_buttons();
        self.sync_bars();
        self.redraw_all();
        if dressed {
            wlwm_ui::memory::trim();
        }
    }

    /// Lleva la skin a los programas GTK, o les devuelve el aspecto que tenían.
    fn dress_programs(&self) {
        let Some(gtk) = &self.gtk else {
            return;
        };
        let skin = &self.model.skin;
        let nested = std::env::var_os(wlwm_ipc::NESTED).is_some();
        let request = match self.config.appearance.gtk {
            // Anidada no hay nada que devolver: lo de afuera no se tocó.
            Some(false) if nested => return,
            Some(false) => gtk::Request::Restore,
            // Sin ajustes propios, la configuración de GTK es la del otro escritorio.
            _ if nested && std::env::var_os(wlwm_ipc::OWN_SETTINGS).is_none() => return,
            _ => gtk::Request::Apply(gtk::Look {
                themes: skin.themes.clone(),
                fonts: skin.fonts.clone(),
                dark: skin.mode == Mode::Dark,
                animations: self.config.appearance.animations,
            }),
        };
        if gtk.send(request).is_err() {
            error!("el hilo que cambia los programas GTK terminó");
        }
    }

    fn respond(&mut self, response: Response) {
        match response {
            Response::Catalog(catalog, suggested) => {
                self.model.catalog = catalog;
                self.model.images.clear();
                let ids = self.model.catalog.shown().map(|(id, _)| id);
                let mut save = self.model.store.note_apps(ids, Timestamp::now().as_second());
                if std::mem::take(&mut self.suggest) {
                    for id in &suggested {
                        self.model.store.pin_to_start(id);
                    }
                    self.model.store.taskbar = suggested;
                    self.model.store.tray_shown = vec![CLIPBOARD.into()];
                    save = true;
                }
                for (name, id) in self.model.catalog.featured() {
                    save |= self.model.store.offer(name, &id);
                }
                if save {
                    self.save();
                }
                self.refresh_tasks();
                self.preload();
                self.redraw_all();
            }
            Response::Icon(key, image) => {
                self.model.images.insert(key, image);
                self.redraw_all();
            }
            Response::Recent(recent) => {
                if recent != self.model.recent {
                    self.model.recent = recent;
                    self.preload();
                    self.redraw_start();
                }
            }
            Response::Ran(_, true) => self
                .popups
                .retain(|popup| !matches!(popup.content, Content::Run(_))),
            Response::Ran(text, false) => {
                let mut told = false;
                for popup in &mut self.popups {
                    if let Content::Run(run) = &mut popup.content {
                        run.failed = Some(text.trim().to_owned());
                        popup.panel.dirty = true;
                        told = true;
                    }
                }
                if !told {
                    self.warn_not_opened(&text);
                }
            }
            Response::NotOpened(name) => self.warn_not_opened(&name),
            Response::FileFailed(name) => self.warn_file_failed(&name),
            Response::Captured(path, picture) => self.show_captured(path, picture),
        }
    }

    fn save(&self) {
        self.worker.ask(Request::Save(self.model.store.clone()));
    }

    fn change_store(&mut self, store: Store) {
        if store != self.model.store {
            self.model.store = store;
            self.save();
            self.refresh_tasks();
            self.preload();
        }
        self.redraw_all();
    }

    fn refresh_tasks(&mut self) {
        self.refresh_leaving();
        let windows = self.toplevels.windows();
        let catalog = &self.model.catalog;
        // Lo desinstalado sigue anclado, por si vuelve, pero no se muestra.
        let pins: Vec<String> = self
            .model
            .store
            .taskbar
            .iter()
            .filter(|pin| catalog.apps.get(pin).is_some())
            .cloned()
            .collect();
        let tasks = tasks::group(&pins, &mut self.order, &windows, |app_id| {
            matching::find(app_id, &catalog.apps)
        });
        let tasks = if self.config.taskbar.group {
            tasks
        } else {
            tasks::split(tasks)
        };
        if tasks != self.tasks {
            self.tasks = tasks;
            self.redraw_bars();
            self.refresh_hover();
        }
        let active = windows
            .iter()
            .find(|window| window.active)
            .map(|window| window.id);
        if active != self.active {
            self.active = active;
            // Por ejemplo con Alt+Tab: el foco ya está en otro lado.
            if active.is_some() {
                self.close_popups();
            }
        }
    }

    fn act(&mut self, msg: Msg) {
        match msg {
            Msg::Nothing => {}
            Msg::ToggleStart | Msg::Search => {
                if let Some(output) = self.current_output() {
                    self.toggle_start(&output, msg == Msg::Search);
                }
            }
            Msg::ShowDesktop => self.tell(&IpcRequest::ShowDesktop),
            Msg::TaskView => self.tell(&IpcRequest::TaskView),
            Msg::Task(key) => {
                if let Some(task) = self.task(&key) {
                    self.click_task(&task, task.click());
                }
            }
            Msg::Launch { app, action } => {
                *self.model.store.usage.entry(app.clone()).or_default() += 1;
                self.save();
                self.launch(Start::App { id: app, action });
                self.close_popups();
            }
            Msg::Activate(id) => {
                self.close_popups();
                self.activate(id);
            }
            Msg::Close(ids) => ids.into_iter().for_each(|id| self.toplevels.close(id)),
            Msg::ToggleTaskbarPin(app) => self.edit_store(|store| store.toggle_taskbar(&app)),
            Msg::PinToStart(app) => self.edit_store(|store| store.pin_to_start(&app)),
            Msg::UnpinFromStart(app) => self.edit_store(|store| store.unpin_from_start(&app)),
            Msg::SendToDesktop(app) => self.worker.ask(Request::Shortcut(app)),
            Msg::ResizeTile(app, size) => self.edit_store(|store| {
                let tiles = store.groups.iter_mut().flat_map(|group| &mut group.tiles);
                tiles
                    .filter(|tile| tile.app == app)
                    .for_each(|tile| tile.size = size);
            }),
            Msg::MoveToFront(app) => self.edit_store(|store| store.move_to_front(&app)),
            Msg::OpenFolder(path) | Msg::OpenFile(path) => {
                self.launch(Start::Path(path));
                self.close_popups();
            }
            Msg::PowerMenu | Msg::UserMenu => self.open_power_menu(&msg),
            Msg::Power(power) => self.leave(power),
            Msg::Lock => {
                self.close_popups();
                self.tell(&IpcRequest::Lock);
            }
            Msg::Leave(true) => self.leave_now(),
            Msg::Leave(false) => self.stay(),
            Msg::RunDialog => {
                if let Some(output) = self.current_output() {
                    self.open_run(&output);
                }
            }
            Msg::RunAccept => {
                let text = self.popups.iter().find_map(|popup| match &popup.content {
                    Content::Run(run) => Some(run.field.text()),
                    _ => None,
                });
                if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
                    self.launch(Start::Typed(text));
                }
            }
            Msg::CloseRun => self.close_popups(),
            Msg::CloseMissing => {
                self.floating
                    .retain(|popup| !matches!(popup.content, Content::Missing(_)));
            }
            Msg::MenuItem(level, index) => {
                let item = self.menus().nth(level).and_then(|menu| menu.items.get(index));
                let Some(item) = item.cloned() else { return };
                if item.submenu.is_some() {
                    return self.open_submenu(level, index, true);
                }
                // El programa tiene que recibir el clic antes de saber que se cerró su menú.
                let other = matches!(item.msg, Msg::TrayMenu(_));
                self.act(item.msg);
                if other {
                    self.close_popups();
                } else {
                    self.close_menu();
                }
            }
            Msg::Flyout(kind, page) => self.toggle_flyout(kind, page),
            Msg::TrayIcon(key) => self.click_tray(&key, true),
            Msg::TrayMenu(id) => self.click_tray_menu(id),
            Msg::Layouts => self.open_layouts(),
            Msg::Layout(index) => self.tell(&IpcRequest::KeyboardLayout(index)),
            Msg::System(action) => self.change(action),
            Msg::Terminal => {
                if let Some(program) = self.config.programs.terminal.first().cloned() {
                    self.launch(Start::Typed(program));
                }
                self.close_popups();
            }
            Msg::TaskManager => self.open_task_manager(),
            Msg::Start(msg) => {
                if let Some(size) = self.start_size() {
                    self.start.handle(msg, size, &self.model.ctx());
                    self.redraw_start();
                }
            }
            Msg::ProgramMenus => self.open_programs(),
        }
    }

    /// Si ya está abierto lo trae al frente: lxtask abriría otra ventana.
    fn open_task_manager(&mut self) {
        let command = self.config.programs.task_manager.clone();
        let Some(program) = command.first() else { return };
        let apps = &self.model.catalog.apps;
        let ours = |window: &Window| matching::is_from(&window.app_id, program, apps);
        match self.toplevels.find(ours) {
            Some(id) => self.activate(id),
            None => self.launch(Start::Command(command)),
        }
        self.close_popups();
    }

    /// Abre algo con permiso para pasar al frente.
    ///
    /// Va antes de cerrar los paneles: sin el teclado, el compositor no da el permiso.
    fn launch(&mut self, start: Start) {
        self.with_permission(Waiting::Start(start));
    }

    /// Pide el permiso para pasar al frente, y después hace `waiting`.
    fn with_permission(&mut self, waiting: Waiting) {
        let (Some(activation), Some(seat)) = (&self.activation, self.seats.seats().next()) else {
            return self.permitted(waiting, None);
        };
        self.waiting.push_back(waiting);
        let request = RequestData {
            app_id: None,
            seat_and_serial: Some((seat, self.input.press_serial)),
            surface: None,
            udata: (),
        };
        activation.request_token(&self.qh, request);
    }

    fn start_program(&self, start: Start, token: Option<String>) {
        let how = How {
            terminal: self.terminal(),
            token,
            ..How::default()
        };
        self.worker.ask(Request::Start(start, how));
    }

    fn edit_store(&mut self, edit: impl FnOnce(&mut Store)) {
        let mut store = self.model.store.clone();
        edit(&mut store);
        self.change_store(store);
    }

    fn finish(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Nothing => {}
            Outcome::Close => self.close_popups(),
            Outcome::Do(msg) => self.act(msg),
            Outcome::Save(store) => self.change_store(store),
        }
        self.redraw_start();
    }

    fn task(&self, key: &str) -> Option<Task> {
        self.tasks.iter().find(|task| task.id == key).cloned()
    }

    fn click_task(&mut self, task: &Task, click: Click) {
        match click {
            Click::Open => self.act(Msg::Launch {
                app: task.key.clone(),
                action: None,
            }),
            Click::Activate(id) => self.act(Msg::Activate(id)),
            Click::Minimize(id) => {
                self.close_popups();
                self.toplevels.minimize(id);
            }
            Click::Choose => self.show_hover(),
        }
    }

    fn activate(&self, id: u32) {
        if let Some(seat) = self.seats.seats().next() {
            self.toplevels.activate(id, &seat);
        }
    }

    /// Clic derecho sobre `msg`, en `output`. `at` está en coordenadas del monitor.
    fn context_menu(&mut self, msg: &Msg, output: &WlOutput, at: (i32, i32), on_bar: bool) {
        let texts = &self.model.texts.menu;
        let items = match msg {
            Msg::ToggleStart => return self.open_admin_menu(output),
            Msg::Task(key) => self.task(key).map(|task| self.task_items(&task)),
            Msg::Launch { app, action: None } => {
                let mut items = Vec::new();
                if self.model.store.is_pinned_to_start(app) {
                    items.push(
                        Item::new(&*texts.unpin_start, Msg::UnpinFromStart(app.clone()))
                            .symbol(Symbol::Unpin),
                    );
                    let sizes = [
                        (&texts.small, TileSize::Small),
                        (&texts.medium, TileSize::Medium),
                        (&texts.wide, TileSize::Wide),
                    ];
                    let tiles = self.model.store.groups.iter().flat_map(|group| &group.tiles);
                    let current = tiles.clone().find(|tile| tile.app == *app).map(|tile| tile.size);
                    let sizes = if self.start.traits().tile_sizes {
                        &sizes[..]
                    } else {
                        if tiles.clone().next().is_some_and(|tile| tile.app != *app) {
                            items.push(Item::new(&*texts.move_front, Msg::MoveToFront(app.clone())));
                        }
                        &[]
                    };
                    items.extend(
                        sizes
                            .iter()
                            .filter(|(_, size)| Some(*size) != current)
                            .map(|(label, size)| Item::new(&***label, Msg::ResizeTile(app.clone(), *size))),
                    );
                } else {
                    items
                        .push(Item::new(&*texts.pin_start, Msg::PinToStart(app.clone())).symbol(Symbol::Pin));
                }
                items.push(self.taskbar_item(app));
                let send = Msg::SendToDesktop(app.clone());
                items.push(Item::new(&*texts.send_desktop, send));
                items.extend(
                    self.action_items(app)
                        .into_iter()
                        .enumerate()
                        .map(|(index, item)| if index == 0 { item.separated() } else { item }),
                );
                let entry = self.model.catalog.apps.get(app);
                let folder = entry.and_then(|entry| entry.file.parent());
                if let Some(folder) = folder {
                    let open = Msg::OpenFolder(folder.to_owned());
                    items.push(
                        Item::new(&*texts.open_location, open)
                            .symbol(Symbol::Folder)
                            .separated(),
                    );
                }
                Some(items)
            }
            Msg::Nothing if on_bar => {
                let mut items = vec![
                    Item::new(&*self.model.texts.bar.show_desktop, Msg::ShowDesktop),
                    Item::new(&*texts.task_manager, Msg::TaskManager).separated(),
                ];
                items.extend(self.settings_items(&["taskbar"]).into_iter().map(Item::separated));
                Some(items)
            }
            Msg::Layouts => Some(self.settings_items(&["keyboard"])),
            Msg::Flyout(kind, _) => Some(self.settings_items(match kind {
                Kind::Volume => &["sound"],
                Kind::Network => &["network"],
                Kind::Battery => &["power", "display"],
                Kind::Quick => &["network", "sound", "power"],
                Kind::Calendar => &["clock", "taskbar"],
                Kind::Hidden | Kind::Center | Kind::Notices | Kind::Bluetooth => &["taskbar"],
            })),
            Msg::TrayIcon(key) => return self.open_tray_menu(key),
            // Un programa de los menús desplegables se ancla igual que desde una lista.
            Msg::MenuItem(level, index) if self.start_size().is_some() => {
                let item = self.menus().nth(*level).and_then(|menu| menu.items.get(*index));
                let program = item.filter(|item| matches!(item.icon, Icon::App(_)));
                let Some(open) = program.map(|item| item.msg.clone()) else {
                    return;
                };
                return self.context_menu(&open, output, at, on_bar);
            }
            Msg::OpenFile(path) => {
                let mut items = vec![Item::new(&*texts.open, msg.clone()).symbol(Symbol::Open)];
                if let Some(folder) = path.parent() {
                    let open = Msg::OpenFolder(folder.to_owned());
                    items.push(Item::new(&*texts.open_location, open).symbol(Symbol::Folder));
                }
                Some(items)
            }
            _ => None,
        };
        if let Some(items) = items.filter(|items| !items.is_empty()) {
            self.open_menu(Menu::new(items), output, at, on_bar);
        }
    }

    fn taskbar_item(&self, app: &str) -> Item {
        let texts = &self.model.texts.menu;
        let (label, symbol) = if self.model.store.taskbar.iter().any(|pin| pin == app) {
            (&texts.unpin_taskbar, Symbol::Unpin)
        } else {
            (&texts.pin_taskbar, Symbol::Pin)
        };
        Item::new(&**label, Msg::ToggleTaskbarPin(app.to_owned())).symbol(symbol)
    }

    fn action_items(&self, app: &str) -> Vec<Item> {
        let entry = self.model.catalog.apps.get(app);
        let actions = entry.map_or(&[][..], |entry| &entry.actions);
        actions
            .iter()
            .map(|action| {
                Item::new(
                    action.name.as_str(),
                    Msg::Launch {
                        app: app.to_owned(),
                        action: Some(action.id.clone()),
                    },
                )
            })
            .collect()
    }

    /// Partes del panel de control, si está instalado.
    fn settings_items(&self, applets: &[&str]) -> Vec<Item> {
        let items = self.action_items(CONTROL_PANEL);
        let named = |applet: &&str| {
            let mut items = items.iter();
            let wanted = |item: &&Item| matches!(&item.msg, Msg::Launch { action, .. } if action.as_deref() == Some(applet));
            items.find(wanted).cloned()
        };
        applets.iter().filter_map(named).collect()
    }

    fn task_items(&self, task: &Task) -> Vec<Item> {
        let texts = &self.model.texts.menu;
        let mut items = Vec::new();
        if task.known {
            items = self.action_items(&task.key);
            let name = self.model.catalog.apps.get(&task.key).map(|entry| &entry.name);
            let open = Msg::Launch {
                app: task.key.clone(),
                action: None,
            };
            let label = name.map_or("", |name| name.as_str());
            items.push(Item::new(label, open).app(&task.key).separated());
            items.push(self.taskbar_item(&task.key));
        }
        let ids: Vec<u32> = task.windows.iter().map(|window| window.id).collect();
        let label = if ids.len() > 1 {
            &texts.close_all
        } else {
            &texts.close
        };
        if !ids.is_empty() {
            items.push(Item::new(&**label, Msg::Close(ids)).symbol(Symbol::Close));
        }
        if let Some(first) = items.first_mut() {
            first.separated = false;
        }
        items
    }

    fn open_admin_menu(&mut self, output: &WlOutput) {
        let texts = &self.model.texts;
        let mut items = vec![Item::new(&*texts.menu.terminal, Msg::Terminal)];
        if let Some(home) = std::env::home_dir() {
            items.push(Item::new(&*texts.menu.files, Msg::OpenFolder(home)));
        }
        if let Some(entry) = self.model.catalog.apps.get(CONTROL_PANEL) {
            let open = Msg::Launch {
                app: CONTROL_PANEL.into(),
                action: None,
            };
            items.push(Item::new(&*entry.name, open));
        }
        items.push(Item::new(&*texts.menu.task_manager, Msg::TaskManager));
        items.push(Item::new(&*texts.menu.search, Msg::Search).separated());
        items.push(Item::new(&*texts.menu.run, Msg::RunDialog));
        let mut power = self.power_items();
        if let Some(first) = power.first_mut() {
            first.separated = true;
        }
        items.extend(power);
        items.push(Item::new(&*texts.menu.desktop, Msg::ShowDesktop).separated());
        self.close_popups();
        self.open_menu(Menu::new(items), output, (0, i32::MAX), true);
    }

    fn power_items(&self) -> Vec<Item> {
        let texts = &self.model.texts.power;
        let lock = Item::new(&*texts.lock, Msg::Lock).symbol(Symbol::Lock);
        std::iter::once(lock)
            .chain(self.model.system.power.iter().map(|power| {
                let (label, symbol) = match power {
                    Power::SignOut => (&texts.sign_out, Symbol::SignOut),
                    Power::Suspend => (&texts.suspend, Symbol::Suspend),
                    Power::ShutDown => (&texts.shut_down, Symbol::Power),
                    Power::Restart => (&texts.restart, Symbol::Restart),
                };
                Item::new(&**label, Msg::Power(*power)).symbol(symbol)
            }))
            .collect()
    }

    /// Como en Windows, bloquear y cerrar sesión van en el menú del usuario y el resto en el de energía.
    fn open_power_menu(&mut self, button: &Msg) {
        let Some(popup) = self
            .popups
            .iter()
            .find(|popup| matches!(popup.content, Content::Start))
        else {
            return;
        };
        let output = popup.output.clone();
        let place = popup.panel.surface.scene().place_of(button);
        let (x, y) = popup.origin;
        let at = place.map_or((x, y), |rect| (x + rect.x as i32, y + rect.y as i32));
        let alone = self.model.system.power.len() == 1;
        let user = *button == Msg::UserMenu;
        let items = self
            .power_items()
            .into_iter()
            .filter(|item| alone || matches!(item.msg, Msg::Lock | Msg::Power(Power::SignOut)) == user)
            .collect();
        self.open_menu(Menu::new(items), &output, at, true);
    }

    /// Categorías que abren sus programas, junto a la fila «Todos los programas».
    fn open_programs(&mut self) {
        let start = |popup: &&Popup| matches!(popup.content, Content::Start);
        let Some(popup) = self.popups.iter().find(start) else {
            return;
        };
        let (output, size, (x, y)) = (popup.output.clone(), popup.size, popup.origin);
        let Some(row) = popup.panel.surface.scene().place_of(&Msg::ProgramMenus) else {
            return;
        };
        let ctx = self.model.ctx();
        let items: Vec<Item> = start::categories(&ctx)
            .into_iter()
            .map(|(category, apps)| {
                let apps = apps.into_iter().filter_map(|id| {
                    let open = Msg::Launch {
                        app: id.to_owned(),
                        action: None,
                    };
                    Some(Item::new(&*ctx.catalog.apps.get(id)?.name, open).app(id))
                });
                Item {
                    icon: Icon::Named(start::FOLDER),
                    submenu: Some(apps.collect()),
                    ..Item::new(ctx.texts.category(category), Msg::Nothing)
                }
            })
            .collect();
        // La fila queda marcada mientras se elige.
        self.start.handle(StartMsg::AllApps, size, &ctx);
        if !items.is_empty() {
            let at = (x + (row.x + row.width) as i32, y + (row.y + row.height) as i32);
            self.open_menu(Menu::new(items), &output, at, true);
        }
        self.redraw_start();
    }

    fn open_run(&mut self, output: &WlOutput) {
        self.close_popups();
        self.show_run(Run::default(), output);
    }
}

/// Las barras van en todos los monitores o solo en el principal.
fn wanted(monitors: Monitors, all: Vec<WlOutput>, primary: Option<WlOutput>) -> Vec<WlOutput> {
    match monitors {
        Monitors::All => all,
        Monitors::Primary => primary.into_iter().collect(),
    }
}
