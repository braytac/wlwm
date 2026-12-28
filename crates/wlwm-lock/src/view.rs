//! Lo que se ve con la pantalla bloqueada.

use wlwm_theme::{Color, Skin};
use wlwm_ui::{Align, Fonts, Image, Label, Length, Node, Rect, Scene, Style};

use crate::i18n::Texts;

/// Sobre el fondo de pantalla, mientras se pide la contraseña.
const DIM: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 90,
};
const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};
const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};
const SHADOW: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 120,
};
/// Lado del ícono de los botones.
const ICON: f32 = 16.0;
/// Puntos de la contraseña a la vista. Los de más no dicen nada.
const DOTS: usize = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    Submit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Protector en negro.
    Blank,
    Clock,
    SignIn,
}

pub struct View<'a> {
    pub skin: &'a Skin,
    pub texts: &'a Texts,
    pub stage: Stage,
    /// Este monitor muestra solo el fondo: el teclado está en otro.
    pub aside: bool,
    pub wallpaper: Option<&'a Image>,
    pub time: &'a str,
    pub date: &'a str,
    pub name: &'a str,
    /// La del usuario, ya redonda, o un símbolo.
    pub picture: Option<&'a Image>,
    pub arrow: Option<&'a Image>,
    /// Letras escritas.
    pub typed: usize,
    /// Lo que pregunta PAM, si no es la contraseña.
    pub question: Option<&'a str>,
    /// Aviso debajo del campo.
    pub notice: Option<&'a str>,
    pub checking: bool,
    pub caps: bool,
    /// Distribución de teclado, si hay más de una.
    pub layout: Option<&'a str>,
}

type Placed = ((f32, f32), Node<Msg>);

fn block(rect: Rect, color: Color) -> Placed {
    let node = Node::space(rect.width, rect.height).style(Style::fill(color));
    ((rect.x, rect.y), node)
}

fn text(rect: Rect, label: Label) -> Placed {
    let node = Node::label(label)
        .width(Length::Fixed(rect.width))
        .height(Length::Fixed(rect.height));
    ((rect.x, rect.y), node)
}

fn picture(rect: Rect, image: &Image) -> Placed {
    let node = Node::image(image.clone())
        .width(Length::Fixed(rect.width))
        .height(Length::Fixed(rect.height));
    ((rect.x, rect.y), node)
}

fn on_wallpaper(text: &str, size: u16) -> Label {
    let mut label = Label::new(text, WHITE).size(size);
    label.shadow = Some(SHADOW);
    label
}

/// Alto de un renglón, como lo calcula `wlwm-ui`.
fn line(size: u16) -> f32 {
    (f32::from(size) * 4.0 / 3.0).ceil()
}

