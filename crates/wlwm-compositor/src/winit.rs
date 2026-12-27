//! Backend de desarrollo: wlwm dentro de una ventana de otro escritorio.

use std::sync::Mutex;

use anyhow::{Context, anyhow};
use smithay::{
    backend::{
        renderer::{
            damage::OutputDamageTracker,
            element::{AsRenderElements, Kind, surface::render_elements_from_surface_tree},
            gles::{GlesError, GlesRenderer},
        },
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    reexports::{
        calloop::EventLoop,
        winit::{dpi::LogicalSize, window::WindowAttributes},
    },
    utils::{IsAlive, Physical, Point, Scale, Transform},
    wayland::compositor::with_states,
};
use tracing::error;

use crate::{Backend, Wlwm, frame::Element, geometry::FramePart, window};

const BACKGROUND: [f32; 4] = [0.0, 0.31, 0.55, 1.0];
/// La escala del monitor anfitrión se ignora: un píxel lógico es uno físico.
const SCALE: f64 = 1.0;

struct WinitBackend {
    graphics: WinitGraphicsBackend<GlesRenderer>,
    damage: OutputDamageTracker,
}

/// Abre la ventana y crea el compositor que dibuja en ella.
pub fn init(event_loop: &EventLoop<'static, Wlwm>) -> anyhow::Result<Wlwm> {
    let attributes = WindowAttributes::default()
        .with_surface_size(LogicalSize::new(1280.0, 800.0))
        .with_title("wlwm");
    let (graphics, events) = winit::init_from_attributes::<GlesRenderer>(attributes)
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudo abrir la ventana del compositor")?;

    let mut state = Wlwm::new(event_loop, "winit", graphics.window_size(), Transform::Flipped180)?;
    event_loop
        .handle()
        .insert_source(events, |event, _, state| match event {
            WinitEvent::Resized { size, .. } => state.resize_output(size),
            WinitEvent::Input(event) => state.process_input(event),
            WinitEvent::Redraw => state.queue_redraw(),
            WinitEvent::CloseRequested => state.stop(),
            WinitEvent::Focus(_) => {}
        })
        .map_err(|error| anyhow!("{error}"))
        .context("no se pudieron recibir los eventos de la ventana")?;

    let damage = OutputDamageTracker::from_output(&state.output);
    state.set_backend(Box::new(WinitBackend { graphics, damage }));
    Ok(state)
}

impl Backend for WinitBackend {
    fn render(&mut self, state: &mut Wlwm) {
        if let Err(error) = self.try_render(state) {
            error!(%error, "no se pudo dibujar el cuadro");
        }
    }
}

impl WinitBackend {
    fn try_render(&mut self, state: &mut Wlwm) -> anyhow::Result<()> {
        self.update_cursor(state);
        let elements = elements(self.graphics.renderer(), state)?;
        // La edad del búfer solo se puede leer con la superficie activa, y smithay no lo permite
        // mientras presta el renderizador. Con 0 se repinta todo en cada cuadro pedido.
        let age = 0;
        let damage = {
            let (renderer, mut framebuffer) = self.graphics.bind()?;
            self.damage
                .render_output(renderer, &mut framebuffer, age, &elements, BACKGROUND)?
                .damage
                .cloned()
        };
        if let Some(damage) = damage {
            self.graphics.submit(Some(&damage))?;
        }
        Ok(())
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

/// Todo lo visible, de adelante hacia atrás.
fn elements(renderer: &mut GlesRenderer, state: &Wlwm) -> Result<Vec<Element>, GlesError> {
    let scale = Scale::from(SCALE);
    let mut elements = Vec::new();

    if let (CursorImageStatus::Surface(surface), Some(pointer)) = (state.cursor(), state.seat.get_pointer())
        && surface.alive()
    {
        let hotspot = with_states(&surface, |states| {
            states
                .data_map
                .get::<Mutex<CursorImageAttributes>>()
                .and_then(|attributes| attributes.lock().ok().map(|a| a.hotspot))
                .unwrap_or_default()
        });
        let loc: Point<i32, Physical> = (pointer.current_location() - hotspot.to_f64())
            .to_physical(scale)
            .to_i32_round();
        elements.extend(
            render_elements_from_surface_tree(renderer, &surface, loc, scale, 1.0, Kind::Cursor)
                .into_iter()
                .map(Element::Surface),
        );
    }

    let focused = state.focused();
    for window in state.space.elements().rev() {
        let Some(content) = state.space.element_geometry(window) else {
            continue;
        };
        let origin = content.loc - window.geometry().loc;
        elements.extend(AsRenderElements::<GlesRenderer>::render_elements::<Element>(
            window,
            renderer,
            origin.to_physical_precise_round(scale),
            scale,
            1.0,
        ));
        if window::has_frame(window) {
            let hovered = matches!(&state.hovered, Some((w, FramePart::Close)) if w == window);
            elements.extend(window::frame(window).borrow_mut().elements(
                renderer,
                content,
                focused == Some(window),
                hovered,
            )?);
        }
    }
    Ok(elements)
}
