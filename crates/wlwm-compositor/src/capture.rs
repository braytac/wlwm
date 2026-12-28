//! Capturas de un monitor o de una ventana, sueltas o seguidas.
//!
//! Hay dos protocolos: `ext-image-copy-capture`, el actual, y `wlr-screencopy`, que usan `grim` y
//! las versiones viejas de xdg-desktop-portal-wlr. Los dos entregan la imagen en memoria común; el
//! segundo también en búferes de la GPU, porque xdg-desktop-portal-wlr 0.7 no comparte la pantalla sin ellos.

use std::time::Duration;

use smithay::{
    backend::{
        allocator::{Buffer as _, Fourcc},
        renderer::{
            Bind, Blit, Color32F, ExportMem, Offscreen, TextureFilter,
            damage::OutputDamageTracker,
            element::RenderElement,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self as wlr_frame, Flags, ZwlrScreencopyFrameV1 as WlrFrame},
            zwlr_screencopy_manager_v1::{self as wlr_manager, ZwlrScreencopyManagerV1 as WlrManager},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource,
            backend::ClientId,
            protocol::{wl_buffer::WlBuffer, wl_shm::Format},
        },
    },
    utils::{Buffer, Clock, IsAlive, Logical, Monotonic, Physical, Rectangle, Size, Transform},
    wayland::{
        Dispatch2, GlobalDispatch2,
        dmabuf::get_dmabuf,
        foreign_toplevel_list::{
            ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState,
        },
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler,
            OutputCaptureSourceState, ToplevelCaptureSourceHandler, ToplevelCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason, Frame, FrameRef, ImageCopyCaptureHandler,
            ImageCopyCaptureState, Session, SessionRef,
        },
        shm::{BufferAccessError, BufferData, with_buffer_contents, with_buffer_contents_mut},
    },
};
use tracing::{debug, warn};

use crate::{
    Wlwm,
    geometry::frame_rect,
    paint::solid,
    render::{self, Cursor, NamedCursor},
};

const WLR_VERSION: u32 = 3;
/// Formato de los cuadros de `wlr-screencopy`, en memoria común y de la GPU.
const WLR_FORMAT: (Format, Fourcc) = (Format::Xrgb8888, Fourcc::Xrgb8888);
/// Bytes por píxel de los formatos que se ofrecen.
const PIXEL: i32 = 4;

/// Lo que se captura.
#[derive(Debug, Clone, PartialEq)]
enum Subject {
    Output(Output),
    Window(Window),
}

pub struct CaptureState {
    pub windows: ForeignToplevelListState,
    outputs: OutputCaptureSourceState,
    toplevels: ToplevelCaptureSourceState,
    copy: ImageCopyCaptureState,
    streams: Vec<Stream>,
    jobs: Vec<Job>,
    /// Ya se pidió atender los pedidos.
    called: bool,
    /// Se puede copiar a un búfer de la GPU.
    pub gpu: bool,
}

/// Capturas seguidas de lo mismo: se manda un cuadro nuevo solo si algo cambió.
struct Stream {
    kind: StreamKind,
    /// Compara con lo último que se mandó.
    tracker: Option<(Shape, OutputDamageTracker)>,
}

enum StreamKind {
    Copy(Session),
    Wlr(WlrManager, Output),
}

/// Un cuadro pedido.
struct Job {
    target: Target,
    subject: Subject,
    cursor: bool,
    /// Parte del monitor que se quiere, en sus píxeles.
    region: Option<Rectangle<i32, Physical>>,
    /// Espera a que algo cambie.
    on_change: bool,
}

enum Target {
    Copy(SessionRef, Frame),
    Wlr(WlrManager, WlrFrame, WlBuffer),
}

/// Tamaño, escala y giro de una captura.
type Shape = (Size<i32, Physical>, f64, Transform);

/// Lo que se hizo con un pedido.
enum Outcome {
    Ready(Vec<Rectangle<i32, Physical>>),
    /// Todo está igual.
    Same,
    Failed,
}

