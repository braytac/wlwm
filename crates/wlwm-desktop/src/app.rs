//! Conexión con el compositor: monitores, superficies y entrada.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::Context;
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState, Region},
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{CopyPasteSource, DataSourceHandler},
    },
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            channel::{self, Channel},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{
                wl_data_device::WlDataDevice,
                wl_data_device_manager::DndAction,
                wl_data_source::WlDataSource,
                wl_keyboard::WlKeyboard,
                wl_output::{Transform, WlOutput},
                wl_pointer::WlPointer,
                wl_seat::WlSeat,
                wl_subsurface::WlSubsurface,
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
            BTN_LEFT, BTN_RIGHT, PointerEvent, PointerEventKind, PointerHandler,
            cursor_shape::CursorShapeManager,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler},
    subcompositor::SubcompositorState,
};
use tracing::{error, info, warn};
use wlwm_config::{Config, Watcher};
use wlwm_theme::{Look, Skin, Wallpaper};
use wlwm_ui::{Fonts, Globals, ScaleHandler, Scene, Surface, menu::Menu};
use wlwm_xdg::{
    dirs::Dirs,
    launch::{How, is_installed},
    trash,
};

use crate::{
    files::{self, Clip},
    folder::System,
    grid::{Direction, Grid},
    i18n::Texts,
    icons::{Icons, Modifiers, Released},
    menu::{self, Action},
    places,
    rename::Rename,
    worker::{self, CONTROL, Drawing, Operation, Request, Response, Worker},
};

/// Al copiar o descomprimir llegan muchos cambios juntos.
const QUIET: Duration = Duration::from_millis(300);

/// Superficie pegada a un monitor.
struct Panel {
    // Va antes que `layer`: se suelta primero, como pide el protocolo de escala.
    content: Surface<usize>,
    layer: LayerSurface,
}

/// Los íconos del escritorio.
struct IconsPanel {
    /// Recibe el puntero y el teclado en todo el monitor. No tiene nada dibujado.
    panel: Panel,
    /// Va encima y solo ocupa las columnas con íconos: una imagen de todo el monitor, casi toda
    /// transparente, gastaría tanta memoria como el fondo.
    drawing: Surface<usize>,
    place: WlSubsurface,
}

impl Drop for IconsPanel {
    fn drop(&mut self) {
        self.place.destroy();
        self.drawing.wl_surface().destroy();
    }
}

struct Screen {
    output: WlOutput,
    wallpaper: Panel,
}

struct OpenMenu {
    menu: Menu,
    actions: Vec<Action>,
    panel: Panel,
    dirty: bool,
    pointer: Option<(f64, f64)>,
}

/// El cuadro para cambiar un nombre.
struct RenameBox {
    rename: Rename,
    panel: Panel,
    dirty: bool,
}

