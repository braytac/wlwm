//! Marco que dibuja el servidor alrededor de una ventana.

use smithay::{
    backend::renderer::{
        element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
        gles::{GlesError, GlesRenderer},
    },
    utils::{Logical, Physical, Point, Size},
};

use crate::{
    geometry::{Button, Rect, Shape, Trim, frame_rect, title_rect},
    paint::{Canvas, Fonts},
    render::Element,
    theme::{
        BORDER_ACTIVE, BORDER_INACTIVE, BUTTON_HOVER, BUTTON_WIDTH, CLOSE_GLYPH_HOVER, CLOSE_HOVER, Rgb,
        TITLE_ACTIVE, TITLE_BACKGROUND, TITLE_INACTIVE, TITLEBAR,
    },
};

/// Separación entre el borde y el título.
const TITLE_MARGIN: f32 = 8.0;

/// De qué depende el dibujo de la barra de título. Si no cambia, se reutiliza la textura.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub title: String,
    pub active: bool,
    pub hovered: Option<Button>,
    pub shape: Shape,
    pub maximized: bool,
}

#[derive(Default)]
pub struct Frame {
    left: SolidColorBuffer,
    right: SolidColorBuffer,
    bottom: SolidColorBuffer,
    title: Option<Title>,
}

struct Title {
    look: Look,
    width: i32,
    scale: f64,
    buffer: MemoryRenderBuffer,
}

impl Frame {
    /// Elementos del marco para un monitor que empieza en `origin`.
    pub fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        fonts: &mut Fonts,
        content: Rect,
        origin: Point<i32, Logical>,
        scale: f64,
        look: Look,
    ) -> Result<Vec<Element>, GlesError> {
        let trim = look.shape.trim;
        let mut elements = Vec::with_capacity(4);
        if trim == Trim::None {
            return Ok(elements);
        }
        let color = if look.active {
            BORDER_ACTIVE
        } else {
            BORDER_INACTIVE
        };
        let physical = |loc: Point<i32, Logical>| -> Point<i32, Physical> {
            (loc - origin).to_physical_precise_round(scale)
        };

        let title = title_rect(content, trim);
        let current = self
            .title
            .as_ref()
            .is_some_and(|t| t.look == look && t.width == title.size.w && t.scale == scale);
        if !current {
            self.title = draw_title(fonts, &look, title.size.w, trim.border(), scale).map(|buffer| Title {
                look,
                width: title.size.w,
                scale,
                buffer,
            });
        }
        if let Some(drawn) = &self.title {
            elements.push(Element::Memory(MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                physical(title.loc).to_f64(),
                &drawn.buffer,
                None,
                None,
                Some(title.size),
                Kind::Unspecified,
            )?));
        }

        let border = trim.border();
        if border > 0 {
            let frame = frame_rect(content, trim);
            let side: Size<i32, Logical> = (border, content.size.h).into();
            let right = content.loc.x + content.size.w;
            let bottom = content.loc.y + content.size.h;
            let mut solid = |buffer: &mut SolidColorBuffer, loc: Point<i32, Logical>, size| {
                buffer.update(size, color);
                elements.push(Element::Solid(SolidColorRenderElement::from_buffer(
                    buffer,
                    physical(loc),
                    scale,
                    1.0,
                    Kind::Unspecified,
                )));
            };
            solid(&mut self.left, (frame.loc.x, content.loc.y).into(), side);
            solid(&mut self.right, (right, content.loc.y).into(), side);
            solid(
                &mut self.bottom,
                (frame.loc.x, bottom).into(),
                Size::from((frame.size.w, border)),
            );
        }
        Ok(elements)
    }
}

fn draw_title(
    fonts: &mut Fonts,
    look: &Look,
    width: i32,
    border: i32,
    scale: f64,
) -> Option<MemoryRenderBuffer> {
    let mut canvas = Canvas::new(width, TITLEBAR, scale)?;
    let (full, height) = (width as f32, TITLEBAR as f32);
    canvas.fill(0.0, 0.0, full, height, TITLE_BACKGROUND);

    let mut right = (width - border) as f32;
    for button in look.shape.buttons() {
        right -= BUTTON_WIDTH as f32;
        draw_button(&mut canvas, look, button, right);
    }
    let color = if look.active { TITLE_ACTIVE } else { TITLE_INACTIVE };
    canvas.text(
        fonts,
        &look.title,
        TITLE_MARGIN,
        0.0,
        right - 2.0 * TITLE_MARGIN,
        height,
        color,
    );
    Some(canvas.into_buffer())
}

fn draw_button(canvas: &mut Canvas, look: &Look, button: Button, x: f32) {
    const GLYPH: f32 = 10.0;
    let (width, height) = (BUTTON_WIDTH as f32, TITLEBAR as f32);
    let hovered = look.hovered == Some(button);
    let color: Rgb = match (button, hovered, look.active) {
        (Button::Close, true, _) => CLOSE_GLYPH_HOVER,
        (_, true, _) | (_, _, true) => TITLE_ACTIVE,
        _ => TITLE_INACTIVE,
    };
    if hovered {
        let background = if button == Button::Close {
            CLOSE_HOVER
        } else {
            BUTTON_HOVER
        };
        canvas.fill(x, 0.0, width, height, background);
    }

    let (l, t) = (x + (width - GLYPH) / 2.0, (height - GLYPH) / 2.0);
    let (r, b) = (l + GLYPH - 1.0, t + GLYPH - 1.0);
    let square = |l: f32, t: f32, r: f32, b: f32| [[l, t, r, t], [r, t, r, b], [r, b, l, b], [l, b, l, t]];
    match button {
        Button::Close => canvas.lines(&[[l, t, r, b], [r, t, l, b]], color),
        Button::Minimize => {
            let middle = t + GLYPH / 2.0;
            canvas.lines(&[[l, middle, r, middle]], color);
        }
        Button::Maximize if look.maximized => {
            canvas.lines(&square(l, t + 2.0, r - 2.0, b), color);
            // De la ventana de atrás se ve solo lo que asoma.
            canvas.lines(
                &[
                    [l + 2.0, t + 2.0, l + 2.0, t],
                    [l + 2.0, t, r, t],
                    [r, t, r, b - 2.0],
                    [r, b - 2.0, r - 2.0, b - 2.0],
                ],
                color,
            );
        }
        Button::Maximize => canvas.lines(&square(l, t, r, b), color),
    }
}
