//! Geometría de ventanas. Funciones puras: no conocen Wayland ni el estado del compositor.
//!
//! Las posiciones y tamaños son los del contenido de la ventana. El marco se dibuja alrededor.

use smithay::utils::{Logical, Point, Rectangle, Size};

pub type Rect = Rectangle<i32, Logical>;

/// Medidas del marco provisorio. En la Fase 2 salen de la skin activa.
pub const TITLEBAR: i32 = 34;
pub const BUTTON_WIDTH: i32 = 46;
pub const BORDER: i32 = 1;

/// Franja invisible alrededor del marco que también redimensiona.
const GRIP: i32 = 8;
/// Parte alta de la barra de título que redimensiona en vez de mover.
const TOP_GRIP: i32 = 4;
/// Largo de cada esquina, medido a lo largo del borde.
const CORNER: i32 = 16;
/// Lo que siempre queda a la vista de una ventana movida.
const MIN_VISIBLE: i32 = 80;
/// Tope para tamaños que elige el cliente; evita desbordes al sumar.
const MAX_SIZE: i32 = 1 << 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
}

/// Parte del marco que está bajo un punto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePart {
    Title,
    Close,
    Edge(Edges),
}

/// Rectángulo que ocupa la ventana con su marco.
pub fn frame_rect(content: Rect) -> Rect {
    Rect::new(
        (content.loc.x - BORDER, content.loc.y - TITLEBAR).into(),
        (content.size.w + 2 * BORDER, content.size.h + TITLEBAR + BORDER).into(),
    )
}

/// Rectángulo de la barra de título, incluidos los bordes laterales.
pub fn title_rect(content: Rect) -> Rect {
    let frame = frame_rect(content);
    Rect::new(frame.loc, (frame.size.w, TITLEBAR).into())
}

pub fn close_rect(content: Rect) -> Rect {
    let right = content.loc.x + content.size.w;
    Rect::new(
        (right - BUTTON_WIDTH, content.loc.y - TITLEBAR).into(),
        (BUTTON_WIDTH, TITLEBAR).into(),
    )
}

/// Qué parte del marco hay en `point`. `None` si está fuera o sobre el contenido.
pub fn frame_part(content: Rect, resizable: bool, point: Point<f64, Logical>) -> Option<FramePart> {
    let frame = frame_rect(content);
    if resizable {
        let edges = edges_at(frame, point);
        if edges.any() {
            return Some(FramePart::Edge(edges));
        }
    }
    if close_rect(content).to_f64().contains(point) {
        Some(FramePart::Close)
    } else if title_rect(content).to_f64().contains(point) {
        Some(FramePart::Title)
    } else {
        None
    }
}

fn edges_at(frame: Rect, point: Point<f64, Logical>) -> Edges {
    let (x, y) = (point.x, point.y);
    let left = f64::from(frame.loc.x);
    let top = f64::from(frame.loc.y);
    let right = left + f64::from(frame.size.w);
    let bottom = top + f64::from(frame.size.h);
    let grip = f64::from(GRIP);
    if x < left - grip || x >= right + grip || y < top - grip || y >= bottom + grip {
        return Edges::default();
    }

    let border = f64::from(BORDER);
    let mut edges = Edges {
        left: x < left + border,
        right: x >= right - border,
        top: y < top + f64::from(TOP_GRIP),
        bottom: y >= bottom - border,
    };
    // Cerca de una esquina, un borde arrastra también al vecino.
    let corner = f64::from(CORNER);
    if edges.left || edges.right {
        edges.top |= y < top + corner;
        edges.bottom |= y >= bottom - corner;
    } else if edges.top || edges.bottom {
        edges.left |= x < left + corner;
        edges.right |= x >= right - corner;
    }
    edges
}

