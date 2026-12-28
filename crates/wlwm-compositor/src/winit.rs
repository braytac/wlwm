//! Backend de desarrollo: wlwm dentro de una ventana de otro escritorio.

use anyhow::{Context, anyhow};
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        renderer::{ImportDma, damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::{
        calloop::EventLoop,
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind as PresentationKind,
        winit::{dpi::LogicalSize, window::WindowAttributes},
    },
    utils::{Clock, Monotonic, Transform},
    wayland::presentation::Refresh,
};
use tracing::error;

use crate::{
    Backend, Rendered, Wlwm,
    paint::solid,
    render::{self, Cursor},
    state::{Drawing, frame_time},
};

struct WinitBackend {
    graphics: WinitGraphicsBackend<GlesRenderer>,
    damage: OutputDamageTracker,
    clock: Clock<Monotonic>,
}

/// Abre la ventana y hace que `state` dibuje en ella.
pub fn init(event_loop: &EventLoop<'static, Wlwm>, state: &mut Wlwm) -> anyhow::Result<()> {
    let attributes = WindowAttributes::default()
        .with_surface_size(LogicalSize::new(1280.0, 800.0))
        .with_title("wlwm");
    let (mut graphics, events) = winit::init_from_attributes::<GlesRenderer>(attributes)
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudo abrir la ventana del compositor")?;

    state.nested = true;
    let output = state.add_virtual_output("winit", graphics.window_size(), Transform::Flipped180);
    let damage = OutputDamageTracker::from_output(&output);
    event_loop
        .handle()
        .insert_source(events, move |event, _, state| match event {
            WinitEvent::Resized { size, .. } => state.resize_output(&output, size),
            WinitEvent::Input(event) => state.process_input(event),
            // El anfitrión ya mostró el cuadro anterior, o necesita que se repita.
            WinitEvent::Redraw => {
                if !state.frame_shown(&output) {
                    state.queue_redraw();
                }
            }
            WinitEvent::CloseRequested => state.stop(),
            WinitEvent::Focus(_) => {}
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudieron recibir los eventos de la ventana")?;

    state.notice_renderer(graphics.renderer());
    state.enable_dmabuf(graphics.renderer());
    state.set_backend(Box::new(WinitBackend {
        graphics,
        damage,
        clock: Clock::new(),
    }));
    Ok(())
}

impl Backend for WinitBackend {
    fn render(&mut self, state: &mut Wlwm, output: &Output) -> Rendered {
        match self.try_render(state, output) {
            Ok(true) => Rendered::Pending,
            Ok(false) => Rendered::Done,
            Err(error) => {
                error!(%error, "no se pudo dibujar el cuadro");
                Rendered::Done
            }
        }
    }

    fn with_renderer(&mut self, state: &mut Wlwm, draw: Drawing) {
        draw(self.graphics.renderer(), state, None);
    }

    fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.graphics.renderer().import_dmabuf(dmabuf, None).is_ok()
    }
}

impl WinitBackend {
    /// Falso si no hubo nada nuevo que mostrar.
    fn try_render(&mut self, state: &mut Wlwm, output: &Output) -> anyhow::Result<bool> {
        self.update_cursor(state);
        let background = solid(state.skin().colors.desktop_background);
        let elements = render::elements(self.graphics.renderer(), state, output, Cursor::Client)?;
        // La edad del búfer solo se puede leer con la superficie activa, y smithay no lo permite
        // mientras presta el renderizador. Con 0 se repinta todo en cada cuadro pedido.
        let age = 0;
        let damage = {
            let (renderer, mut framebuffer) = self.graphics.bind()?;
            self.damage
                .render_output(renderer, &mut framebuffer, age, &elements, background)?
                .damage
                .cloned()
        };
        if let Some(damage) = &damage {
            self.graphics.submit(Some(damage))?;
            // Con la ventana oculta, el anfitrión no pide cuadros y mandarle otro dejaría a wlwm
            // esperando dentro de EGL, sin contestarle: el próximo va recién cuando lo pida.
            self.graphics.window().request_redraw();
        }
        state.presentation_feedback(output).presented(
            self.clock.now(),
            Refresh::fixed(frame_time(output)),
            0,
            PresentationKind::empty(),
        );
        Ok(damage.is_some())
    }

    /// Los cursores con nombre los dibuja el escritorio anfitrión.
    fn update_cursor(&self, state: &Wlwm) {
        let host = self.graphics.window();
        match state.cursor() {
            CursorImageStatus::Named(icon) => {
                host.set_cursor(icon.into());
                host.set_cursor_visible(true);
            }
            CursorImageStatus::Hidden | CursorImageStatus::Surface(_) => host.set_cursor_visible(false),
        }
    }
}
