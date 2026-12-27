//! Marco que dibuja el servidor alrededor de una ventana.

use smithay::{
    backend::renderer::{
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
        gles::{GlesError, GlesRenderer},
    },
    utils::{Logical, Physical, Point, Size},
};
use wlwm_theme::{Color, Colors, Skin};
use wlwm_ui::{Canvas, Fonts, Label, Rect as Area};

use crate::{
    geometry::{Button, Rect, Shape, Trim, frame_rect, title_rect},
    paint::{Picture, solid},
    render::Element,
    shapes::{Drawn, Plate},
};

/// Entre el ícono y el título.
const ICON_GAP: f32 = 5.0;

/// De qué depende el dibujo de la barra de título. Si no cambia, se reutiliza la textura.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub title: String,
    pub icon: Option<wlwm_ui::Image>,
    pub active: bool,
    pub hovered: Option<Button>,
    pub shape: Shape,
    pub maximized: bool,
    /// Ni acomodada ni maximizada.
    pub floating: bool,
    /// Radio de las esquinas de afuera.
    pub radius: i32,
}

#[derive(Default)]
pub struct Frame {
    left: SolidColorBuffer,
    right: SolidColorBuffer,
    bottom: SolidColorBuffer,
    /// Borde y sombra de una ventana suelta.
    plate: Drawn,
    title: Option<Title>,
}

struct Title {
    look: Look,
    width: i32,
    scale: f64,
    picture: Picture,
}

impl Frame {
    /// Elementos del marco. `content` va en coordenadas del monitor.
    pub fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        fonts: &mut Fonts,
        skin: &Skin,
        content: Rect,
        scale: f64,
        look: Look,
    ) -> Result<Vec<Element>, GlesError> {
        let trim = look.shape.trim;
        let mut elements = Vec::with_capacity(4);
        if trim == Trim::NONE {
            return Ok(elements);
        }
        let color = if look.active {
            skin.colors.window_border
        } else {
            skin.colors.window_border_inactive
        };
        let frame = frame_rect(content, trim);
        let mut plate = Plate::new(frame, look.radius);
        plate.border = (trim.border, color);
        plate.shadow = (skin.shadow.window, skin.colors.shadow);
        // Acomodada llega hasta el borde de su lugar: no hay dónde ver la sombra.
        let plate = look
            .floating
            .then(|| self.plate.element(renderer, plate, scale))
            .flatten();
        let physical =
            |loc: Point<i32, Logical>| -> Point<i32, Physical> { loc.to_physical_precise_round(scale) };

        let title = title_rect(content, trim);
        let current = self
            .title
            .as_ref()
            .is_some_and(|t| t.look == look && t.width == title.size.w && t.scale == scale);
        if !current {
            self.title = draw_title(fonts, skin, &look, title.size.w, scale).map(|picture| Title {
                look,
                width: title.size.w,
                scale,
                picture,
            });
        }
        if let Some(drawn) = &self.title {
            let element = drawn
                .picture
                .element(renderer, physical(title.loc), Kind::Unspecified)?;
            elements.push(Element::Memory(element));
        }

        let border = trim.border;
        if let Some(plate) = plate {
            elements.push(Element::Plate(plate));
        } else if border > 0 {
            let color = solid(color);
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

fn draw_title(fonts: &mut Fonts, skin: &Skin, look: &Look, width: i32, scale: f64) -> Option<Picture> {
    let colors = &skin.colors;
    let trim = look.shape.trim;
    let mut canvas = Canvas::new(width, trim.title, scale)?;
    let (full, height) = (width as f32, trim.title as f32);
    canvas.fill(Area::new(0.0, 0.0, full, height), colors.window_title_background);

    let mut right = (width - trim.border) as f32;
    for button in look.shape.buttons() {
        right -= look.shape.button_width as f32;
        draw_button(&mut canvas, colors, look, button, right);
    }
    let mut left = skin.window.title_margin as f32;
    if let Some(icon) = &look.icon {
        let size = skin.window.icon_size as f32;
        canvas.image(Area::new(left, (height - size) / 2.0, size, size), icon);
        left += size + ICON_GAP;
    }
    let label = Label::new(look.title.as_str(), title_color(colors, look));
    canvas.text(
        fonts,
        Area::new(left, 0.0, right - left - skin.window.title_margin as f32, height),
        &label,
    );
    if look.radius > 0 {
        // Las esquinas de abajo quedan fuera de la imagen.
        let (border, radius) = (trim.border as f32, look.radius as f32);
        let inside = Area::new(border, border, full - 2.0 * border, height + 2.0 * radius);
        canvas.cut_corners(inside, (radius - border).max(0.0));
    }
    Some(Picture::from_canvas(&canvas, (width, trim.title).into()))
}

fn title_color(colors: &Colors, look: &Look) -> Color {
    if look.active {
        colors.window_title_text
    } else {
        colors.window_title_text_inactive
    }
}

fn draw_button(canvas: &mut Canvas, colors: &Colors, look: &Look, button: Button, x: f32) {
    const GLYPH: f32 = 10.0;
    let (width, height) = (look.shape.button_width as f32, look.shape.trim.title as f32);
    let hovered = look.hovered == Some(button);
    let color = match button {
        Button::Close if hovered => colors.close_button_glyph_hover,
        _ if hovered => colors.window_title_text,
        _ => title_color(colors, look),
    };
    if hovered {
        let background = if button == Button::Close {
            colors.close_button_hover
        } else {
            colors.caption_button_hover
        };
        canvas.fill(Area::new(x, 0.0, width, height), background);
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
