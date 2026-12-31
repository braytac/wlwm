//! Backend de hardware: wlwm como única sesión gráfica, sobre KMS, GBM, libinput y libseat.
//!
//! Usa una sola GPU, la principal del asiento (ADR 0007).

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::{
            Fourcc,
            dmabuf::Dmabuf,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmEvent, DrmEventMetadata, DrmEventTime, DrmNode,
            compositor::{FrameFlags, PrimaryPlaneElement},
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLContext, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{ImportDma, gles::GlesRenderer},
        session::{
            Event as SessionEvent, Session,
            libseat::{LibSeatSession, LibSeatSessionNotifier},
        },
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    desktop::utils::OutputPresentationFeedback,
    input::keyboard::LedState,
    output::{Mode, Output, PhysicalProperties},
    reexports::{
        calloop::EventLoop,
        drm::control::{Mode as DrmMode, ModeTypeFlags, connector, crtc},
        input::{AccelProfile, Device as InputDevice, DeviceCapability, Libinput},
        rustix::fs::OFlags,
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind as PresentationKind,
    },
    utils::{Clock, DeviceFd, Monotonic, Time},
    wayland::presentation::Refresh,
};
use smithay_drm_extras::drm_scanner::DrmScanner;
use tracing::{debug, error, info, warn};
use wlwm_config::{Config, Mode as WantedMode};

use crate::{
    Backend, Connected, Rendered, Wlwm,
    cursor::Cursors,
    paint::solid,
    render::{self, Shown},
    state::frame_time,
};

type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;
type Feedback = Option<OutputPresentationFeedback>;
type Manager = DrmOutputManager<Allocator, Exporter, Feedback, DrmDeviceFd>;
type Surface = DrmOutput<Allocator, Exporter, Feedback, DrmDeviceFd>;

/// Formatos de la pantalla en orden de preferencia.
const FORMATS: [Fourcc; 2] = [Fourcc::Xrgb8888, Fourcc::Argb8888];

/// Cuánto se espera a que la pantalla quede libre: la de inicio de sesión puede tenerla todavía.
const TAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Cada cuánto se vuelve a probar.
const TAKE_RETRY: Duration = Duration::from_millis(250);

struct Monitor {
    connector: connector::Handle,
    mode: DrmMode,
    output: Output,
    surface: Surface,
}

struct Hardware {
    session: LibSeatSession,
    // Las superficies se sueltan antes que el dispositivo que las creó.
    monitors: HashMap<crtc::Handle, Monitor>,
    manager: Manager,
    scanner: DrmScanner,
    renderer: GlesRenderer,
    cursors: Cursors,
    devices: Vec<InputDevice>,
    leds: LedState,
    clock: Clock<Monotonic>,
}

/// Único dueño del hardware: las fuentes de eventos guardan referencias débiles. Así, al salir,
/// las pantallas se liberan antes de que se cierre la sesión.
struct DrmBackend(Rc<RefCell<Hardware>>);