/// Tamaño que resulta de arrastrar `edges` una distancia `delta`.
///
/// `min` y `max` son los que declaró el cliente; 0 en `max` significa sin límite.
pub fn resized(
    initial: Size<i32, Logical>,
    edges: Edges,
    delta: Point<f64, Logical>,
    min: Size<i32, Logical>,
    max: Size<i32, Logical>,
) -> Size<i32, Logical> {
    let axis = |initial: i32, before: bool, after: bool, delta: f64, min: i32, max: i32| {
        let size = match (before, after) {
            (true, _) => f64::from(initial) - delta,
            (_, true) => f64::from(initial) + delta,
            _ => return initial,
        };
        let max = if max > 0 { max.min(MAX_SIZE) } else { MAX_SIZE };
        // El mínimo gana si el cliente declaró un máximo menor.
        (size.round() as i32).min(max).max(min.clamp(1, MAX_SIZE))
    };
    Size::from((
        axis(initial.w, edges.left, edges.right, delta.x, min.w, max.w),
        axis(initial.h, edges.top, edges.bottom, delta.y, min.h, max.h),
    ))
}

/// Posición que deja quietos los bordes opuestos a los que se arrastran.
pub fn anchored(initial: Rect, edges: Edges, size: Size<i32, Logical>) -> Point<i32, Logical> {
    let mut loc = initial.loc;
    if edges.left {
        loc.x += initial.size.w - size.w;
    }
    if edges.top {
        loc.y += initial.size.h - size.h;
    }
    loc
}

/// Acerca una posición para que la ventana se pueda volver a agarrar.
pub fn keep_reachable(content: Rect, framed: bool, area: Rect) -> Point<i32, Logical> {
    let title = if framed { TITLEBAR } else { 0 };
    let visible = MIN_VISIBLE.min(content.size.w);
    let min_x = area.loc.x + visible - content.size.w;
    let max_x = area.loc.x + area.size.w - visible;
    let min_y = area.loc.y + title;
    let max_y = area.loc.y + area.size.h - TITLEBAR + title;
    Point::from((
        content.loc.x.min(max_x).max(min_x),
        content.loc.y.min(max_y).max(min_y),
    ))
}

/// Posición inicial en cascada; `index` cuenta las ventanas ya abiertas.
pub fn cascade(size: Size<i32, Logical>, framed: bool, area: Rect, index: usize) -> Point<i32, Logical> {
    const STEP: i32 = 32;
    const SLOTS: usize = 8;
    let title = if framed { TITLEBAR } else { 0 };
    let offset = STEP * (1 + (index % SLOTS) as i32);
    // Si no entra con el corrimiento, se pega al borde inferior derecho del área.
    let x = offset.min(area.size.w - size.w).max(0);
    let y = (offset + title).min(area.size.h - size.h).max(title);
    area.loc + Point::from((x, y))
}

