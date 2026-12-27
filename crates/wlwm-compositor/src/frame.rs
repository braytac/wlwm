//! Marco que dibuja el servidor alrededor de una ventana.
//!
//! Es provisorio: colores fijos, sin título ni otros botones que cerrar. En la Fase 2 lo
//! reemplaza el marco que describe cada skin.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Color32F,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                render_elements,
                solid::{SolidColorBuffer, SolidColorRenderElement},
                surface::WaylandSurfaceRenderElement,
            },
            gles::{GlesError, GlesRenderer},
        },
    },
    utils::{Logical, Point, Size, Transform},
};
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Stroke};

use crate::geometry::{BORDER, BUTTON_WIDTH, Rect, TITLEBAR, close_rect, frame_rect, title_rect};

const TITLE: Color32F = Color32F::new(1.0, 1.0, 1.0, 1.0);
const BORDER_ACTIVE: Color32F = Color32F::new(0.0, 0.388, 0.694, 1.0);
const BORDER_INACTIVE: Color32F = Color32F::new(0.6, 0.6, 0.6, 1.0);

render_elements! {
    pub Element<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
}

/// De qué depende el dibujo del botón de cerrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CloseLook {
    active: bool,
    hovered: bool,
}

#[derive(Default)]
pub struct Frame {
    title: SolidColorBuffer,
    left: SolidColorBuffer,
    right: SolidColorBuffer,
    bottom: SolidColorBuffer,
    close: Option<(CloseLook, MemoryRenderBuffer)>,
}

impl Frame {
    /// Elementos del marco, de adelante hacia atrás.
    pub fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        content: Rect,
        active: bool,
        hovered: bool,
    ) -> Result<Vec<Element>, GlesError> {
        let look = CloseLook { active, hovered };
        if self.close.as_ref().is_none_or(|(current, _)| *current != look) {
            self.close = draw_close(look).map(|buffer| (look, buffer));
        }

        let mut elements = Vec::with_capacity(5);
        if let Some((_, buffer)) = &self.close {
            elements.push(Element::Memory(MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                close_rect(content).loc.to_f64().to_physical(1.0),
                buffer,
                None,
                None,
                None,
                Kind::Unspecified,
            )?));
        }

        let frame = frame_rect(content);
        let border = if active { BORDER_ACTIVE } else { BORDER_INACTIVE };
        let side: Size<i32, Logical> = (BORDER, content.size.h).into();
        let right = content.loc.x + content.size.w;
        let bottom = content.loc.y + content.size.h;
        let mut solid = |buffer: &mut SolidColorBuffer, loc: Point<i32, Logical>, size, color| {
            buffer.update(size, color);
            elements.push(Element::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                loc.to_physical(1),
                1.0,
                1.0,
                Kind::Unspecified,
            )));
        };
        solid(
            &mut self.title,
            title_rect(content).loc,
            title_rect(content).size,
            TITLE,
        );
        solid(&mut self.left, (frame.loc.x, content.loc.y).into(), side, border);
        solid(&mut self.right, (right, content.loc.y).into(), side, border);
        solid(
            &mut self.bottom,
            (frame.loc.x, bottom).into(),
            (frame.size.w, BORDER).into(),
            border,
        );
        Ok(elements)
    }
}

fn draw_close(look: CloseLook) -> Option<MemoryRenderBuffer> {
    const GLYPH: f32 = 10.0;
    let (width, height) = (BUTTON_WIDTH as u32, TITLEBAR as u32);
    let mut pixmap = Pixmap::new(width, height)?;
    if look.hovered {
        pixmap.fill(Color::from_rgba8(255, 0, 0, 255));
    }

    let mut paint = Paint::default();
    paint.set_color(match look {
        CloseLook { hovered: true, .. } => Color::WHITE,
        CloseLook { active: true, .. } => Color::BLACK,
        _ => Color::from_rgba8(153, 153, 153, 255),
    });
    let x = (width as f32 - GLYPH) / 2.0;
    let y = (height as f32 - GLYPH) / 2.0;
    let mut path = PathBuilder::new();
    path.move_to(x, y);
    path.line_to(x + GLYPH, y + GLYPH);
    path.move_to(x + GLYPH, y);
    path.line_to(x, y + GLYPH);
    let stroke = Stroke {
        width: 1.0,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path.finish()?,
        &paint,
        &stroke,
        tiny_skia::Transform::identity(),
        None,
    );

    Some(MemoryRenderBuffer::from_slice(
        pixmap.data(),
        Fourcc::Abgr8888,
        (BUTTON_WIDTH, TITLEBAR),
        1,
        Transform::Normal,
        None,
    ))
}