/// Toma la sesión y las pantallas, y hace que `state` dibuje en ellas.
pub fn init(event_loop: &EventLoop<'static, Wlwm>, state: &mut Wlwm) -> anyhow::Result<()> {
    let (session, session_events, drm, drm_events) = take_gpu()?;
    let seat = session.seat();
    let udev = UdevBackend::new(&seat).context("no se pudieron listar las GPU")?;
    let device_id = drm.device_id();
    let mut hardware = Hardware::new(drm, session.clone(), state)?;

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| anyhow!("libinput no pudo usar el asiento {seat}"))?;
    let input_events = LibinputInputBackend::new(libinput.clone());

    state.notice_renderer(&mut hardware.renderer);
    state.enable_dmabuf(&hardware.renderer);
    hardware.sync_monitors(state);
    if hardware.monitors.is_empty() {
        warn!("no hay ningún monitor conectado; se espera a que aparezca uno");
    }
    let hardware = Rc::new(RefCell::new(hardware));

    let handle = event_loop.handle();
    let shared = Rc::downgrade(&hardware);
    handle
        .insert_source(input_events, move |event, _, state| {
            let Some(shared) = shared.upgrade() else {
                return;
            };
            match &event {
                InputEvent::DeviceAdded { device } => shared.borrow_mut().add_device(device, &state.config),
                InputEvent::DeviceRemoved { device } => {
                    shared.borrow_mut().devices.retain(|other| other != device);
                }
                _ => {}
            }
            state.process_input(event);
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudieron recibir los eventos de teclado y mouse")?;

    let shared = Rc::downgrade(&hardware);
    handle
        .insert_source(drm_events, move |event, metadata, state| match event {
            DrmEvent::VBlank(crtc) => {
                let output = shared
                    .upgrade()
                    .and_then(|hardware| hardware.borrow_mut().frame_done(crtc, metadata.as_ref()));
                if let Some(output) = output {
                    state.frame_shown(&output);
                }
            }
            DrmEvent::Error(error) => error!(%error, "falló la GPU"),
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudieron recibir los eventos de la GPU")?;

    let shared = Rc::downgrade(&hardware);
    handle
        .insert_source(udev, move |event, _, state| match event {
            UdevEvent::Changed { device_id: id } if id == device_id => {
                if let Some(hardware) = shared.upgrade() {
                    hardware.borrow_mut().sync_monitors(state);
                }
                state.queue_redraw();
            }
            UdevEvent::Removed { device_id: id } if id == device_id => {
                error!("se desconectó la GPU");
                state.stop();
            }
            UdevEvent::Added { path, .. } => info!(?path, "se ignora otra GPU: wlwm usa una sola"),
            _ => {}
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudo vigilar la conexión de monitores")?;

    let shared = Rc::downgrade(&hardware);
    handle
        .insert_source(session_events, move |event, (), state| match event {
            SessionEvent::PauseSession => {
                debug!("la sesión pasó a segundo plano");
                libinput.suspend();
                if let Some(hardware) = shared.upgrade() {
                    hardware.borrow_mut().manager.pause();
                }
                state.reset_frames();
            }
            SessionEvent::ActivateSession => {
                debug!("la sesión volvió a primer plano");
                if libinput.resume().is_err() {
                    error!("no se pudo recuperar el teclado ni el mouse");
                }
                if let Some(hardware) = shared.upgrade() {
                    hardware.borrow_mut().resume(state);
                }
                state.reset_frames();
                state.queue_redraw();
            }
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudieron recibir los cambios de sesión")?;

    state.set_backend(Box::new(DrmBackend(hardware)));
    Ok(())
}

type Taken = (
    LibSeatSession,
    LibSeatSessionNotifier,
    DrmDevice,
    DrmDeviceNotifier,
);

/// Toma la sesión y la GPU.
///
/// LightDM, por ejemplo, abre la sesión en una terminal virtual nueva y recién después cambia a
/// ella: hasta entonces la GPU es de la pantalla de inicio de sesión.
fn take_gpu() -> anyhow::Result<Taken> {
    let deadline = Instant::now() + TAKE_TIMEOUT;
    // Antes de pedir la sesión: seatd la ata a la terminal que esté a la vista en ese momento.
    wait_for_terminal(deadline);
    loop {
        // Una sesión nueva en cada intento, por si la anterior quedó atada a otra terminal.
        let (mut session, session_events) = LibSeatSession::new().context(
            "no se pudo tomar la sesión; hace falta logind o seatd, y estar en una terminal virtual",
        )?;
        let seat = session.seat();
        match open_gpu(&mut session, &seat) {
            Ok((drm, drm_events)) => return Ok((session, session_events, drm, drm_events)),
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(error) => debug!(%error, "la GPU todavía no está libre"),
        }
        thread::sleep(TAKE_RETRY);
    }
}

/// Espera a que esté a la vista la terminal virtual de esta sesión, si se sabe cuál es.
fn wait_for_terminal(deadline: Instant) {
    let Ok(own) = std::env::var("XDG_VTNR") else {
        return;
    };
    let hidden = || {
        std::fs::read_to_string("/sys/class/tty/tty0/active")
            .is_ok_and(|active| is_other_terminal(&own, &active))
    };
    if !hidden() {
        return;
    }
    info!(terminal = %own, "se espera a que la terminal de la sesión esté a la vista");
    while hidden() && Instant::now() < deadline {
        thread::sleep(TAKE_RETRY);
    }
}

/// `own` es un número, como en `XDG_VTNR`; `active` un nombre, como `tty7`.
fn is_other_terminal(own: &str, active: &str) -> bool {
    let active = active
        .trim()
        .strip_prefix("tty")
        .and_then(|number| number.parse::<u32>().ok());
    matches!((own.parse::<u32>(), active), (Ok(own), Some(active)) if own != 0 && own != active)
}

/// Abre la GPU principal del asiento o, si no se puede, la primera que sirva.
fn open_gpu(session: &mut LibSeatSession, seat: &str) -> anyhow::Result<(DrmDevice, DrmDeviceNotifier)> {
    let first = primary_gpu(seat).context("no se pudo buscar la GPU principal")?;
    let mut paths: Vec<PathBuf> = first.into_iter().collect();
    for path in all_gpus(seat).context("no se pudieron listar las GPU")? {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let mut open = |path: &Path| -> anyhow::Result<_> {
        let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        let fd = session.open(path, flags)?;
        Ok(DrmDevice::new(DrmDeviceFd::new(DeviceFd::from(fd)), true)?)
    };
    for path in &paths {
        match open(path) {
            Ok(device) => {
                info!(?path, "usando esta GPU");
                return Ok(device);
            }
            Err(error) => warn!(%error, ?path, "no se pudo usar esta GPU"),
        }
    }
    bail!("no hay ninguna GPU que se pueda usar en el asiento {seat}")
}

fn open_renderer(fd: &DrmDeviceFd) -> anyhow::Result<(GbmDevice<DrmDeviceFd>, GlesRenderer)> {
    let gbm = GbmDevice::new(fd.clone()).context("no se pudo iniciar GBM")?;
    // SAFETY: `gbm` es un dispositivo válido y EGL conserva su propia referencia.
    let display = unsafe { EGLDisplay::new(gbm.clone()) }.context("no se pudo iniciar EGL")?;
    let context = EGLContext::new(&display).context("no se pudo crear el contexto de dibujo")?;
    // SAFETY: el contexto es nuevo y no se activa en ningún otro hilo.
    let renderer = unsafe { GlesRenderer::new(context) }.context("no se pudo iniciar OpenGL ES")?;
    Ok((gbm, renderer))
}

impl Hardware {
    fn new(drm: DrmDevice, session: LibSeatSession, state: &mut Wlwm) -> anyhow::Result<Self> {
        let fd = drm.device_fd().clone();
        let (gbm, renderer) = match open_renderer(&fd) {
            Ok(both) => both,
            Err(error) => {
                let error = format!("{error:#}");
                warn!(
                    error,
                    forced_cpu = state.engine.forced,
                    "se prueba dibujar del otro modo"
                );
                // SAFETY: se está arrancando y wlwm no abrió ningún hilo; los que haya abierto
                // Mesa terminaron con el contexto que falló.
                unsafe { state.engine.switch() };
                open_renderer(&fd)?
            }
        };
        let formats = renderer.egl_context().dmabuf_render_formats().clone();

        let allocator = Allocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
        let exporter = Exporter::new(gbm.clone(), DrmNode::from_file(&fd).ok().into());
        Ok(Self {
            session,
            monitors: HashMap::new(),
            manager: DrmOutputManager::new(drm, allocator, exporter, Some(gbm), FORMATS, formats),
            scanner: DrmScanner::new(),
            renderer,
            cursors: Cursors::from_env(),
            devices: Vec::new(),
            leds: LedState::default(),
            clock: Clock::new(),
        })
    }

    /// Deja encendidos los monitores conectados que la configuración no apaga, cada uno en el
    /// modo que corresponde.
    fn sync_monitors(&mut self, state: &mut Wlwm) {
        if !self.manager.device().is_active() {
            return;
        }
        if let Err(error) = self.scanner.scan_connectors(self.manager.device()) {
            warn!(%error, "no se pudieron consultar los monitores");
            return;
        }
        let wanted: HashMap<_, _> = self
            .scanner
            .crtcs()
            .filter(|(connector, _)| connector.state() == connector::State::Connected)
            .filter_map(|(connector, crtc)| {
                let config = state.config.output(&connector_name(connector));
                if config.is_some_and(|config| !config.enabled) {
                    return None;
                }
                let mode = choose_mode(connector.modes(), config.and_then(|config| config.mode))?;
                Some((crtc, (connector.clone(), mode)))
            })
            .collect();

        let gone: Vec<_> = self
            .monitors
            .iter()
            .filter(|(crtc, monitor)| {
                wanted
                    .get(crtc)
                    .is_none_or(|(connector, _)| connector.handle() != monitor.connector)
            })
            .map(|(crtc, _)| *crtc)
            .collect();
        for monitor in gone.iter().filter_map(|crtc| self.monitors.remove(crtc)) {
            info!(monitor = monitor.output.name(), "se quitó un monitor");
            state.remove_output(&monitor.output);
        }

        // En el orden de los conectores, para que la ubicación no cambie de un arranque a otro.
        let mut wanted: Vec<_> = wanted.into_iter().collect();
        wanted.sort_by_key(|(_, (connector, _))| (connector.interface() as u32, connector.interface_id()));
        for (crtc, (connector, mode)) in wanted {
            match self.monitors.get_mut(&crtc) {
                None => self.add_monitor(state, crtc, &connector, mode),
                Some(monitor) if monitor.mode != mode => {
                    let elements = DrmOutputRenderElements::<GlesRenderer, Shown>::default();
                    if let Err(error) = monitor.surface.use_mode(mode, &mut self.renderer, &elements) {
                        warn!(%error, monitor = monitor.output.name(), "se mantiene el modo anterior");
                        continue;
                    }
                    monitor.mode = mode;
                    let output = monitor.output.clone();
                    state.set_output_mode(&output, Mode::from(mode));
                }
                Some(_) => {}
            }
        }
    }

    fn add_monitor(
        &mut self,
        state: &mut Wlwm,
        crtc: crtc::Handle,
        connector: &connector::Info,
        mode: DrmMode,
    ) {
        let name = connector_name(connector);
        let (width, height) = connector.size().unwrap_or_default();
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (width as i32, height as i32).into(),
                subpixel: connector.subpixel().into(),
                make: "Unknown".into(),
                model: name.clone(),
                serial_number: String::new(),
            },
        );
        for other in connector.modes() {
            output.add_mode(Mode::from(*other));
        }
        output.change_current_state(Some(Mode::from(mode)), None, None, None);
        if let Some(preferred) = choose_mode(connector.modes(), None) {
            output.set_preferred(Mode::from(preferred));
        }
        let surface = self.manager.lock().initialize_output(
            crtc,
            mode,
            &[connector.handle()],
            &output,
            None,
            &mut self.renderer,
            &DrmOutputRenderElements::<GlesRenderer, Shown>::default(),
        );
        let surface = match surface {
            Ok(surface) => surface,
            Err(error) => {
                error!(%error, monitor = name, "no se pudo encender un monitor");
                return;
            }
        };
        let (width, height) = mode.size();
        info!(
            monitor = name,
            width,
            height,
            hz = mode.vrefresh(),
            "monitor encendido"
        );
        state.add_output(&output);
        self.monitors.insert(
            crtc,
            Monitor {
                connector: connector.handle(),
                mode,
                output,
                surface,
            },
        );
    }

    fn resume(&mut self, state: &mut Wlwm) {
        // Otro programa pudo haber cambiado todo: se parte de las pantallas apagadas.
        if let Err(error) = self.manager.lock().activate(true) {
            error!(%error, "no se pudo recuperar la GPU");
            return;
        }
        self.sync_monitors(state);
    }

    /// El último cuadro enviado a `crtc` ya se ve. Devuelve su monitor.
    fn frame_done(&mut self, crtc: crtc::Handle, metadata: Option<&DrmEventMetadata>) -> Option<Output> {
        let monitor = self.monitors.get_mut(&crtc)?;
        match monitor.surface.frame_submitted() {
            Ok(Some(Some(mut feedback))) => {
                let time = metadata.and_then(|metadata| match metadata.time {
                    DrmEventTime::Monotonic(time) if !time.is_zero() => Some(Time::<Monotonic>::from(time)),
                    _ => None,
                });
                let mut kind = PresentationKind::Vsync;
                if time.is_some() {
                    kind |= PresentationKind::HwClock | PresentationKind::HwCompletion;
                }
                feedback.presented(
                    time.unwrap_or_else(|| self.clock.now()),
                    Refresh::fixed(frame_time(&monitor.output)),
                    metadata.map_or(0, |metadata| metadata.sequence.into()),
                    kind,
                );
            }
            Ok(_) => {}
            Err(error) => warn!(%error, "no se pudo confirmar un cuadro"),
        }
        Some(monitor.output.clone())
    }

    fn render(&mut self, state: &mut Wlwm, output: &Output) -> anyhow::Result<Rendered> {
        if !self.manager.device().is_active() {
            return Ok(Rendered::Skipped);
        }
        let Some(monitor) = self.monitors.values_mut().find(|m| m.output == *output) else {
            return Ok(Rendered::Skipped);
        };
        let background = solid(state.skin().colors.desktop_background);
        self.cursors.set_themes(&state.skin().themes.cursor);
        let elements = render::elements(
            &mut self.renderer,
            state,
            output,
            render::Cursor::All(&mut self.cursors),
        )?;
        let frame =
            monitor
                .surface
                .render_frame(&mut self.renderer, &elements, background, FrameFlags::DEFAULT)?;
        if frame.is_empty {
            state.presentation_feedback(output).presented(
                self.clock.now(),
                Refresh::fixed(frame_time(output)),
                0,
                PresentationKind::empty(),
            );
            return Ok(Rendered::Done);
        }
        if frame.needs_sync()
            && let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element
        {
            element.sync.wait()?;
        }
        drop(frame);
        monitor
            .surface
            .queue_frame(Some(state.presentation_feedback(output)))?;
        Ok(Rendered::Pending)
    }

    fn add_device(&mut self, device: &InputDevice, config: &Config) {
        let mut device = device.clone();
        configure_device(&mut device, config);
        device.led_update(self.leds.into());
        self.devices.push(device);
    }
}

impl Backend for DrmBackend {
    fn render(&mut self, state: &mut Wlwm, output: &Output) -> Rendered {
        let result = self.0.borrow_mut().render(state, output);
        result.unwrap_or_else(|error| {
            error!(%error, monitor = output.name(), "no se pudo dibujar el cuadro");
            Rendered::Done
        })
    }

    fn configure(&mut self, state: &mut Wlwm) {
        let mut hardware = self.0.borrow_mut();
        for device in &mut hardware.devices {
            configure_device(device, &state.config);
        }
        hardware.sync_monitors(state);
    }

    fn connected(&self) -> Vec<Connected> {
        let hardware = self.0.borrow();
        let mut found: Vec<_> = hardware
            .scanner
            .crtcs()
            .map(|(connector, _)| connector)
            .filter(|connector| connector.state() == connector::State::Connected)
            .collect();
        found.sort_by_key(|connector| (connector.interface() as u32, connector.interface_id()));
        found
            .into_iter()
            .map(|connector| {
                let mut modes = connector.modes().to_vec();
                modes.sort_by_key(|mode| !mode.mode_type().contains(ModeTypeFlags::PREFERRED));
                let modes = modes.into_iter().map(|mode| {
                    let (width, height) = mode.size();
                    let refresh = f64::from(Mode::from(mode).refresh) / 1000.0;
                    WantedMode {
                        width,
                        height,
                        refresh: Some(refresh),
                    }
                });
                Connected {
                    name: connector_name(connector),
                    modes: modes.collect(),
                }
            })
            .collect()
    }

    fn turn_off(&mut self) {
        for monitor in self.0.borrow_mut().monitors.values_mut() {
            if let Err(error) = monitor.surface.with_compositor(|compositor| compositor.clear()) {
                warn!(%error, monitor = monitor.output.name(), "no se pudo apagar un monitor");
            }
        }
    }

    fn with_renderer(&mut self, state: &mut Wlwm, draw: crate::state::Drawing) {
        let hardware = &mut *self.0.borrow_mut();
        hardware.cursors.set_themes(&state.skin().themes.cursor);
        draw(&mut hardware.renderer, state, Some(&mut hardware.cursors));
    }

    fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.0.borrow_mut().renderer.import_dmabuf(dmabuf, None).is_ok()
    }

    fn change_vt(&mut self, vt: i32) {
        if let Err(error) = self.0.borrow_mut().session.change_vt(vt) {
            warn!(%error, vt, "no se pudo cambiar de terminal");
        }
    }

    fn update_leds(&mut self, leds: LedState) {
        let mut hardware = self.0.borrow_mut();
        hardware.leds = leds;
        for device in &mut hardware.devices {
            device.led_update(leds.into());
        }
    }
}

/// Nombre del conector, como `HDMI-A-1`.
fn connector_name(connector: &connector::Info) -> String {
    format!("{}-{}", connector.interface().as_str(), connector.interface_id())
}

/// El modo que pide la configuración o, si no existe, el que prefiere el monitor.
fn choose_mode(modes: &[DrmMode], wanted: Option<WantedMode>) -> Option<DrmMode> {
    let hertz = |mode: &DrmMode| f64::from(Mode::from(*mode).refresh) / 1000.0;
    if let Some(wanted) = wanted {
        let found = modes
            .iter()
            .filter(|mode| mode.size() == (wanted.width, wanted.height))
            .min_by(|a, b| {
                let distance = |mode| wanted.refresh.map_or(-hertz(mode), |hz| (hertz(mode) - hz).abs());
                distance(a).total_cmp(&distance(b))
            });
        if found.is_some() {
            return found.copied();
        }
        warn!(?wanted, "el monitor no tiene ese modo; se usa su preferido");
    }
    modes
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| modes.first())
        .copied()
}

/// Cada ajuste vale solo para los dispositivos que lo admiten; en los demás no pasa nada.
fn configure_device(device: &mut InputDevice, config: &Config) {
    if !device.has_capability(DeviceCapability::Pointer) {
        return;
    }
    let touchpad = device.config_tap_finger_count() > 0;
    let (speed, natural_scroll) = if touchpad {
        (config.touchpad.speed, config.touchpad.natural_scroll)
    } else {
        (config.mouse.speed, config.mouse.natural_scroll)
    };
    let mut results = Vec::new();
    if device.config_accel_is_available() {
        results.push(device.config_accel_set_speed(speed));
        if !touchpad {
            let profile = if config.mouse.acceleration {
                AccelProfile::Adaptive
            } else {
                AccelProfile::Flat
            };
            results.push(device.config_accel_set_profile(profile));
        }
    }
    if device.config_scroll_has_natural_scroll() {
        results.push(device.config_scroll_set_natural_scroll_enabled(natural_scroll));
    }
    if touchpad {
        results.push(device.config_tap_set_enabled(config.touchpad.tap));
    } else if device.config_left_handed_is_available() {
        results.push(device.config_left_handed_set(config.mouse.left_handed));
    }
    for error in results.into_iter().filter_map(Result::err) {
        warn!(?error, device = %device.name(), "no se pudo aplicar un ajuste");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_only_for_a_known_hidden_terminal() {
        assert!(is_other_terminal("8", "tty7\n"));
        assert!(!is_other_terminal("7", "tty7\n"));
        assert!(!is_other_terminal("0", "tty7\n"));
        assert!(!is_other_terminal("", "tty7\n"));
        assert!(!is_other_terminal("8", ""));
    }
}