/// Posición centrada sobre la ventana madre.
pub fn centered(size: Size<i32, Logical>, parent: Rect) -> Point<i32, Logical> {
    Point::from((
        parent.loc.x + (parent.size.w - size.w) / 2,
        parent.loc.y + (parent.size.h - size.h) / 2,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_size((1280, 800).into())
    }

    fn content() -> Rect {
        Rect::new((100, 100).into(), (400, 300).into())
    }

    fn none() -> Size<i32, Logical> {
        Size::default()
    }

    fn part(x: f64, y: f64) -> Option<FramePart> {
        frame_part(content(), true, (x, y).into())
    }

    fn edges(names: &str) -> Edges {
        Edges {
            left: names.contains('l'),
            right: names.contains('r'),
            top: names.contains('t'),
            bottom: names.contains('b'),
        }
    }

    #[test]
    fn eight_edges_are_found() {
        for (x, y, names) in [
            (95.0, 250.0, "l"),
            (504.0, 250.0, "r"),
            (300.0, 63.0, "t"),
            (300.0, 404.0, "b"),
            (95.0, 63.0, "lt"),
            (504.0, 63.0, "rt"),
            (95.0, 404.0, "lb"),
            (504.0, 404.0, "rb"),
        ] {
            assert_eq!(part(x, y), Some(FramePart::Edge(edges(names))), "{names}");
        }
    }

    #[test]
    fn corners_reach_along_the_edge() {
        assert_eq!(part(95.0, 75.0), Some(FramePart::Edge(edges("lt"))));
        assert_eq!(part(490.0, 404.0), Some(FramePart::Edge(edges("rb"))));
    }

    #[test]
    fn title_close_and_outside() {
        assert_eq!(part(200.0, 85.0), Some(FramePart::Title));
        assert_eq!(part(480.0, 85.0), Some(FramePart::Close));
        assert_eq!(part(300.0, 250.0), None);
        assert_eq!(part(80.0, 250.0), None);
    }

    #[test]
    fn fixed_size_has_no_edges() {
        assert_eq!(frame_part(content(), false, (95.0, 250.0).into()), None);
        assert_eq!(
            frame_part(content(), false, (300.0, 67.0).into()),
            Some(FramePart::Title)
        );
    }

    #[test]
    fn resizing_keeps_the_opposite_edge() {
        for names in ["l", "r", "t", "b", "lt", "rt", "lb", "rb"] {
            let edges = edges(names);
            let size = resized(content().size, edges, (30.0, 20.0).into(), none(), none());
            let after = Rect::new(anchored(content(), edges, size), size);
            let (old, new) = (content(), after);
            if edges.left {
                assert_eq!(new.loc.x, old.loc.x + 30, "{names}");
            } else {
                assert_eq!(new.loc.x, old.loc.x, "{names}");
            }
            if !edges.right {
                assert_eq!(new.loc.x + new.size.w, old.loc.x + old.size.w, "{names}");
            }
            if edges.top {
                assert_eq!(new.loc.y, old.loc.y + 20, "{names}");
            } else {
                assert_eq!(new.loc.y, old.loc.y, "{names}");
            }
            if !edges.bottom {
                assert_eq!(new.loc.y + new.size.h, old.loc.y + old.size.h, "{names}");
            }
        }
    }

    #[test]
    fn client_limits_are_respected() {
        let drag = |dx: f64, min: i32, max: i32| {
            resized(
                content().size,
                edges("r"),
                (dx, 0.0).into(),
                (min, 0).into(),
                (max, 0).into(),
            )
            .w
        };
        assert_eq!(drag(-1000.0, 250, 0), 250);
        assert_eq!(drag(1000.0, 0, 600), 600);
        assert_eq!(drag(-1000.0, 0, 0), 1);
        // Límites absurdos: no desbordan ni entran en pánico.
        assert_eq!(drag(0.0, 700, 600), 700);
        assert_eq!(drag(f64::MAX, i32::MAX, i32::MAX), MAX_SIZE);
        assert_eq!(drag(f64::NAN, 0, 0), 1);
    }

    #[test]
    fn title_bar_never_leaves_the_area() {
        let at = |x: i32, y: i32| keep_reachable(Rect::new((x, y).into(), content().size), true, area());
        assert_eq!(at(200, 200), (200, 200).into());
        assert_eq!(at(200, -500), (200, TITLEBAR).into());
        assert_eq!(at(200, 5000), (200, 800).into());
        assert_eq!(at(-5000, 200), (80 - 400, 200).into());
        assert_eq!(at(5000, 200), (1200, 200).into());
    }

    #[test]
    fn new_windows_start_inside_the_area() {
        for index in 0..20 {
            let loc = cascade(content().size, true, area(), index);
            let frame = frame_rect(Rect::new(loc, content().size));
            assert!(frame.loc.x >= 0 && frame.loc.y >= 0, "{index}: {frame:?}");
            assert!(loc.x + 400 <= 1280 && loc.y + 300 <= 800, "{index}: {loc:?}");
        }
        // Más grande que la pantalla: la barra de título queda a la vista.
        let loc = cascade((3000, 3000).into(), true, area(), 3);
        assert_eq!(loc, (0, TITLEBAR).into());
    }

    #[test]
    fn dialogs_open_over_their_parent() {
        assert_eq!(centered((200, 100).into(), content()), (200, 200).into());
    }
}
