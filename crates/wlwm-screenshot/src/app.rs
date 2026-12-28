//! Conexión con el compositor: capturar, elegir y ofrecer la imagen para pegar.

use std::{io::Write, path::PathBuf, sync::Arc};

use anyhow::{Context, anyhow, bail};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::{
        client::{
            Connection, EventQueue, QueueHandle, WEnum, event_created_child,
            globals::{GlobalList, registry_queue_init},
            protocol::{
                wl_buffer::{self, WlBuffer},
                wl_keyboard::WlKeyboard,
                wl_output::{Transform, WlOutput},
                wl_pointer::WlPointer,
                wl_seat::WlSeat,
                wl_shm::Format,
                wl_surface::WlSurface,
            },
        },
        protocols::{
            ext::{
                data_control::v1::client::{
                    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
                    ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
                    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
                    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
                },
                image_capture_source::v1::client::{
                    ext_image_capture_source_v1::{self, ExtImageCaptureSourceV1},
                    ext_output_image_capture_source_manager_v1::{
                        self, ExtOutputImageCaptureSourceManagerV1,
                    },
                },
                image_copy_capture::v1::client::{
                    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
                    ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1, Options},
                    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
                },
            },
            wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        },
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
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, raw::RawPool},
};
use tracing::{error, warn};
use wlwm_config::{ColorMode, Config};
use wlwm_theme::{Look, Mode, Skin};
use wlwm_ui::{Fonts, Globals, Image, Rect, ScaleHandler, Surface};

use crate::{
    i18n::Texts,
    shot::{self, Picture, Shot},
    view::View,
};

const PNG: &str = "image/png";
/// Menos que esto, en píxeles lógicos, es un clic y no una zona.
const SMALLEST: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Region,
    Monitor,
}

/// Una captura en curso.
struct Grab {
    session: ExtImageCopyCaptureSessionV1,
    size: (u32, u32),
    format: Option<Format>,
    buffer: Option<(RawPool, WlBuffer, ExtImageCopyCaptureFrameV1)>,
}

/// Superficie que tapa un monitor mientras se elige.
struct Overlay {
    // Va antes que `_layer`: se suelta primero, como pide el protocolo de escala.
    content: Surface<()>,
    _layer: LayerSurface,
}

struct Monitor {
    output: WlOutput,
    name: Option<String>,
    /// Lugar en el escritorio, en píxeles lógicos.
    place: Rect,
    grab: Option<Grab>,
    shot: Shot,
    image: Option<Image>,
    overlay: Option<Overlay>,
    dirty: bool,
}

pub struct App {
    globals: GlobalList,
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    seat: Option<WlSeat>,
    shm: Shm,
    qh: QueueHandle<Self>,
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    keyboard: Option<WlKeyboard>,
    config: Option<PathBuf>,
    texts: Texts,

    monitors: Vec<Monitor>,
    picking: Option<Pick>,
    /// Dónde empezó y dónde va la zona, en el escritorio.
    drag: Option<[(f32, f32); 2]>,
    /// Monitor que tiene el puntero.
    under: Option<usize>,
    /// Lo elegido, o `Some(None)` si se canceló.
    picked: Option<Option<Picked>>,
    failure: Option<anyhow::Error>,
    /// Otro programa copió algo: ya no hay nada que ofrecer.
    replaced: bool,
}

#[derive(Clone, Copy)]
enum Picked {
    Area(Rect),
    Monitor(usize),
}

impl App {
    pub fn connect(config: Option<PathBuf>) -> anyhow::Result<(Self, EventQueue<Self>)> {
        let connection = Connection::connect_to_env().context("no hay un compositor Wayland")?;
        let (globals, mut queue) =
            registry_queue_init(&connection).context("falló la conexión con el compositor")?;
        let qh = queue.handle();
        let mut app = Self {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            seat: None,
            shm: Shm::bind(&globals, &qh).context("falta wl_shm")?,
            globals,
            qh,
            pointer: None,
            keyboard: None,
            config,
            texts: Texts::from_env(),
            monitors: Vec::new(),
            picking: None,
            drag: None,
            under: None,
            picked: None,
            failure: None,
            replaced: false,
        };
        // Primero llegan los monitores y después lo que se sabe de cada uno.
        for _ in 0..2 {
            queue
                .roundtrip(&mut app)
                .context("se cortó la conexión con el compositor")?;
        }
        for output in app.outputs.outputs() {
            let info = app
                .outputs
                .info(&output)
                .context("falta la descripción de un monitor")?;
            let (Some((x, y)), Some((width, height))) = (info.logical_position, info.logical_size) else {
                continue;
            };
            app.monitors.push(Monitor {
                output,
                name: info.name,
                place: Rect::new(x as f32, y as f32, width as f32, height as f32),
                grab: None,
                shot: Shot::default(),
                image: None,
                overlay: None,
                dirty: false,
            });
        }
        if app.monitors.is_empty() {
            bail!("no hay ningún monitor encendido");
        }
        Ok((app, queue))
    }