/// Lo que manda la parte del menú que no es una fila.
const NO_ROW: usize = usize::MAX;

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    subcompositor: SubcompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    ui: Globals,
    cursor_shapes: Option<CursorShapeManager>,
    qh: QueueHandle<Self>,

    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    keyboard: Option<WlKeyboard>,
    modifiers: Modifiers,

    config: Config,
    config_path: Option<PathBuf>,
    /// El fondo por defecto de la skin.
    default: Option<Wallpaper>,
    skin: Skin,
    fonts: Fonts,
    worker: Worker,
    folder: Option<PathBuf>,
    texts: Texts,
    /// Está instalado el panel de control.
    control: bool,
    activation: Option<ActivationState>,
    /// A la espera de su permiso para pasar al frente.
    starting: VecDeque<Action>,
    /// Última pulsación.
    serial: u32,
    menu: Option<OpenMenu>,
    renaming: Option<RenameBox>,

    data_devices: Option<DataDeviceManagerState>,
    data_device: Option<DataDevice>,
    /// Lo que se puso en el portapapeles, mientras siga ahí.
    clip: Option<(CopyPasteSource, Clip)>,
    /// Dónde se guardan los lugares de los íconos.
    places_path: Option<PathBuf>,

    screens: Vec<Screen>,
    /// Los íconos van en un solo monitor, como en Windows.
    icons_panel: Option<(WlOutput, IconsPanel)>,
    icons: Icons,
    dirs: Dirs,
    /// Temas de íconos en uso, para no recargar cuando se instala otro.
    theme_stamp: Vec<(PathBuf, Option<SystemTime>)>,
    /// El último fondo que se pidió dibujar.
    asked_wallpaper: (PathBuf, Option<SystemTime>),
    /// Hay algo sin dibujar en el panel de íconos.
    dirty: bool,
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

    let (responses, receiver) = channel::channel();
    let dirs = Dirs::from_env();
    let folder = dirs.desktop();
    let icon_themes = dirs.data.first().map(|data| data.join("icons"));
    let config = config_path.as_deref().map_or_else(Config::default, |path| {
        Config::load(path).unwrap_or_else(|error| {
            error!(%error, "configuración inválida; se usan los valores por defecto");
            Config::default()
        })
    });
    let skin = load_skin(&config).unwrap_or_else(|| Skin::builtin(Look::from(&config.appearance)));
    let places_path = places::default_path();
    let mut icons = Icons::default();
    if let Some(path) = &places_path {
        icons.set_places(places::load(path));
    }
    let compositor = CompositorState::bind(&globals, &qh).context("falta wl_compositor")?;
    let subcompositor = SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh)
        .context("falta wl_subcompositor")?;
    let queue_handle = qh.clone();
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor,
        subcompositor,
        layer_shell: LayerShell::bind(&globals, &qh).context("el compositor no soporta wlr-layer-shell")?,
        shm: Shm::bind(&globals, &qh).context("falta wl_shm")?,
        ui: Globals::bind(&globals, &qh),
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        activation: ActivationState::bind(&globals, &qh).ok(),
        qh,
        pointer: None,
        keyboard: None,
        modifiers: Modifiers::default(),
        fonts: Fonts::new(&skin.fonts),
        default: default_wallpaper(&skin, config_path.as_deref()),
        config,
        config_path: config_path.clone(),
        skin,
        dirs: dirs.clone(),
        worker: worker::start(dirs, responses),
        folder,
        texts: Texts::from_env(),
        control: is_installed(CONTROL),
        starting: VecDeque::new(),
        serial: 0,
        menu: None,
        renaming: None,
        data_devices: DataDeviceManagerState::bind(&globals, &queue_handle).ok(),
        data_device: None,
        clip: None,
        places_path,
        screens: Vec::new(),
        icons_panel: None,
        icons,
        dirty: false,
        theme_stamp: Vec::new(),
        asked_wallpaper: (PathBuf::new(), None),
    };
    app.theme_stamp = app.theme_stamp();
    app.asked_wallpaper = app.wallpaper_stamp();
    receive(&handle, receiver, |app, response| app.respond(response))?;
    watch_clicks(&handle);
    let _config_watcher = config_path.and_then(|path| watch_config(&handle, path));
    // Para que la papelera se vea llena o vacía.
    let _trash_watcher = app
        .dirs
        .data
        .first()
        .map(|data| trash::files(data))
        .and_then(|folder| watch_folder(&handle, &folder, |app| app.scan()));
    let _folder_watcher = app
        .folder
        .clone()
        .and_then(|folder| watch_folder(&handle, &folder, |app| app.scan()));
    // El tema de íconos que faltaba puede aparecer con la sesión abierta.
    let _icons_watcher = icon_themes.and_then(|folder| {
        watch_folder(&handle, &folder, |app| {
            // Un tema de otro aspecto no cambia nada de lo que se ve.
            let stamp = app.theme_stamp();
            if stamp != app.theme_stamp {
                app.theme_stamp = stamp;
                app.icons.clear_images();
                app.scan();
            }
        })
    });
    app.download();
    app.scan();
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

/// El menú se cierra con un clic en cualquier otro programa, que solo ve el compositor.
fn watch_clicks(handle: &LoopHandle<'static, App>) {
    let connected = wlwm_ipc::Client::connect().and_then(|mut client| {
        client.send(&wlwm_ipc::Request::Subscribe)?;
        Ok(client)
    });
    let client = match connected {
        Ok(client) => client,
        Err(error) => return warn!(%error, "el menú se cierra solo con un clic en el escritorio"),
    };
    let (sender, receiver) = channel::channel();
    let received = receive(handle, receiver, |app, event| {
        if matches!(event, wlwm_ipc::Event::ClickedOutside) {
            app.menu = None;
            app.renaming = None;
        }
    });
    if let Err(error) = received {
        return warn!(%error, "no se pudo escuchar al compositor");
    }
    std::thread::spawn(move || {
        if let Err(error) = client.listen(|event| sender.send(event).is_ok()) {
            warn!(%error, "se cortó la conexión con wlwm");
        }
    });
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
        Ok(config) => app.configure(config),
        Err(error) => error!(%error, "configuración inválida; sigue la anterior"),
    })
    .ok()?;
    Some(watcher)
}