impl CaptureState {
    pub fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Wlwm, WlrManager, _>(WLR_VERSION, WlrData);
        Self {
            windows: ForeignToplevelListState::new::<Wlwm>(display),
            outputs: OutputCaptureSourceState::new::<Wlwm>(display),
            toplevels: ToplevelCaptureSourceState::new::<Wlwm>(display),
            copy: ImageCopyCaptureState::new::<Wlwm>(display),
            streams: Vec::new(),
            jobs: Vec::new(),
            called: false,
            gpu: false,
        }
    }
}

impl StreamKind {
    fn is_for(&self, target: &Target, subject: &Subject) -> bool {
        match (self, target) {
            (Self::Copy(session), Target::Copy(other, _)) => session == other,
            (Self::Wlr(manager, output), Target::Wlr(other, ..)) => {
                manager == other && matches!(subject, Subject::Output(other) if other == output)
            }
            _ => false,
        }
    }

    fn alive(&self) -> bool {
        match self {
            Self::Copy(session) => session.alive(),
            Self::Wlr(manager, _) => manager.is_alive(),
        }
    }
}

impl Target {
    fn alive(&self) -> bool {
        match self {
            Self::Copy(session, _) => session.alive(),
            Self::Wlr(_, frame, buffer) => frame.is_alive() && buffer.is_alive(),
        }
    }

    fn finish(self, damage: Option<Vec<Rectangle<i32, Physical>>>) {
        let now: Duration = Clock::<Monotonic>::new().now().into();
        match (self, damage) {
            (Self::Copy(_, frame), Some(damage)) => {
                let whole = |rect: Rectangle<i32, Physical>| {
                    Rectangle::new((rect.loc.x, rect.loc.y).into(), (rect.size.w, rect.size.h).into())
                };
                let damage: Vec<_> = damage.into_iter().map(whole).collect();
                frame.success(Transform::Normal, damage, now);
            }
            (Self::Copy(_, frame), None) => frame.fail(CaptureFailureReason::Unknown),
            (Self::Wlr(_, frame, _), Some(damage)) => {
                frame.flags(Flags::empty());
                for rect in damage.iter().filter(|_| frame.version() >= 2) {
                    let size = (rect.size.w as u32, rect.size.h as u32);
                    frame.damage(rect.loc.x as u32, rect.loc.y as u32, size.0, size.1);
                }
                let seconds = now.as_secs();
                frame.ready((seconds >> 32) as u32, seconds as u32, now.subsec_nanos());
            }
            (Self::Wlr(_, frame, _), None) => frame.failed(),
        }
    }
}

impl Wlwm {
    fn capture_shape(&self, subject: &Subject) -> Option<Shape> {
        match subject {
            Subject::Output(output) => {
                self.screens.iter().find(|screen| screen.output == *output)?;
                let size = output.current_mode()?.size;
                let scale = output.current_scale().fractional_scale();
                Some((size, scale, output.current_transform()))
            }
            // Bloqueada la pantalla, las ventanas no se ven en ningún lado.
            Subject::Window(_) if self.is_locked() => None,
            Subject::Window(window) => {
                if !window.alive() || !self.recent.contains(window) {
                    return None;
                }
                let scale = self.capture_output(window)?.current_scale().fractional_scale();
                let size = self.capture_size(window).to_physical_precise_round(scale);
                Some((size, scale, Transform::Normal))
            }
        }
    }

    /// Monitor del que toma la escala: el suyo, o cualquiera si está en otro escritorio.
    fn capture_output(&self, window: &Window) -> Option<Output> {
        self.output_of(window)
            .or_else(|| self.screens.first().map(|screen| screen.output.clone()))
    }

    fn capture_size(&self, window: &Window) -> Size<i32, Logical> {
        frame_rect(self.content(window), self.shape(window).trim).size
    }