    pub fn texts(&self) -> &Texts {
        &self.texts
    }

    /// Lo que ocupan todos los monitores.
    pub fn everything(&self) -> Rect {
        let places = self.monitors.iter().map(|monitor| monitor.place);
        places.reduce(union).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
    }

    pub fn picture(&self, area: Rect) -> Option<Picture> {
        let shots = self.monitors.iter().map(|monitor| (monitor.place, &monitor.shot));
        shot::compose(&shots.collect::<Vec<_>>(), area)
    }

    /// Atiende al compositor hasta que `done` lo diga.
    fn wait(
        &mut self,
        queue: &mut EventQueue<Self>,
        mut done: impl FnMut(&mut Self) -> bool,
    ) -> anyhow::Result<()> {
        loop {
            if let Some(failure) = self.failure.take() {
                return Err(failure);
            }
            if done(self) {
                return Ok(());
            }
            queue
                .blocking_dispatch(self)
                .context("se cortó la conexión con el compositor")?;
        }
    }

    /// Captura todos los monitores, sin el puntero.
    pub fn capture(&mut self, queue: &mut EventQueue<Self>) -> anyhow::Result<()> {
        let sources: ExtOutputImageCaptureSourceManagerV1 = self
            .globals
            .bind(&self.qh, 1..=1, Quiet)
            .context("el compositor no deja capturar monitores")?;
        let manager: ExtImageCopyCaptureManagerV1 = self
            .globals
            .bind(&self.qh, 1..=1, Quiet)
            .context("el compositor no deja capturar monitores")?;
        for (index, monitor) in self.monitors.iter_mut().enumerate() {
            let source = sources.create_source(&monitor.output, &self.qh, Quiet);
            let session = manager.create_session(&source, Options::empty(), &self.qh, Capture(index));
            source.destroy();
            monitor.grab = Some(Grab {
                session,
                size: (0, 0),
                format: None,
                buffer: None,
            });
        }
        self.wait(queue, |app| app.monitors.iter().all(|m| m.grab.is_none()))?;
        sources.destroy();
        manager.destroy();
        Ok(())
    }

    /// Llegó todo lo que hace falta para pedir el cuadro.
    fn ask_frame(&mut self, index: usize) -> anyhow::Result<()> {
        let Some(grab) = self.monitors.get_mut(index).and_then(|m| m.grab.as_mut()) else {
            return Ok(());
        };
        if let Some((_, buffer, frame)) = grab.buffer.take() {
            // Cambió el tamaño antes de capturar.
            frame.destroy();
            buffer.destroy();
        }
        let format = grab
            .format
            .context("el compositor no ofrece un formato de imagen conocido")?;
        let (width, height) = grab.size;
        let sides = i32::try_from(width).ok().zip(i32::try_from(height).ok());
        let (w, h) = sides
            .filter(|(w, h)| *w > 0 && *h > 0 && w.checked_mul(*h).is_some_and(|area| area <= i32::MAX / 4))
            .context("el monitor tiene un tamaño imposible")?;
        let mut pool = RawPool::new(w as usize * h as usize * 4, &self.shm).context("falta memoria")?;
        let buffer = pool.create_buffer(0, w, h, w * 4, format, Quiet, &self.qh);
        let frame = grab.session.create_frame(&self.qh, Capture(index));
        frame.attach_buffer(&buffer);
        frame.damage_buffer(0, 0, w, h);
        frame.capture();
        grab.buffer = Some((pool, buffer, frame));
        Ok(())
    }

    fn captured(&mut self, index: usize) {
        let Some(monitor) = self.monitors.get_mut(index) else {
            return;
        };
        let Some(mut grab) = monitor.grab.take() else {
            return;
        };
        if let Some((mut pool, buffer, frame)) = grab.buffer.take() {
            let (width, height) = grab.size;
            monitor.shot = Shot {
                pixels: pool.mmap().to_vec(),
                width,
                height,
            };
            frame.destroy();
            buffer.destroy();
        }
        grab.session.destroy();
    }