fn watch_folder(
    handle: &LoopHandle<'static, App>,
    folder: &Path,
    changed: impl Fn(&mut App) + 'static,
) -> Option<Watcher> {
    // Sin la carpeta no se podría saber cuándo aparece un archivo.
    let created = std::fs::create_dir_all(folder);
    created
        .inspect_err(|error| warn!(folder = %folder.display(), %error, "no se pudo crear la carpeta"))
        .ok()?;
    let (sender, receiver) = channel::channel();
    let watcher = wlwm_config::watch_folders(&[folder], QUIET, move || {
        let _ = sender.send(());
    })
    .inspect_err(|error| warn!(%error, "los cambios de una carpeta van a pedir un reinicio"))
    .ok()?;
    receive(handle, receiver, move |app, ()| changed(app)).ok()?;
    Some(watcher)
}

fn default_wallpaper(skin: &Skin, config: Option<&Path>) -> Option<Wallpaper> {
    Wallpaper::find(&skin.wallpaper, config, |error| {
        error!(%error, "se usan los fondos por defecto de wlwm");
    })
}

fn load_skin(config: &Config) -> Option<Skin> {
    Skin::load(
        &config.appearance.skin,
        Look::from(&config.appearance),
        &wlwm_theme::folders(),
    )
    .inspect_err(|error| error!(%error, "no se pudo usar la skin; sigue la anterior"))
    .ok()
}

impl App {
    fn ask(&self, request: Request) {
        if self.worker.files.send(request).is_err() {
            error!("el hilo que lee archivos terminó");
        }
    }

    fn scan(&mut self) {
        let desktop = &self.config.desktop;
        if !desktop.icons {
            self.icons.set_files(Vec::new());
            self.dirty = true;
            return;
        }
        let shown = |system: &System| match system {
            System::Home => desktop.home,
            System::Computer => desktop.computer,
            System::Trash => desktop.trash,
            System::ControlPanel => desktop.control_panel && self.control,
        };
        let system = System::ALL
            .into_iter()
            .filter(shown)
            .map(|system| (system, self.texts.system(system).to_owned()))
            .collect();
        let folder = self.folder.clone();
        let icon_themes = self.skin.themes.icons.clone();
        self.ask(Request::Scan {
            folder,
            system,
            icon_themes,
        });
    }

    fn configure(&mut self, config: Config) {
        // Pudo cambiar el archivo de la skin y no este.
        let skin = load_skin(&config).filter(|skin| *skin != self.skin);
        // O el de los fondos por defecto.
        let default = default_wallpaper(skin.as_ref().unwrap_or(&self.skin), self.config_path.as_deref());
        if config == self.config && skin.is_none() && default == self.default {
            return;
        }
        // El primer inicio anota cada descarga: solo importa si cambió el fondo que se ve.
        if skin.is_none() && default == self.default && self.config.differs_only_in_setup(&config) {
            self.config = config;
            if self.wallpaper_stamp() != self.asked_wallpaper {
                self.ask_wallpapers();
            }
            self.download();
            return;
        }
        info!("se aplicó la configuración nueva");
        let old = std::mem::replace(&mut self.config, config);
        let redraw = old.desktop.wallpaper.as_os_str().is_empty() && default != self.default;
        self.default = default;
        if let Some(skin) = skin {
            self.fonts.set_theme(&skin.fonts);
            self.skin = skin;
            self.icons.clear_images();
            self.theme_stamp = self.theme_stamp();
            self.scan();
        }
        // En el primer inicio otro programa descarga el fondo y lo anota: hay que mirar de nuevo.
        if redraw || old.desktop != self.config.desktop || old.setup != self.config.setup {
            self.ask_wallpapers();
            self.download();
        }
        if old.desktop != self.config.desktop {
            self.place_icons();
            self.scan();
        }
        self.dirty = true;
    }

    fn respond(&mut self, response: Response) {
        match response {
            Response::Files(files) => {
                self.icons.set_files(files);
                self.ask_icons();
                self.dirty = true;
            }
            Response::Icon { icon, pixels, image } => {
                // Uno pedido para otra escala ya no sirve.
                if self.icon_pixels() == Some(pixels) {
                    self.icons.set_image(icon, image);
                    self.dirty = true;
                }
            }
            Response::Downloaded => self.ask_wallpapers(),
            Response::Renamed { from, to } => {
                self.icons.renamed(&from, &to);
                self.save_places();
                self.scan();
            }
            Response::Wallpaper(image) => {
                for screen in &mut self.screens {
                    let content = &mut screen.wallpaper.content;
                    if content.pixels() == image.size()
                        && let Err(error) = content.show_image(&image, &self.shm, &self.qh)
                    {
                        warn!(%error, "no se pudo mostrar el fondo");
                    }
                }
                drop(image);
                wlwm_ui::memory::trim();
            }
        }
    }