    /// Lo que tiene que medir el búfer de una sesión, ya derecho.
    fn constraints(&self, subject: &Subject) -> Option<BufferConstraints> {
        let (size, _, transform) = self.capture_shape(subject)?;
        let size = transform.transform_size(size);
        Some(BufferConstraints {
            size: (size.w, size.h).into(),
            shm: vec![Format::Argb8888, Format::Xrgb8888],
            dma: None,
        })
    }

    fn add_capture(&mut self, job: Job) {
        let capture = &mut self.protocols.capture;
        capture.jobs.push(job);
        if !std::mem::replace(&mut capture.called, true) {
            // Fuera del pedido del cliente, para juntar los que lleguen seguidos.
            self.loop_handle.insert_idle(|state| {
                state.protocols.capture.called = false;
                state.serve_captures();
            });
        }
    }

    /// Entrega los cuadros pedidos. Los que esperan un cambio quedan si no lo hubo.
    pub(crate) fn serve_captures(&mut self) {
        if self.protocols.capture.jobs.is_empty() {
            return;
        }
        let mut streams = std::mem::take(&mut self.protocols.capture.streams);
        streams.retain(|stream| stream.kind.alive());
        let mut waiting = Vec::new();
        for job in std::mem::take(&mut self.protocols.capture.jobs) {
            if !job.target.alive() {
                continue;
            }
            let stream = streams
                .iter_mut()
                .find(|stream| stream.kind.is_for(&job.target, &job.subject));
            match self.serve(&job, stream) {
                Outcome::Ready(damage) => job.target.finish(Some(damage)),
                Outcome::Same => waiting.push(job),
                Outcome::Failed => job.target.finish(None),
            }
        }
        let capture = &mut self.protocols.capture;
        capture.streams.append(&mut streams);
        capture.jobs.append(&mut waiting);
    }

    fn serve(&mut self, job: &Job, stream: Option<&mut Stream>) -> Outcome {
        let Some(mut shape) = self.capture_shape(&job.subject) else {
            return Outcome::Failed;
        };
        let buffer = match &job.target {
            Target::Copy(session, frame) => {
                let fits = |now: &BufferConstraints, old: &BufferConstraints| now.size == old.size;
                let now = self.constraints(&job.subject);
                let old = session.current_constraints();
                match (now, old) {
                    (Some(now), Some(old)) if fits(&now, &old) => {}
                    // Cambió de tamaño: el programa tiene que hacer otro búfer.
                    (Some(now), _) => {
                        session.update_constraints(now);
                        return Outcome::Failed;
                    }
                    (None, _) => return Outcome::Failed,
                }
                shape = (shape.2.transform_size(shape.0), shape.1, Transform::Normal);
                frame.buffer()
            }
            Target::Wlr(_, _, buffer) => buffer.clone(),
        };
        let mut once = None;
        let tracker = match stream {
            Some(stream) if job.on_change => &mut stream.tracker,
            _ => &mut once,
        };
        if tracker.as_ref().is_some_and(|(old, _)| *old != shape) {
            *tracker = None;
        }
        let (_, tracker) =
            tracker.get_or_insert_with(|| (shape, OutputDamageTracker::new(shape.0, shape.1, shape.2)));
        let mut outcome = Outcome::Failed;
        self.with_backend(|backend, state| {
            backend.with_renderer(state, &mut |renderer, state, named| {
                let result = draw(renderer, state, named, job, shape, tracker, &buffer);
                outcome = result.unwrap_or_else(|error| {
                    warn!(%error, "no se pudo capturar");
                    Outcome::Failed
                });
            });
        });
        outcome
    }
}