impl View<'_> {
    pub fn scene(&self, size: (u32, u32), fonts: &mut Fonts, pointer: Option<(f64, f64)>) -> Scene<Msg> {
        let room = (size.0 as f32, size.1 as f32);
        let all = Rect::new(0.0, 0.0, room.0, room.1);
        let mut parts = Vec::new();
        if self.stage == Stage::Blank {
            parts.push(block(all, BLACK));
        } else {
            match self.wallpaper {
                Some(image) => parts.push(picture(all, image)),
                None => parts.push(block(all, self.skin.colors.desktop_background)),
            }
            match self.stage {
                _ if self.aside => {}
                Stage::SignIn => {
                    parts.push(block(all, DIM));
                    self.sign_in(&mut parts, room);
                }
                _ => self.clock(&mut parts, room),
            }
        }
        let root = Node::stack(parts)
            .width(Length::Fixed(room.0))
            .height(Length::Fixed(room.1));
        Scene::new(root, room, fonts, pointer)
    }

    fn clock(&self, parts: &mut Vec<Placed>, (width, height): (f32, f32)) {
        let lock = &self.skin.lock_screen;
        let [side, edge] = lock.margin.map(|margin| margin as f32);
        let (time, date) = (line(lock.time_size), line(lock.date_size));
        let (top, align) = if lock.centered {
            (edge, Align::Center)
        } else {
            (height - edge - time - date, Align::Start)
        };
        let wide = (width - 2.0 * side).max(0.0);
        for (y, tall, content, size) in [
            (top, time, self.time, lock.time_size),
            (top + time, date, self.date, lock.date_size),
        ] {
            let mut label = on_wallpaper(content, size).align(align);
            label.bold = lock.centered;
            parts.push(text(Rect::new(side, y, wide, tall), label));
        }
    }

    fn sign_in(&self, parts: &mut Vec<Placed>, (width, height): (f32, f32)) {
        let (lock, colors) = (&self.skin.lock_screen, &self.skin.colors);
        let side = lock.picture as f32;
        let [field_width, field_height] = lock.field.map(|side| side as f32);
        let name = line(lock.name_size);
        let tall = side + 12.0 + name + 20.0 + field_height;
        // En una pantalla baja se corre hacia arriba para que el campo siempre se vea.
        let top = (height * 0.25).min(height - tall - 80.0).max(0.0);
        let center = |wide: f32| ((width - wide) / 2.0).round();
        if let Some(image) = self.picture {
            parts.push(picture(Rect::new(center(side), top, side, side), image));
        }
        let mut y = top + side + 12.0;
        let label = on_wallpaper(self.name, lock.name_size).align(Align::Center);
        parts.push(text(Rect::new(0.0, y, width, name), label));
        y += name + 20.0;

        let left = center(field_width);
        let radius = self.skin.radius.control;
        let frame = Style::fill(colors.panel_background)
            .border(1.0, colors.accent)
            .radius(radius);
        let field = Node::space(field_width, field_height).style(frame);
        parts.push(((left, y), field));
        let inside = Rect::new(left + 10.0, y, field_width - field_height - 14.0, field_height);
        if self.checking {
            let label = Label::new(self.texts.checking.as_str(), colors.panel_text_secondary);
            parts.push(text(inside, label));
        } else if self.typed == 0 {
            let question = self.question.unwrap_or(&self.texts.password);
            parts.push(text(inside, Label::new(question, colors.panel_text_secondary)));
        } else {
            let dots = "•".repeat(self.typed.min(DOTS));
            parts.push(text(inside, Label::new(dots, colors.panel_text)));
        }
        if !self.checking {
            let button = Node::space(field_height, field_height)
                .style(Style::default().radius(radius))
                .hover(Style::fill(colors.row_hover).radius(radius))
                .on(Msg::Submit);
            parts.push(((left + field_width - field_height, y), button));
            if let Some(arrow) = self.arrow {
                let inset = (field_height - ICON) / 2.0;
                let x = left + field_width - field_height + inset;
                parts.push(picture(Rect::new(x, y + inset, ICON, ICON), arrow));
            }
        }
        y += field_height + 12.0;
        let caps = self.caps.then_some(self.texts.caps.as_str());
        for content in [self.notice, caps, self.layout].into_iter().flatten() {
            let label = on_wallpaper(content, 14).align(Align::Center).lines(2);
            let area = Rect::new(24.0, y, (width - 48.0).max(0.0), line(14));
            parts.push(text(area, label));
            y += line(14) + 6.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wlwm_theme::Mode;

    fn scene(size: (u32, u32), change: impl FnOnce(&mut View)) -> Scene<Msg> {
        let (skin, texts) = (Skin::builtin(Mode::Dark), Texts::new("es"));
        let mut view = View {
            skin: &skin,
            texts: &texts,
            stage: Stage::SignIn,
            aside: false,
            wallpaper: None,
            time: "15:04",
            date: "viernes, 2 de enero",
            name: "Ana",
            picture: None,
            arrow: None,
            typed: 0,
            question: None,
            notice: None,
            checking: false,
            caps: false,
            layout: None,
        };
        change(&mut view);
        view.scene(size, &mut Fonts::new(&skin.fonts), None)
    }

    #[test]
    fn the_field_is_always_on_the_screen() {
        for size in [(1920, 1080), (1280, 800), (800, 480)] {
            let place = scene(size, |_| {}).place_of(&Msg::Submit).unwrap();
            assert!(
                place.y >= 0.0 && place.y + place.height <= size.1 as f32,
                "{size:?}"
            );
            assert!(place.x + place.width <= size.0 as f32);
        }
    }

    #[test]
    fn only_the_sign_in_page_accepts_the_password() {
        let has_button = |scene: Scene<Msg>| scene.place_of(&Msg::Submit).is_some();
        let size = (1280, 800);
        assert!(!has_button(scene(size, |view| view.stage = Stage::Clock)));
        assert!(!has_button(scene(size, |view| view.stage = Stage::Blank)));
        assert!(!has_button(scene(size, |view| view.aside = true)));
        assert!(!has_button(scene(size, |view| view.checking = true)));
    }
}