    /// Lado de un ícono en píxeles. `None` si no hay dónde mostrarlo.
    fn icon_pixels(&self) -> Option<u32> {
        let (_, icons) = self.icons_panel.as_ref()?;
        let side = f64::from(self.skin.desktop.icon_size) * icons.drawing.scale();
        Some(side.round() as u32)
    }

    fn ask_icons(&self) {
        let Some(pixels) = self.icon_pixels() else {
            return;
        };
        let size = self.skin.desktop.icon_size as u32;
        for icon in self.icons.missing() {
            self.ask(Request::Icon { icon, size, pixels });
        }
    }

    /// Descarga el fondo por defecto si es el que hay que mostrar y falta.
    fn download(&self) {
        if !self.config.desktop.wallpaper.as_os_str().is_empty() {
            return;
        }
        if let Some(default) = self.default.clone().filter(|default| !default.file.is_file())
            && self.worker.downloads.send(default).is_err()
        {
            error!("el hilo que descarga el fondo terminó");
        }
    }

    /// El elegido, o el de la skin si ya se descargó. Vacío: el que trae wlwm.
    fn wallpaper(&self) -> PathBuf {
        let chosen = &self.config.desktop.wallpaper;
        if !chosen.as_os_str().is_empty() {
            return chosen.clone();
        }
        let default = self.default.as_ref().map(|default| &default.file);
        default.filter(|file| file.is_file()).cloned().unwrap_or_default()
    }

    /// El fondo a mostrar y cuándo cambió.
    fn wallpaper_stamp(&self) -> (PathBuf, Option<SystemTime>) {
        let path = self.wallpaper();
        let modified = std::fs::metadata(&path).and_then(|data| data.modified()).ok();
        (path, modified)
    }

    fn theme_stamp(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        wlwm_xdg::icons::Icons::new(&self.dirs, &self.skin.themes.icons).stamp()
    }

    fn ask_wallpapers(&mut self) {
        self.asked_wallpaper = self.wallpaper_stamp();
        for screen in &self.screens {
            self.ask_wallpaper(&screen.wallpaper.content);
        }
    }

    fn ask_wallpaper(&self, content: &Surface<usize>) {
        let pixels = content.pixels();
        if pixels.0 > 0 && pixels.1 > 0 {
            let sent = self.worker.wallpapers.send(Drawing {
                path: self.wallpaper(),
                fit: self.config.desktop.fit,
                pixels,
            });
            if sent.is_err() {
                error!("el hilo que lee el fondo terminó");
            }
        }
    }

    fn panel(&self, output: &WlOutput, layer: Layer, name: &str) -> Panel {
        let surface = self.compositor.create_surface(&self.qh);
        let content = Surface::new(surface.clone(), &self.ui, &self.qh);
        let layer = self
            .layer_shell
            .create_layer_surface(&self.qh, surface, layer, Some(name), Some(output));
        layer.set_anchor(Anchor::all());
        Panel { content, layer }
    }

    fn add_screen(&mut self, output: WlOutput) {
        let wallpaper = self.panel(&output, Layer::Background, "wlwm-wallpaper");
        // Por debajo de las barras también.
        wallpaper.layer.set_exclusive_zone(-1);
        wallpaper.layer.commit();
        self.screens.push(Screen { output, wallpaper });
        self.place_icons();
    }

    /// Monitor principal: el que está en el origen, o el de más a la izquierda.
    fn primary(&self) -> Option<WlOutput> {
        let position = |screen: &&Screen| {
            let info = self.outputs.info(&screen.output)?;
            Some(info.logical_position.unwrap_or(info.location))
        };
        self.screens
            .iter()
            .min_by_key(|screen| {
                let (x, y) = position(screen).unwrap_or((i32::MAX, i32::MAX));
                ((x, y) != (0, 0), x, y)
            })
            .map(|screen| screen.output.clone())
    }

    /// Pone los íconos en el monitor que corresponde, o los quita si están apagados.
    fn place_icons(&mut self) {
        // Aunque no haya íconos: el clic derecho tiene que seguir andando.
        let wanted = self.primary();
        let current = self.icons_panel.as_ref().map(|(output, _)| output);
        if current == wanted.as_ref() {
            return;
        }
        self.icons_panel = wanted.map(|output| {
            let panel = self.panel(&output, Layer::Bottom, "wlwm-desktop");
            panel
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
            panel.layer.commit();
            let icons = self.icons_on(panel);
            (output, icons)
        });
        self.icons.clear_images();
        self.dirty = true;
    }