    pub fn choose_area(&mut self, queue: &mut EventQueue<Self>) -> anyhow::Result<Option<Rect>> {
        for monitor in &mut self.monitors {
            monitor.image = monitor.shot.image();
        }
        Ok(match self.choose(queue, Pick::Region)? {
            Some(Picked::Area(area)) => Some(area),
            _ => None,
        })
    }

    pub fn choose_monitor(&mut self, queue: &mut EventQueue<Self>) -> anyhow::Result<Option<String>> {
        Ok(match self.choose(queue, Pick::Monitor)? {
            Some(Picked::Monitor(index)) => self.monitors.get(index).and_then(|m| m.name.clone()),
            _ => None,
        })
    }

    fn choose(&mut self, queue: &mut EventQueue<Self>, pick: Pick) -> anyhow::Result<Option<Picked>> {
        let compositor = CompositorState::bind(&self.globals, &self.qh).context("falta wl_compositor")?;
        let layers =
            LayerShell::bind(&self.globals, &self.qh).context("el compositor no soporta wlr-layer-shell")?;
        let ui = Globals::bind(&self.globals, &self.qh);
        let skin = self.skin();
        let mut fonts = Fonts::new(&skin.fonts);
        self.picking = Some(pick);
        for monitor in &mut self.monitors {
            let surface = compositor.create_surface(&self.qh);
            let content = Surface::new(surface.clone(), &ui, &self.qh);
            let name = Some("wlwm-screenshot");
            let layer =
                layers.create_layer_surface(&self.qh, surface, Layer::Overlay, name, Some(&monitor.output));
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            layer.commit();
            monitor.overlay = Some(Overlay {
                content,
                _layer: layer,
            });
            monitor.dirty = true;
        }
        self.wait(queue, |app| {
            app.draw(&skin, &mut fonts);
            app.picked.is_some()
        })?;
        for monitor in &mut self.monitors {
            monitor.overlay = None;
            monitor.image = None;
        }
        self.picking = None;
        // Que desaparezca ya: lo que sigue puede tardar.
        queue
            .roundtrip(self)
            .context("se cortó la conexión con el compositor")?;
        Ok(self.picked.take().flatten())
    }

