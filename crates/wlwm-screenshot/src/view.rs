//! Lo que se ve al elegir una zona o un monitor.

use wlwm_theme::Skin;
use wlwm_ui::{Align, Color, Fonts, Image, Label, Length, Node, Rect, Scene, Style};

const WHITE: Color = Color::rgb(0xff, 0xff, 0xff);
const DIM: Color = Color {
    a: 0x80,
    ..Color::rgb(0, 0, 0)
};
const HINT: Color = Color {
    a: 0xe6,
    ..Color::rgb(0x20, 0x20, 0x20)
};

pub struct View<'a> {
    pub skin: &'a Skin,
    /// Lo capturado, si se eligió congelar la pantalla.
    pub image: Option<&'a Image>,
    /// Zona elegida, medida desde este monitor. Puede salirse de él.
    pub area: Option<Rect>,
    /// Tamaño de lo elegido, en píxeles de la imagen.
    pub measure: Option<(u32, u32)>,
    pub hint: Option<&'a str>,
}

type Placed = ((f32, f32), Node<()>);

fn place(rect: Rect, node: Node<()>) -> Placed {
    let node = node
        .width(Length::Fixed(rect.width))
        .height(Length::Fixed(rect.height));
    ((rect.x, rect.y), node)
}

fn block(rect: Rect, style: Style) -> Placed {
    place(rect, Node::space(rect.width, rect.height).style(style))
}

/// Lo que rodea a `hole` dentro de `all`.
fn around(all: Rect, hole: Rect) -> [Rect; 4] {
    let (right, bottom) = (hole.x + hole.width, hole.y + hole.height);
    [
        Rect::new(0.0, 0.0, all.width, hole.y),
        Rect::new(0.0, bottom, all.width, all.height - bottom),
        Rect::new(0.0, hole.y, hole.x, hole.height),
        Rect::new(right, hole.y, all.width - right, hole.height),
    ]
}

impl View<'_> {
    pub fn scene(&self, size: (u32, u32), fonts: &mut Fonts) -> Scene<()> {
        let all = Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32);
        let mut parts = Vec::new();
        if let Some(image) = self.image {
            parts.push(place(all, Node::image(image.clone())));
        }
        let seen = self.area.map(|area| area.intersection(all));
        match seen.filter(|area| area.width > 0.0 && area.height > 0.0) {
            None => parts.push(block(all, Style::fill(DIM))),
            Some(area) => {
                let dark = around(all, area).into_iter();
                let dark = dark.filter(|rect| rect.width > 0.0 && rect.height > 0.0);
                parts.extend(dark.map(|rect| block(rect, Style::fill(DIM))));
                parts.push(block(area, Style::default().border(1.0, WHITE)));
                if let Some((width, height)) = self.measure {
                    let text = format!("{width} × {height}");
                    let above = area.y - 28.0;
                    let y = if above >= 0.0 { above } else { area.y + 4.0 };
                    self.note(&mut parts, fonts, all, &text, |wide| {
                        (area.x.min(all.width - wide).max(0.0), y)
                    });
                }
            }
        }
        if let Some(hint) = self.hint {
            self.note(&mut parts, fonts, all, hint, |wide| {
                (((all.width - wide) / 2.0).round().max(0.0), 24.0)
            });
        }
        let root = Node::stack(parts)
            .width(Length::Fixed(all.width))
            .height(Length::Fixed(all.height));
        Scene::new(root, (all.width, all.height), fonts, None)
    }

    fn note(
        &self,
        parts: &mut Vec<Placed>,
        fonts: &mut Fonts,
        all: Rect,
        text: &str,
        at: impl FnOnce(f32) -> (f32, f32),
    ) {
        let label = Label::new(text, WHITE).align(Align::Center);
        let wide = (fonts.measure(&label, all.width).0.ceil() + 24.0).min(all.width);
        let (x, y) = at(wide);
        let rect = Rect::new(x, y, wide, 24.0);
        let radius = self.skin.radius.control;
        parts.push(block(rect, Style::fill(HINT).radius(radius)));
        parts.push(place(rect, Node::label(label)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shade_covers_everything_but_the_hole() {
        let all = Rect::new(0.0, 0.0, 100.0, 80.0);
        let hole = Rect::new(10.0, 20.0, 30.0, 40.0);
        let area = |rect: Rect| rect.width * rect.height;
        let parts = around(all, hole);
        assert_eq!(parts.map(area).iter().sum::<f32>() + area(hole), area(all));
        assert!(parts.iter().all(|part| !part.overlaps(hole)));
    }
}