    /// El dibujo de los íconos sobre `panel`, que es el que recibe el puntero.
    fn icons_on(&self, panel: Panel) -> IconsPanel {
        let parent = panel.content.wl_surface().clone();
        let (place, surface) = self.subcompositor.create_subsurface(parent, &self.qh);
        // Se muestra apenas se dibuja, sin esperar a `panel`.
        place.set_desync();
        match Region::new(&self.compositor) {
            Ok(nowhere) => surface.set_input_region(Some(nowhere.wl_region())),
            Err(error) => warn!(%error, "los íconos del escritorio no van a responder"),
        }
        IconsPanel {
            panel,
            drawing: Surface::new(surface, &self.ui, &self.qh),
            place,
        }
    }

    fn grid(&self, content: &Surface<usize>) -> Grid {
        let metrics = &self.skin.desktop;
        Grid::new(content.size(), (metrics.cell_width, metrics.cell_height))
    }

    /// Dibuja los íconos si cambió algo y el compositor está listo.
    fn draw(&mut self) {
        self.draw_menu();
        self.draw_rename();
        let Some((_, icons)) = &mut self.icons_panel else {
            return;
        };
        let size = icons.panel.content.size();
        if !self.dirty || size.0 == 0 || size.1 == 0 {
            return;
        }
        icons.drawing.resize(self.icons.extent(size, &self.skin));
        if !icons.drawing.ready() {
            return;
        }
        self.dirty = false;
        let scene = self.icons.view(size, &self.skin, &mut self.fonts);
        if let Err(error) = icons.drawing.show(scene, &mut self.fonts, &self.shm, &self.qh) {
            warn!(%error, "no se pudieron dibujar los íconos");
        }
    }

    /// Cambió el tamaño o la escala de una superficie.
    fn resized(&mut self, surface: &WlSurface, change: impl FnOnce(&mut Surface<usize>)) {
        if let Some(open) = &mut self.renaming
            && open.panel.content.wl_surface() == surface
        {
            change(&mut open.panel.content);
            open.dirty = true;
            return;
        }
        if let Some(open) = &mut self.menu
            && open.panel.content.wl_surface() == surface
        {
            change(&mut open.panel.content);
            open.dirty = true;
            return;
        }
        if let Some((_, icons)) = &mut self.icons_panel {
            let content = &mut icons.panel.content;
            if content.wl_surface() == surface {
                let old = content.size();
                change(content);
                if old != content.size()
                    && let Err(error) = content.show_nothing(&self.shm, &self.qh)
                {
                    warn!(%error, "los íconos del escritorio no van a responder");
                }
                self.dirty = true;
                return;
            }
            if icons.drawing.wl_surface() == surface {
                let old = icons.drawing.scale();
                change(&mut icons.drawing);
                if old != icons.drawing.scale() {
                    self.icons.clear_images();
                    self.ask_icons();
                    self.dirty = true;
                }
                return;
            }
        }
        let found = self
            .screens
            .iter_mut()
            .position(|screen| screen.wallpaper.content.wl_surface() == surface);
        if let Some(index) = found {
            let content = &mut self.screens[index].wallpaper.content;
            let old = content.pixels();
            change(content);
            if old != content.pixels() {
                self.ask_wallpaper(&self.screens[index].wallpaper.content);
            }
        }
    }

    fn draw_menu(&mut self) {
        let Some(open) = &mut self.menu else {
            return;
        };
        let content = &mut open.panel.content;
        if !open.dirty || !content.ready() {
            return;
        }
        open.dirty = false;
        let (width, height) = content.size();
        let size = (width as i32, height as i32);
        let node = open.menu.view(
            size,
            &self.skin.context_menu,
            (&self.skin.colors, &self.skin.radius),
            |row| row,
            |_, _| None,
            NO_ROW,
        );
        let scene = Scene::new(node, (width as f32, height as f32), &mut self.fonts, open.pointer);
        if let Err(error) = content.show(scene, &mut self.fonts, &self.shm, &self.qh) {
            warn!(%error, "no se pudo dibujar el menú");
        }
    }

    /// Abre el menú de lo que hay bajo `at`, en el monitor de los íconos.
    fn open_menu(&mut self, target: Option<usize>, at: (f64, f64)) {
        self.menu = None;
        self.renaming = None;
        self.dirty = true;
        let selected = self.icons.context(target);
        let renamable = self.icons.renamable();
        let shortcut = self.icons.shortcut();
        let (Some(folder), Some((output, icons))) = (&self.folder, &self.icons_panel) else {
            return;
        };
        let (menu, actions) = menu::build(
            selected,
            renamable,
            shortcut,
            folder,
            self.icons.trash_full(),
            self.control,
            &self.texts,
        );
        let (width, height) = menu.size(&self.skin.context_menu, &mut self.fonts);
        let room = icons.panel.content.size();
        let place = |at: f64, side: i32, room: u32| (at as i32).min(room as i32 - side).max(0);
        let (left, top) = (place(at.0, width, room.0), place(at.1, height, room.1));
        let panel = self.panel(output, Layer::Top, "wlwm-menu");
        panel.layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        panel.layer.set_margin(top, 0, 0, left);
        panel.layer.set_size(width as u32, height as u32);
        panel
            .layer
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        panel.layer.commit();
        self.menu = Some(OpenMenu {
            menu,
            actions,
            panel,
            dirty: true,
            pointer: None,
        });
    }