fn draw(
    renderer: &mut GlesRenderer,
    state: &mut Wlwm,
    named: Option<&mut dyn NamedCursor>,
    job: &Job,
    shape: Shape,
    tracker: &mut OutputDamageTracker,
    buffer: &WlBuffer,
) -> anyhow::Result<Outcome> {
    let region = job.region.unwrap_or_else(|| Rectangle::from_size(shape.0));
    match &job.subject {
        Subject::Output(output) => {
            let cursor = match (job.cursor, named) {
                (false, _) => Cursor::Hidden,
                (true, Some(named)) => Cursor::All(named),
                (true, None) => Cursor::Client,
            };
            let background = solid(state.skin().colors.desktop_background);
            let elements = render::elements(renderer, state, output, cursor)?;
            copy(renderer, &elements, background, shape.0, region, tracker, buffer)
        }
        Subject::Window(window) => {
            let Some(output) = state.capture_output(window) else {
                return Ok(Outcome::Failed);
            };
            let size = state.capture_size(window);
            let elements = render::window_elements(renderer, state, window, &output, size)?;
            copy(
                renderer,
                &elements,
                Color32F::TRANSPARENT,
                shape.0,
                region,
                tracker,
                buffer,
            )
        }
    }
}

fn copy<E: RenderElement<GlesRenderer>>(
    renderer: &mut GlesRenderer,
    elements: &[E],
    background: Color32F,
    size: Size<i32, Physical>,
    region: Rectangle<i32, Physical>,
    tracker: &mut OutputDamageTracker,
    buffer: &WlBuffer,
) -> anyhow::Result<Outcome> {
    let Some(damage) = tracker.damage_output(1, elements)?.0.cloned() else {
        return Ok(Outcome::Same);
    };
    let whole = Size::<i32, Buffer>::from((size.w, size.h));
    let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, whole)?;
    let mapping = {
        let mut target = renderer.bind(&mut texture)?;
        // Con otro registro de cambios: acá se dibuja siempre todo.
        tracker
            .render_output(renderer, &mut target, 0, elements, background)?
            .sync
            .wait()?;
        if let Ok(dmabuf) = get_dmabuf(buffer) {
            let mut dmabuf = dmabuf.clone();
            let mut to = renderer.bind(&mut dmabuf)?;
            let whole = Rectangle::from_size(region.size);
            renderer
                .blit(&target, &mut to, region, whole, TextureFilter::Nearest)?
                .wait()?;
            return Ok(ready(damage, region));
        }
        let part = Rectangle::new(
            (region.loc.x, region.loc.y).into(),
            (region.size.w, region.size.h).into(),
        );
        renderer.copy_framebuffer(&target, part, Fourcc::Argb8888)?
    };
    let pixels = renderer.map_texture(&mapping)?;
    write(buffer, pixels, region.size)?;
    Ok(ready(damage, region))
}

/// Lo que cambió, contado desde la esquina de `region`.
fn ready(damage: Vec<Rectangle<i32, Physical>>, region: Rectangle<i32, Physical>) -> Outcome {
    let damage = damage.into_iter().filter_map(|rect| {
        let mut rect = rect.intersection(region)?;
        rect.loc -= region.loc;
        Some(rect)
    });
    Outcome::Ready(damage.collect())
}

/// Copia `pixels`, sin espacio entre renglones, al búfer de un cliente.
fn write(buffer: &WlBuffer, pixels: &[u8], size: Size<i32, Physical>) -> anyhow::Result<()> {
    let row = usize::try_from(size.w * PIXEL)?;
    let rows = usize::try_from(size.h)?;
    anyhow::ensure!(row > 0 && pixels.len() >= row * rows, "faltan píxeles");
    with_buffer_contents_mut(buffer, |memory, length, data| {
        let offset = usize::try_from(data.offset)?;
        let stride = usize::try_from(data.stride)?;
        let last = stride.checked_mul(rows.saturating_sub(1));
        let end = last.and_then(|last| last.checked_add(offset)?.checked_add(row));
        anyhow::ensure!(
            row <= stride && end.is_some_and(|end| end <= length),
            "el búfer es chico"
        );
        for (index, line) in pixels.chunks_exact(row).take(rows).enumerate() {
            // SAFETY: `memory` tiene `length` bytes y recién se comprobó que el último renglón
            // termina antes. Es memoria compartida: el cliente puede cambiarla a la vez, por eso
            // se escribe con punteros y nunca se arma una referencia.
            unsafe {
                memory
                    .add(offset + stride * index)
                    .copy_from_nonoverlapping(line.as_ptr(), row);
            }
        }
        Ok(())
    })?
}