    fn skin(&self) -> Skin {
        let config = self.config.as_deref().map_or_else(Config::default, |path| {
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
        Skin::load(&config.appearance.skin, look, &wlwm_theme::folders())
            .inspect_err(|error| error!(%error, "no se pudo usar la skin"))
            .unwrap_or_else(|_| Skin::builtin(look))
    }

    fn area(&self) -> Option<Rect> {
        self.drag.map(|[from, to]| between(from, to))
    }

    fn draw(&mut self, skin: &Skin, fonts: &mut Fonts) {
        let area = match self.picking {
            Some(Pick::Monitor) => self.under.and_then(|index| Some(self.monitors.get(index)?.place)),
            _ => self.area(),
        };
        let hint = match self.picking {
            Some(Pick::Monitor) => Some(self.texts.monitor.as_str()),
            // Mientras se arrastra taparía lo que se quiere capturar.
            _ => Some(self.texts.region.as_str()).filter(|_| self.drag.is_none()),
        };
        for monitor in &mut self.monitors {
            let Some(overlay) = &mut monitor.overlay else {
                continue;
            };
            if !monitor.dirty || !overlay.content.ready() {
                continue;
            }
            monitor.dirty = false;
            let place = monitor.place;
            let inside = area.map(|area| Rect {
                x: area.x - place.x,
                y: area.y - place.y,
                ..area
            });
            let scale = monitor.shot.width as f32 / place.width;
            let measure = area.filter(|_| scale > 0.0).map(|area| {
                let side = |length: f32| (length * scale).round() as u32;
                (side(area.width), side(area.height))
            });
            let view = View {
                skin,
                image: monitor.image.as_ref(),
                area: inside,
                measure,
                hint,
            };
            let scene = view.scene(overlay.content.size(), fonts);
            if let Err(error) = overlay.content.show(scene, fonts, &self.shm, &self.qh) {
                warn!(%error, "no se pudo dibujar");
            }
        }
    }

    fn redraw(&mut self) {
        for monitor in &mut self.monitors {
            monitor.dirty = true;
        }
    }

    fn overlay(&mut self, surface: &WlSurface) -> Option<(&mut Overlay, &mut bool)> {
        self.monitors.iter_mut().find_map(|monitor| {
            let overlay = monitor.overlay.as_mut()?;
            (overlay.content.wl_surface() == surface).then_some((overlay, &mut monitor.dirty))
        })
    }

    /// Ofrece `data` para pegar hasta que otro programa copie algo.
    pub fn offer(&mut self, queue: &mut EventQueue<Self>, data: Vec<u8>) -> anyhow::Result<()> {
        self.monitors.clear();
        let manager: ExtDataControlManagerV1 = self
            .globals
            .bind(&self.qh, 1..=1, Quiet)
            .context("el compositor no deja copiar la captura")?;
        let seat = self.seat.clone().context("no hay teclado ni mouse")?;
        let source = manager.create_data_source(&self.qh, Offered(data.into()));
        source.offer(PNG.into());
        let device = manager.get_data_device(&seat, &self.qh, Quiet);
        device.set_selection(Some(&source));
        self.wait(queue, |app| app.replaced)?;
        source.destroy();
        device.destroy();
        Ok(())
    }

    fn key(&mut self, keysym: Keysym) {
        let picked = match (keysym, self.picking) {
            (Keysym::Escape, Some(_)) => None,
            (Keysym::Return | Keysym::KP_Enter, Some(Pick::Region)) => Some(Picked::Area(self.everything())),
            (Keysym::Return | Keysym::KP_Enter, Some(Pick::Monitor)) => match self.under {
                Some(index) => Some(Picked::Monitor(index)),
                None => return,
            },
            _ => return,
        };
        self.picked.get_or_insert(picked);
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (left, top) = (a.x.min(b.x), a.y.min(b.y));
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    Rect::new(left, top, right - left, bottom - top)
}

/// La zona entre dos esquinas, sin importar cuál se marcó primero.
fn between(from: (f32, f32), to: (f32, f32)) -> Rect {
    let (left, top) = (from.0.min(to.0), from.1.min(to.1));
    Rect::new(left, top, (from.0 - to.0).abs(), (from.1 - to.1).abs())
}

/// Objetos que no mandan nada que importe.
struct Quiet;

macro_rules! quiet {
    ($($interface:ident: $events:ident),*) => {$(
        impl Dispatch2<$interface, App> for Quiet {
            fn event(
                &self,
                _: &mut App,
                _: &$interface,
                _: $events::Event,
                _: &Connection,
                _: &QueueHandle<App>,
            ) {
            }
        }
    )*};
}

quiet!(
    WlBuffer: wl_buffer,
    ExtOutputImageCaptureSourceManagerV1: ext_output_image_capture_source_manager_v1,
    ExtImageCaptureSourceV1: ext_image_capture_source_v1,
    ExtImageCopyCaptureManagerV1: ext_image_copy_capture_manager_v1,
    ExtDataControlManagerV1: ext_data_control_manager_v1,
    ExtDataControlOfferV1: ext_data_control_offer_v1
);

impl Dispatch2<ExtDataControlDeviceV1, App> for Quiet {
    fn event(
        &self,
        _: &mut App,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        // Lo que copian los demás no interesa.
        if let ext_data_control_device_v1::Event::Selection { id: Some(offer) }
        | ext_data_control_device_v1::Event::PrimarySelection { id: Some(offer) } = event
        {
            offer.destroy();
        }
    }

    event_created_child!(App, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, Quiet)
    ]);
}

/// La imagen que se puede pegar.
struct Offered(Arc<[u8]>);

impl Dispatch2<ExtDataControlSourceV1, App> for Offered {
    fn event(
        &self,
        app: &mut App,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { fd, .. } => {
                let data = self.0.clone();
                // Quien pega puede leer despacio.
                std::thread::spawn(move || {
                    if let Err(error) = std::fs::File::from(fd).write_all(&data) {
                        warn!(%error, "no se terminó de pegar la captura");
                    }
                });
            }
            ext_data_control_source_v1::Event::Cancelled => app.replaced = true,
            _ => {}
        }
    }
}

/// Captura del monitor con este número.
struct Capture(usize);