    fn choose(&mut self, row: usize) {
        let action = self.menu.as_ref().and_then(|open| open.actions.get(row)).cloned();
        match action {
            Some(Action::Refresh) => self.scan(),
            Some(Action::Sort) => {
                self.icons.sort();
                self.save_places();
                self.dirty = true;
            }
            Some(Action::Copy(paths)) => self.copy(paths, false),
            Some(Action::Cut(paths)) => self.copy(paths, true),
            Some(Action::Paste(folder)) => self.paste(folder),
            Some(Action::Trash(paths)) => self.operate(Operation::Trash(paths)),
            Some(Action::Rename(path)) => {
                // El cuadro reemplaza al menú.
                self.menu = None;
                return self.open_rename(path);
            }
            Some(Action::NewFolder(folder)) => {
                let name = self.texts.new_folder.clone();
                self.ask(Request::NewFolder { folder, name });
            }
            Some(action) => self.start(action),
            None => return,
        }
        // Después de pedir el permiso: sin el teclado no se obtiene.
        self.menu = None;
    }

    fn menu_key(&mut self, key: Keysym) {
        let Some(open) = &mut self.menu else {
            return;
        };
        open.dirty = true;
        match key {
            Keysym::Up => open.menu.step(false),
            Keysym::Down | Keysym::Tab => open.menu.step(true),
            Keysym::Escape => self.menu = None,
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(row) = open.menu.selected {
                    self.choose(row);
                }
            }
            _ => {}
        }
    }

    /// Abre algo con permiso para pasar al frente.
    fn start(&mut self, action: Action) {
        let (Some(activation), Some(seat)) = (&self.activation, self.seats.seats().next()) else {
            return self.start_now(action, None);
        };
        self.starting.push_back(action);
        let request = RequestData {
            app_id: None,
            seat_and_serial: Some((seat, self.serial)),
            surface: None,
            udata: (),
        };
        activation.request_token(&self.qh, request);
    }

    fn start_now(&self, action: Action, token: Option<String>) {
        let how = How {
            terminal: self.config.programs.terminal.clone(),
            token,
            ..How::default()
        };
        match action {
            Action::Open(paths) => self.ask(Request::Open { paths, how }),
            Action::Terminal(folder) => self.ask(Request::Terminal { folder, how }),
            Action::Control(applet) => self.ask(Request::Control {
                applet,
                file: None,
                how,
            }),
            Action::Properties(path) => self.ask(Request::Control {
                applet: "shortcut",
                file: Some(path),
                how,
            }),
            _ => {}
        }
    }

    fn open(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.start(Action::Open(paths));
        }
    }

    fn new_seat_device(&mut self, qh: &QueueHandle<Self>, seat: &WlSeat) {
        if self.data_device.is_none() {
            self.data_device = self
                .data_devices
                .as_ref()
                .map(|manager| manager.get_data_device(qh, seat));
        }
    }

    /// Verdadero si el evento era para el menú.
    fn menu_pointer(&mut self, event: &PointerEvent) -> bool {
        let Some(open) = &mut self.menu else {
            return false;
        };
        let here = open.panel.content.wl_surface() == &event.surface;
        match event.kind {
            PointerEventKind::Press { .. } if !here => {
                self.menu = None;
                return false;
            }
            _ if !here => return false,
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                open.pointer = Some(event.position);
                open.dirty = true;
            }
            PointerEventKind::Leave { .. } => {
                open.pointer = None;
                open.dirty = true;
            }
            PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                if let Some(row) = open.panel.content.scene().at(event.position).copied() {
                    self.choose(row);
                }
            }
            _ => {}
        }
        true
    }

    fn operate(&self, operation: Operation) {
        if self.worker.operations.send(operation).is_err() {
            error!("el hilo que cambia archivos terminó");
        }
    }

    fn save_places(&self) {
        if let Some(path) = &self.places_path
            && let Err(error) = places::save(path, self.icons.places())
        {
            warn!(%error, "no se pudieron guardar los lugares de los íconos");
        }
    }

    /// Pone archivos en el portapapeles. Hace falta tener el teclado y una pulsación reciente.
    fn copy(&mut self, paths: Vec<PathBuf>, cut: bool) {
        let (Some(manager), Some(device)) = (&self.data_devices, &self.data_device) else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        let source =
            manager.create_copy_paste_source(&self.qh, [files::GNOME_FILES, files::URI_LIST, files::TEXT]);
        source.set_selection(device, self.serial);
        self.clip = Some((source, Clip { paths, cut }));
    }

    fn paste(&mut self, folder: PathBuf) {
        let Some(offer) = self
            .data_device
            .as_ref()
            .and_then(|device| device.data().selection_offer())
        else {
            return;
        };
        let mime = [files::GNOME_FILES, files::URI_LIST]
            .into_iter()
            .find(|mime| offer.with_mime_types(|offered| offered.iter().any(|other| other == mime)));
        let Some(mime) = mime else {
            return;
        };
        match offer.receive(mime.to_owned()) {
            Ok(pipe) => self.operate(Operation::Paste { folder, mime, pipe }),
            Err(error) => warn!(%error, "no se pudo pedir el portapapeles"),
        }
    }

    fn open_rename(&mut self, path: PathBuf) {
        let Some((output, _)) = &self.icons_panel else {
            return;
        };
        let Some(rename) = Rename::new(path) else {
            return;
        };
        let (width, height) = crate::rename::SIZE;
        // Sin anclar queda en el centro del monitor.
        let panel = self.panel(output, Layer::Top, "wlwm-rename");
        panel.layer.set_anchor(Anchor::empty());
        panel.layer.set_size(width, height);
        panel
            .layer
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        panel.layer.commit();
        self.renaming = Some(RenameBox {
            rename,
            panel,
            dirty: true,
        });
    }

    fn draw_rename(&mut self) {
        let Some(open) = &mut self.renaming else {
            return;
        };
        let content = &mut open.panel.content;
        if !open.dirty || !content.ready() {
            return;
        }
        open.dirty = false;
        let (width, height) = content.size();
        let node = open.rename.view(&self.skin, &self.texts, &mut self.fonts);
        let scene = Scene::new(node, (width as f32, height as f32), &mut self.fonts, None);
        if let Err(error) = content.show(scene, &mut self.fonts, &self.shm, &self.qh) {
            warn!(%error, "no se pudo dibujar el cuadro");
        }
    }

    fn rename_key(&mut self, key: Keysym, text: Option<&str>) {
        let Some(open) = &mut self.renaming else {
            return;
        };
        open.dirty = true;
        match key {
            Keysym::Escape => self.renaming = None,
            Keysym::Return | Keysym::KP_Enter => {
                let (path, name) = open.rename.accept();
                self.renaming = None;
                self.operate(Operation::Rename { path, name });
            }
            _ => open.rename.key(key, text, self.modifiers.ctrl),
        }
    }

    fn key(&mut self, key: Keysym, text: Option<&str>) {
        if self.renaming.is_some() {
            return self.rename_key(key, text);
        }
        if self.menu.is_some() {
            return self.menu_key(key);
        }
        let Some((_, icons)) = &self.icons_panel else {
            return;
        };
        let grid = self.grid(&icons.panel.content);
        let direction = match key {
            Keysym::Left => Direction::Left,
            Keysym::Right => Direction::Right,
            Keysym::Up => Direction::Up,
            Keysym::Down => Direction::Down,
            Keysym::Return | Keysym::KP_Enter => return self.open(self.icons.activate()),
            Keysym::a | Keysym::A if self.modifiers.ctrl => {
                self.icons.select_all();
                self.dirty = true;
                return;
            }
            Keysym::Escape => {
                self.icons.clear_selection();
                self.dirty = true;
                return;
            }
            Keysym::c | Keysym::C if self.modifiers.ctrl => {
                return self.copy(self.icons.selected_files(), false);
            }
            Keysym::x | Keysym::X if self.modifiers.ctrl => {
                return self.copy(self.icons.selected_files(), true);
            }
            Keysym::v | Keysym::V if self.modifiers.ctrl => {
                if let Some(folder) = self.folder.clone() {
                    self.paste(folder);
                }
                return;
            }
            Keysym::Delete => return self.operate(Operation::Trash(self.icons.selected_files())),
            Keysym::F2 => {
                if let Some(path) = self.icons.renamable() {
                    self.open_rename(path);
                }
                return;
            }
            _ => return,
        };
        self.icons.arrow(direction, self.modifiers.shift, grid);
        self.dirty = true;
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
        let icons = self
            .icons_panel
            .iter_mut()
            .flat_map(|(_, icons)| [&mut icons.panel.content, &mut icons.drawing]);
        let wallpapers = self
            .screens
            .iter_mut()
            .map(|screen| &mut screen.wallpaper.content);
        let menu = self.menu.iter_mut().map(|open| &mut open.panel.content);
        let renaming = self.renaming.iter_mut().map(|open| &mut open.panel.content);
        for content in icons.chain(wallpapers).chain(menu).chain(renaming) {
            if content.wl_surface() == surface {
                content.frame_done();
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

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.place_icons();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.screens.retain(|screen| screen.output != output);
        self.place_icons();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // Se fue el monitor.
        self.menu.take_if(|open| open.panel.layer == *layer);
        self.renaming.take_if(|open| open.panel.layer == *layer);
        self.screens.retain(|screen| screen.wallpaper.layer != *layer);
        if self
            .icons_panel
            .as_ref()
            .is_some_and(|(_, icons)| icons.panel.layer == *layer)
        {
            self.icons_panel = None;
        }
        self.place_icons();
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.resized(layer.wl_surface(), |content| content.resize(configure.new_size));
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat) {
        self.new_seat_device(qh, &seat);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        // Un lugar que ya estaba al arrancar no llama a `new_seat`.
        self.new_seat_device(qh, &seat);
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
            if let PointerEventKind::Enter { serial } = event.kind
                && let Some((_, Some(shape))) = &self.pointer
            {
                shape.set_shape(serial, Shape::Default);
            }
            if let PointerEventKind::Press { serial, .. } = event.kind {
                self.serial = serial;
            }
            if self.menu_pointer(event) {
                continue;
            }
            if let Some(open) = &self.renaming {
                // Un clic afuera lo cierra sin cambiar nada.
                let outside = open.panel.content.wl_surface() != &event.surface;
                if !(outside && matches!(event.kind, PointerEventKind::Press { .. })) {
                    continue;
                }
                self.renaming = None;
            }
            let Some((_, icons)) = &self.icons_panel else {
                continue;
            };
            if icons.panel.content.wl_surface() != &event.surface {
                continue;
            }
            let grid = self.grid(&icons.panel.content);
            let (scene, at) = (icons.drawing.scene(), event.position);
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.dirty |= self.icons.motion(Some(at), scene);
                }
                PointerEventKind::Leave { .. } => self.dirty |= self.icons.motion(None, scene),
                PointerEventKind::Press { time, button, .. } if button == BTN_LEFT => {
                    let target = scene.at(at).copied();
                    let delay = self.config.mouse.double_click;
                    let paths = self.icons.press(target, at, time, self.modifiers, delay);
                    self.dirty = true;
                    self.open(paths);
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    let target = scene.at(at).copied();
                    self.open_menu(target, at);
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    match self.icons.release(grid) {
                        Released::Moved => self.save_places(),
                        Released::Trash(paths) => self.operate(Operation::Trash(paths)),
                        Released::Nothing => {}
                    }
                    self.dirty = true;
                }
                PointerEventKind::Axis {
                    horizontal, vertical, ..
                } => {
                    self.dirty |= self.icons.wheel(horizontal.absolute + vertical.absolute, grid);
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
        self.key(event.keysym, event.utf8.as_deref());
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        // Mantener apretado Intro no abre lo mismo muchas veces.
        if !matches!(event.keysym, Keysym::Return | Keysym::KP_Enter) {
            self.key(event.keysym, event.utf8.as_deref());
        }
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
        };
    }
}

impl ActivationHandler for App {
    type RequestUdata = ();

    fn new_token(&mut self, token: String, _: &RequestData<()>) {
        // Los permisos llegan en el orden en que se piden.
        if let Some(action) = self.starting.pop_front() {
            self.start_now(action, Some(token));
        }
    }
}

impl DataDeviceHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        _: f64,
        _: f64,
        _: &WlSurface,
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    // Lo ofrecido se mira recién al pegar.
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
}

// Todavía no se arrastra entre el escritorio y otros programas.
impl DataOfferHandler for App {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}

    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl DataSourceHandler for App {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        mut pipe: WritePipe,
    ) {
        let Some((_, clip)) = self.clip.as_ref().filter(|(ours, _)| ours.inner() == source) else {
            return;
        };
        let data = clip.data(&mime);
        // Quien pide puede tardar en leer, o ser este mismo programa.
        std::thread::spawn(move || {
            if let Err(error) = std::io::Write::write_all(&mut pipe, data.as_bytes()) {
                warn!(%error, "no se pudo entregar el portapapeles");
            }
        });
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.clip.take_if(|(ours, _)| ours.inner() == source);
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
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