impl ForeignToplevelListHandler for Wlwm {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.protocols.capture.windows
    }
}

impl ImageCaptureSourceHandler for Wlwm {}

impl OutputCaptureSourceHandler for Wlwm {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.protocols.capture.outputs
    }

    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        let subject = Subject::Output(output.clone());
        source.user_data().insert_if_missing(|| subject);
    }
}

impl ToplevelCaptureSourceHandler for Wlwm {
    fn toplevel_capture_source_state(&mut self) -> &mut ToplevelCaptureSourceState {
        &mut self.protocols.capture.toplevels
    }

    fn toplevel_source_created(&mut self, source: ImageCaptureSource, toplevel: ForeignToplevelHandle) {
        if let Some(window) = self.protocols.foreign.listed(&toplevel) {
            source.user_data().insert_if_missing(|| Subject::Window(window));
        }
    }
}

impl ImageCopyCaptureHandler for Wlwm {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.protocols.capture.copy
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        self.constraints(source.user_data().get::<Subject>()?)
    }

    fn new_session(&mut self, session: Session) {
        self.protocols.capture.streams.push(Stream {
            kind: StreamKind::Copy(session),
            tracker: None,
        });
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        let Some(subject) = session.source().user_data().get::<Subject>().cloned() else {
            return frame.fail(CaptureFailureReason::Stopped);
        };
        self.add_capture(Job {
            subject,
            cursor: session.draw_cursor(),
            region: None,
            on_change: true,
            target: Target::Copy(session.clone(), frame),
        });
    }

    fn frame_aborted(&mut self, frame: FrameRef) {
        let jobs = &mut self.protocols.capture.jobs;
        jobs.retain(|job| !matches!(&job.target, Target::Copy(_, other) if *other == frame));
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        let streams = &mut self.protocols.capture.streams;
        streams.retain(|stream| !matches!(&stream.kind, StreamKind::Copy(other) if *other == session));
    }
}

impl Wlwm {
    /// `window` se cerró: quien la capturaba tiene que saberlo.
    pub(crate) fn end_captures(&mut self, window: &Window) {
        let gone = Subject::Window(window.clone());
        let capture = &mut self.protocols.capture;
        capture.jobs.retain(|job| job.subject != gone);
        capture.streams.retain(|stream| match &stream.kind {
            StreamKind::Copy(session) => session.source().user_data().get() != Some(&gone),
            StreamKind::Wlr(..) => true,
        });
    }
}

/// Datos del global de `wlr-screencopy` y de sus conexiones.
pub struct WlrData;

/// Datos de un cuadro de `wlr-screencopy`. `None` si no hay nada que capturar.
pub struct WlrFrameData(Option<WlrRequest>);

struct WlrRequest {
    manager: WlrManager,
    output: Output,
    region: Rectangle<i32, Physical>,
    cursor: bool,
}

impl GlobalDispatch2<WlrManager, Wlwm> for WlrData {
    fn bind(
        &self,
        _: &mut Wlwm,
        _: &DisplayHandle,
        _: &Client,
        resource: New<WlrManager>,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        data_init.init(resource, WlrData);
    }
}