impl Dispatch2<ExtImageCopyCaptureSessionV1, App> for Capture {
    fn event(
        &self,
        app: &mut App,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        let grab = app.monitors.get_mut(self.0).and_then(|m| m.grab.as_mut());
        let Some(grab) = grab else {
            return;
        };
        match event {
            Event::BufferSize { width, height } => grab.size = (width, height),
            Event::ShmFormat {
                format: WEnum::Value(format @ (Format::Xrgb8888 | Format::Argb8888)),
            } => grab.format = Some(format),
            Event::Done => {
                if let Err(error) = app.ask_frame(self.0) {
                    app.failure = Some(error);
                }
            }
            Event::Stopped => app.failure = Some(anyhow!("el compositor cortó la captura")),
            _ => {}
        }
    }
}

impl Dispatch2<ExtImageCopyCaptureFrameV1, App> for Capture {
    fn event(
        &self,
        app: &mut App,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Ready => app.captured(self.0),
            ext_image_copy_capture_frame_v1::Event::Failed { reason } => {
                app.failure = Some(anyhow!("el compositor no pudo capturar: {reason:?}"));
            }
            _ => {}
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        // Se desconectó el monitor, o se bloqueó la pantalla.
        self.picked.get_or_insert(None);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some((overlay, dirty)) = self.overlay(layer.wl_surface()) {
            overlay.content.resize(configure.new_size);
            *dirty = true;
        }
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
        if let Some((overlay, dirty)) = self.overlay(surface) {
            overlay.content.set_integer_scale(scale);
            *dirty = true;
        }
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some((overlay, _)) = self.overlay(surface) {
            overlay.content.frame_done();
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl ScaleHandler for App {
    fn scale_changed(&mut self, surface: &WlSurface, scale: f64) {
        if let Some((overlay, dirty)) = self.overlay(surface) {
            overlay.content.set_scale(scale);
            *dirty = true;
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.seat.get_or_insert(seat);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        self.seat.get_or_insert_with(|| seat.clone());
        match capability {
            Capability::Pointer if self.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                    let shapes = CursorShapeManager::bind(&self.globals, qh).ok();
                    let shape = shapes.map(|shapes| shapes.get_shape_device(&pointer, qh));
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
            let found = self.monitors.iter().position(|monitor| {
                let overlay = monitor.overlay.as_ref();
                overlay.is_some_and(|overlay| overlay.content.wl_surface() == &event.surface)
            });
            let Some(index) = found else {
                continue;
            };
            // Al arrastrar, la posición sigue siendo la del primer monitor aunque se pase a otro.
            let place = self.monitors[index].place;
            let at = (
                place.x + event.position.0 as f32,
                place.y + event.position.1 as f32,
            );
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    if let Some((_, Some(shape))) = &self.pointer {
                        shape.set_shape(serial, Shape::Crosshair);
                    }
                    self.under = Some(index);
                    self.redraw();
                }
                PointerEventKind::Leave { .. } => {
                    self.under = self.under.filter(|under| *under != index);
                    self.redraw();
                }
                PointerEventKind::Motion { .. } => {
                    if let Some(drag) = &mut self.drag {
                        drag[1] = at;
                        self.redraw();
                    }
                }
                PointerEventKind::Press { button: BTN_LEFT, .. } => match self.picking {
                    Some(Pick::Region) => {
                        self.drag = Some([at, at]);
                        self.redraw();
                    }
                    Some(Pick::Monitor) => {
                        self.picked.get_or_insert(Some(Picked::Monitor(index)));
                    }
                    None => {}
                },
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    let area = self.area().map(|area| area.intersection(self.everything()));
                    self.drag = None;
                    self.redraw();
                    if let Some(area) = area
                        && area.width >= SMALLEST
                        && area.height >= SMALLEST
                    {
                        self.picked.get_or_insert(Some(Picked::Area(area)));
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
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(event.keysym);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_can_be_drawn_in_any_direction() {
        let area = Rect::new(10.0, 20.0, 30.0, 5.0);
        assert_eq!(between((10.0, 20.0), (40.0, 25.0)), area);
        assert_eq!(between((40.0, 20.0), (10.0, 25.0)), area);
        assert_eq!(between((40.0, 25.0), (10.0, 20.0)), area);
    }

    #[test]
    fn everything_covers_all_the_monitors() {
        let (a, b) = (Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(10.0, -5.0, 4.0, 8.0));
        assert_eq!(union(a, b), Rect::new(0.0, -5.0, 14.0, 15.0));
    }
}