impl Dispatch2<WlrManager, Wlwm> for WlrData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        manager: &WlrManager,
        request: wlr_manager::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        let (frame, cursor, output, region) = match request {
            wlr_manager::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => (frame, overlay_cursor, output, None),
            wlr_manager::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => {
                let region = Rectangle::<i32, Logical>::new(
                    (x, y).into(),
                    // Los negativos no son un tamaño: quedan en nada.
                    (width.max(0), height.max(0)).into(),
                );
                (frame, overlay_cursor, output, Some(region))
            }
            _ => return,
        };
        let found = Output::from_resource(&output).and_then(|output| {
            let (size, scale, transform) = state.capture_shape(&Subject::Output(output.clone()))?;
            let whole = Rectangle::from_size(size);
            let region = match region {
                Some(region) => {
                    // El pedido es sobre lo que se ve; el búfer va como lo recibe el monitor.
                    let seen = transform.transform_size(size);
                    let region = region.to_f64().to_physical(scale).to_i32_round();
                    let region = region.intersection(Rectangle::from_size(seen))?;
                    transform
                        .invert()
                        .transform_rect_in(region, &seen)
                        .intersection(whole)?
                }
                None => whole,
            };
            (!region.is_empty()).then(|| WlrRequest {
                manager: manager.clone(),
                output,
                region,
                cursor: cursor != 0,
            })
        });
        let size = found.as_ref().map(|request| request.region.size);
        let frame = data_init.init(frame, WlrFrameData(found));
        match size {
            Some(size) => {
                let (width, height) = (size.w as u32, size.h as u32);
                frame.buffer(WLR_FORMAT.0, width, height, width * PIXEL as u32);
                if frame.version() >= 3 {
                    if state.protocols.capture.gpu {
                        frame.linux_dmabuf(WLR_FORMAT.1 as u32, width, height);
                    }
                    frame.buffer_done();
                }
            }
            None => frame.failed(),
        }
    }

    fn destroyed(&self, state: &mut Wlwm, _: ClientId, manager: &WlrManager) {
        let streams = &mut state.protocols.capture.streams;
        streams.retain(|stream| !matches!(&stream.kind, StreamKind::Wlr(other, _) if other == manager));
    }
}

impl Dispatch2<WlrFrame, Wlwm> for WlrFrameData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        frame: &WlrFrame,
        request: wlr_frame::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Wlwm>,
    ) {
        let (buffer, on_change) = match request {
            wlr_frame::Request::Copy { buffer } => (buffer, false),
            wlr_frame::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        let Some(wanted) = &self.0 else {
            return frame.failed();
        };
        let jobs = &state.protocols.capture.jobs;
        if jobs
            .iter()
            .any(|job| matches!(&job.target, Target::Wlr(_, other, _) if other == frame))
        {
            return frame.post_error(wlr_frame::Error::AlreadyUsed, "el cuadro ya tiene un búfer");
        }
        let size = wanted.region.size;
        let fits = |data: BufferData| {
            let wanted = (size.w, size.h, size.w * PIXEL, WLR_FORMAT.0);
            (data.width, data.height, data.stride, data.format) == wanted
        };
        let valid: Result<bool, BufferAccessError> = match get_dmabuf(&buffer) {
            Ok(dmabuf) => {
                let same = dmabuf.size() == (size.w, size.h).into();
                Ok(state.protocols.capture.gpu && same && dmabuf.format().code == WLR_FORMAT.1)
            }
            Err(_) => with_buffer_contents(&buffer, |_, _, data| fits(data)),
        };
        if !matches!(valid, Ok(true)) {
            debug!(?valid, "búfer de captura inválido");
            return frame.post_error(wlr_frame::Error::InvalidBuffer, "el búfer no es el pedido");
        }
        let kind = StreamKind::Wlr(wanted.manager.clone(), wanted.output.clone());
        let subject = Subject::Output(wanted.output.clone());
        let target = Target::Wlr(wanted.manager.clone(), frame.clone(), buffer);
        let streams = &mut state.protocols.capture.streams;
        if on_change && !streams.iter().any(|stream| stream.kind.is_for(&target, &subject)) {
            streams.push(Stream { kind, tracker: None });
        }
        state.add_capture(Job {
            target,
            subject,
            cursor: wanted.cursor,
            region: Some(wanted.region),
            on_change,
        });
    }
}
