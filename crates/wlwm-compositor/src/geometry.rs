//! Geometría de ventanas. Funciones puras: no conocen Wayland ni el estado del compositor.
//!
//! Las posiciones y tamaños son los del contenido de la ventana. El marco se dibuja alrededor.

use smithay::utils::{Logical, Point, Rectangle, Size};

pub type Rect = Rectangle<i32, Logical>;

/// Franja invisible alrededor del marco que también redimensiona.
const GRIP: i32 = 8;
/// Parte alta de la barra de título que redimensiona en vez de mover.
const TOP_GRIP: i32 = 4;
/// Largo de cada esquina, medido a lo largo del borde.
const CORNER: i32 = 16;
/// Lo que siempre queda a la vista de una ventana movida.
const MIN_VISIBLE: i32 = 80;
/// Lo mismo a lo alto, para las que no llevan barra de título.
const MIN_VISIBLE_HEIGHT: i32 = 24;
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

/// Botones de la barra de título.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

/// Parte del marco que está bajo un punto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePart {
    Title,
    Button(Button),
    Edge(Edges),
}

/// Cuánto marco lleva una ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trim {
    /// Alto de la barra de título.
    pub title: i32,
    /// Ancho de los otros tres bordes. Una ventana maximizada no los lleva.
    pub border: i32,
}

impl Trim {
    /// El cliente dibuja el suyo, o está en pantalla completa.
    pub const NONE: Self = Self { title: 0, border: 0 };
}

/// Medidas de los botones del título.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Caption {
    pub width: i32,
    pub close_width: i32,
    pub height: i32,
    /// Desde el borde de arriba del marco.
    pub top: i32,
    /// Hasta el borde derecho del contenido.
    pub right: i32,
    pub gap: i32,
}

impl Caption {
    pub fn new(metrics: &wlwm_theme::Window) -> Self {
        let width = metrics.caption_button_width;
        match metrics.caption {
            Some(own) => Self {
                width,
                close_width: own.close_width,
                height: own.height.min(metrics.titlebar_height - own.top).max(1),
                top: own.top,
                right: own.right,
                gap: own.gap,
            },
            None => Self {
                width,
                close_width: width,
                height: metrics.titlebar_height,
                ..Self::default()
            },
        }
    }
}

/// Todo lo que define el marco de una ventana, además de su tamaño.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shape {
    pub trim: Trim,
    pub caption: Caption,
    pub minimizable: bool,
    pub maximizable: bool,
    /// Se puede arrastrar de los bordes.
    pub resizable: bool,
}

impl Shape {
    /// Botones visibles, de derecha a izquierda.
    pub fn buttons(self) -> impl Iterator<Item = Button> {
        [
            (Button::Close, true),
            (Button::Maximize, self.maximizable),
            (Button::Minimize, self.minimizable),
        ]
        .into_iter()
        .filter_map(|(button, visible)| visible.then_some(button))
    }
}

/// Rectángulo que ocupa la ventana con su marco.
pub fn frame_rect(content: Rect, trim: Trim) -> Rect {
    let (title, border) = (trim.title, trim.border);
    Rect::new(
        (content.loc.x - border, content.loc.y - title).into(),
        (
            content.size.w.saturating_add(2 * border),
            content.size.h.saturating_add(title + border),
        )
            .into(),
    )
}

/// Contenido que, con su marco, ocupa `frame`.
pub fn content_rect(frame: Rect, trim: Trim) -> Rect {
    let (title, border) = (trim.title, trim.border);
    Rect::new(
        (frame.loc.x + border, frame.loc.y + title).into(),
        (
            (frame.size.w - 2 * border).max(1),
            (frame.size.h - title - border).max(1),
        )
            .into(),
    )
}

/// Rectángulo de la barra de título, incluidos los bordes laterales.
pub fn title_rect(content: Rect, trim: Trim) -> Rect {
    let frame = frame_rect(content, trim);
    Rect::new(frame.loc, (frame.size.w, trim.title).into())
}

pub fn button_rect(content: Rect, shape: Shape, button: Button) -> Option<Rect> {
    let caption = shape.caption;
    let mut right = content.loc.x + content.size.w - caption.right;
    for other in shape.buttons() {
        let width = match other {
            Button::Close => caption.close_width,
            _ => caption.width,
        };
        if other == button {
            let top = content.loc.y - shape.trim.title + caption.top;
            return Some(Rect::new(
                (right - width, top).into(),
                (width, caption.height).into(),
            ));
        }
        right -= width + caption.gap;
    }
    None
}

/// Qué parte del marco hay en `point`. `None` si está fuera o sobre el contenido.
pub fn frame_part(content: Rect, shape: Shape, point: Point<f64, Logical>) -> Option<FramePart> {
    if shape.trim == Trim::NONE {
        return None;
    }
    if shape.resizable {
        let edges = edges_at(frame_rect(content, shape.trim), shape.trim.border, point);
        if edges.any() {
            return Some(FramePart::Edge(edges));
        }
    }
    for button in shape.buttons() {
        if button_rect(content, shape, button).is_some_and(|rect| rect.to_f64().contains(point)) {
            return Some(FramePart::Button(button));
        }
    }
    title_rect(content, shape.trim)
        .to_f64()
        .contains(point)
        .then_some(FramePart::Title)
}

fn edges_at(frame: Rect, border: i32, point: Point<f64, Logical>) -> Edges {
    let (x, y) = (point.x, point.y);
    let left = f64::from(frame.loc.x);
    let top = f64::from(frame.loc.y);
    let right = left + f64::from(frame.size.w);
    let bottom = top + f64::from(frame.size.h);
    let grip = f64::from(GRIP);
    if x < left - grip || x >= right + grip || y < top - grip || y >= bottom + grip {
        return Edges::default();
    }

    let border = f64::from(border);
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
pub fn keep_reachable(content: Rect, trim: Trim, area: Rect) -> Point<i32, Logical> {
    let title = trim.title;
    let visible = MIN_VISIBLE.min(content.size.w);
    let min_x = area.loc.x + visible - content.size.w;
    let max_x = area.loc.x + area.size.w - visible;
    let min_y = area.loc.y + title;
    let max_y = area.loc.y + area.size.h - title.max(MIN_VISIBLE_HEIGHT) + title;
    Point::from((
        content.loc.x.min(max_x).max(min_x),
        content.loc.y.min(max_y).max(min_y),
    ))
}

/// Posición inicial en cascada; `index` cuenta las ventanas ya abiertas.
pub fn cascade(size: Size<i32, Logical>, trim: Trim, area: Rect, index: usize) -> Point<i32, Logical> {
    const STEP: i32 = 32;
    const SLOTS: usize = 8;
    let title = trim.title;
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

/// Parte de la pantalla que ocupa una ventana acoplada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    LeftQuarter,
    CenterHalf,
    RightQuarter,
}

impl Zone {
    /// De dónde a dónde va a lo ancho y a lo alto, en doceavos del área.
    fn span(self) -> ((i32, i32), (i32, i32)) {
        const FULL: (i32, i32) = (0, 12);
        const FIRST: (i32, i32) = (0, 6);
        const LAST: (i32, i32) = (6, 12);
        match self {
            Self::Left => (FIRST, FULL),
            Self::Right => (LAST, FULL),
            Self::TopLeft => (FIRST, FIRST),
            Self::TopRight => (LAST, FIRST),
            Self::BottomLeft => (FIRST, LAST),
            Self::BottomRight => (LAST, LAST),
            Self::LeftThird => ((0, 4), FULL),
            Self::CenterThird => ((4, 8), FULL),
            Self::RightThird => ((8, 12), FULL),
            Self::LeftTwoThirds => ((0, 8), FULL),
            Self::LeftQuarter => ((0, 3), FULL),
            Self::CenterHalf => ((3, 9), FULL),
            Self::RightQuarter => ((9, 12), FULL),
        }
    }

    /// Bordes de la pantalla que toca.
    pub fn edges(self) -> Edges {
        let ((left, right), (top, bottom)) = self.span();
        Edges {
            left: left == 0,
            right: right == 12,
            top: top == 0,
            bottom: bottom == 12,
        }
    }

    /// No toca ninguno de los costados.
    pub fn is_center(self) -> bool {
        let edges = self.edges();
        !edges.left && !edges.right
    }
}

/// Cómo se acomoda una ventana en su monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Floating,
    Snapped(Zone),
    Maximized,
    Fullscreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Resultado de pedir un acople con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Layout(Layout),
    Minimize,
    Keep,
}

/// Parte de `area` que ocupa una ventana acoplada, con su marco.
pub fn zone_rect(area: Rect, zone: Zone) -> Rect {
    let (across, down) = zone.span();
    let part = |(from, to): (i32, i32), length: i32| {
        // En 64 bits: el largo por doce puede no entrar en 32.
        let at = |twelfths: i32| (i64::from(length) * i64::from(twelfths) / 12) as i32;
        (at(from), at(to) - at(from))
    };
    let ((x, w), (y, h)) = (part(across, area.size.w), part(down, area.size.h));
    Rect::new(area.loc + Point::from((x, y)), (w, h).into())
}

/// Acople que corresponde a soltar una ventana con el puntero en `point`.
pub fn snap_at(output: Rect, point: Point<f64, Logical>) -> Option<Layout> {
    /// Distancia al borde que activa el acople.
    const EDGE: f64 = 2.0;
    /// Largo de las esquinas sobre los bordes laterales y superior.
    const CORNER: f64 = 48.0;
    let output = output.to_f64();
    let (x, y) = (point.x - output.loc.x, point.y - output.loc.y);
    if x < 0.0 || y < 0.0 || x > output.size.w || y > output.size.h {
        return None;
    }
    let left = x < EDGE;
    let right = x >= output.size.w - EDGE;
    let top = y < EDGE;
    let zone = if left || (top && x < CORNER) {
        match y {
            y if y < CORNER => Zone::TopLeft,
            y if y >= output.size.h - CORNER => Zone::BottomLeft,
            _ => Zone::Left,
        }
    } else if right || (top && x >= output.size.w - CORNER) {
        match y {
            y if y < CORNER => Zone::TopRight,
            y if y >= output.size.h - CORNER => Zone::BottomRight,
            _ => Zone::Right,
        }
    } else if top {
        return Some(Layout::Maximized);
    } else {
        return None;
    };
    Some(Layout::Snapped(zone))
}

/// Acople siguiente al pulsar Super y una flecha, como en Windows 10.
pub fn snap_step(layout: Layout, direction: Direction) -> Step {
    use Direction::{Down, Left, Right, Up};
    use Layout::{Floating, Fullscreen, Maximized, Snapped};
    let layout = match (layout, direction) {
        (Fullscreen, _) => return Step::Keep,
        (Floating, Down) | (Snapped(Zone::BottomLeft | Zone::BottomRight), Down) => return Step::Minimize,
        (Maximized, Up) => return Step::Keep,
        (Floating, Up) | (Snapped(Zone::TopLeft | Zone::TopRight), Up) => Maximized,
        (Maximized, Down) => Floating,
        (Floating | Maximized, Left) => Snapped(Zone::Left),
        (Floating | Maximized, Right) => Snapped(Zone::Right),
        (Snapped(zone), direction) => match (zone, direction) {
            (Zone::Left, Right) | (Zone::Right, Left) => Floating,
            (Zone::Left, Up) | (Zone::TopRight, Left) => Snapped(Zone::TopLeft),
            (Zone::Left, Down) | (Zone::BottomRight, Left) => Snapped(Zone::BottomLeft),
            (Zone::Right, Up) | (Zone::TopLeft, Right) => Snapped(Zone::TopRight),
            (Zone::Right, Down) | (Zone::BottomLeft, Right) => Snapped(Zone::BottomRight),
            (Zone::TopLeft, Down) | (Zone::BottomLeft, Up) => Snapped(Zone::Left),
            (Zone::TopRight, Down) | (Zone::BottomRight, Up) => Snapped(Zone::Right),
            (Zone::Left, Left) | (Zone::Right, Right) => return Step::Keep,
            (Zone::TopLeft | Zone::BottomLeft, Left) => return Step::Keep,
            (Zone::TopRight | Zone::BottomRight, Right) => return Step::Keep,
            // Los demás lugares salen solo del panel de diseños.
            (_, Left) => Snapped(Zone::Left),
            (_, Right) => Snapped(Zone::Right),
            (_, Up) => Maximized,
            (_, Down) => Floating,
        },
    };
    Step::Layout(layout)
}

/// Esquina de `rect` más cercana a `point`.
pub fn nearest_corner(rect: Rect, point: Point<f64, Logical>) -> Edges {
    let from_center = point - rect.to_f64().loc - rect.size.to_f64().downscale(2.0).to_point();
    let (left, top) = (from_center.x < 0.0, from_center.y < 0.0);
    Edges {
        left,
        right: !left,
        top,
        bottom: !top,
    }
}

/// Marco de una ventana que se suelta de su acople al arrastrarla: queda bajo el puntero, a la
/// misma proporción de su ancho. Si se tomó más abajo de lo que mide suelta, también de su alto.
pub fn torn_off(current: Rect, size: Size<i32, Logical>, pointer: Point<f64, Logical>) -> Rect {
    let width = f64::from(current.size.w.max(1));
    let ratio = ((pointer.x - f64::from(current.loc.x)) / width).clamp(0.0, 1.0);
    let x = (pointer.x - ratio * f64::from(size.w)).round() as i32;
    let below = pointer.y - f64::from(current.loc.y);
    let y = if below < f64::from(size.h) {
        current.loc.y
    } else {
        let ratio = (below / f64::from(current.size.h.max(1))).min(1.0);
        (pointer.y - ratio * f64::from(size.h)).round() as i32
    };
    Rect::new((x, y).into(), size)
}

/// Punto de `areas` más cercano a `point`.
pub fn nearest(areas: &[Rect], point: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
    let distance = |p: Point<f64, Logical>| (p.x - point.x).powi(2) + (p.y - point.y).powi(2);
    areas
        .iter()
        .map(|area| {
            let mut area = area.to_f64();
            // El último píxel, no el borde: ahí ya empieza el monitor de al lado.
            area.size -= (1.0, 1.0).into();
            point.constrain(area)
        })
        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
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

    const TITLEBAR: i32 = 34;
    const TITLE: Trim = Trim {
        title: TITLEBAR,
        border: 0,
    };
    const BOTH: Trim = Trim {
        title: TITLEBAR,
        border: 1,
    };

    const FULL: Shape = Shape {
        trim: BOTH,
        caption: Caption {
            width: 46,
            close_width: 46,
            height: 31,
            top: 0,
            right: 0,
            gap: 0,
        },
        minimizable: true,
        maximizable: true,
        resizable: true,
    };

    fn part(x: f64, y: f64) -> Option<FramePart> {
        frame_part(content(), FULL, (x, y).into())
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
    fn title_buttons_and_outside() {
        assert_eq!(part(200.0, 85.0), Some(FramePart::Title));
        assert_eq!(part(480.0, 85.0), Some(FramePart::Button(Button::Close)));
        assert_eq!(part(430.0, 85.0), Some(FramePart::Button(Button::Maximize)));
        assert_eq!(part(385.0, 85.0), Some(FramePart::Button(Button::Minimize)));
        assert_eq!(part(300.0, 250.0), None);
        assert_eq!(part(80.0, 250.0), None);
    }

    #[test]
    fn fixed_size_has_no_edges() {
        let shape = Shape {
            trim: BOTH,
            caption: Caption {
                width: 46,
                close_width: 46,
                height: 31,
                ..Caption::default()
            },
            ..Shape::default()
        };
        let part = |x: f64, y: f64| frame_part(content(), shape, (x, y).into());
        assert_eq!(part(95.0, 250.0), None);
        assert_eq!(part(300.0, 67.0), Some(FramePart::Title));
        // Sin los otros botones queda solo el de cerrar.
        assert_eq!(part(430.0, 85.0), Some(FramePart::Title));
        assert_eq!(part(480.0, 85.0), Some(FramePart::Button(Button::Close)));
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
        let at = |x: i32, y: i32| keep_reachable(Rect::new((x, y).into(), content().size), BOTH, area());
        assert_eq!(at(200, 200), (200, 200).into());
        assert_eq!(at(200, -500), (200, TITLEBAR).into());
        assert_eq!(at(200, 5000), (200, 800).into());
        assert_eq!(at(-5000, 200), (80 - 400, 200).into());
        assert_eq!(at(5000, 200), (1200, 200).into());
    }

    #[test]
    fn new_windows_start_inside_the_area() {
        for index in 0..20 {
            let loc = cascade(content().size, BOTH, area(), index);
            let frame = frame_rect(Rect::new(loc, content().size), BOTH);
            assert!(frame.loc.x >= 0 && frame.loc.y >= 0, "{index}: {frame:?}");
            assert!(loc.x + 400 <= 1280 && loc.y + 300 <= 800, "{index}: {loc:?}");
        }
        // Más grande que la pantalla: la barra de título queda a la vista.
        let loc = cascade((3000, 3000).into(), BOTH, area(), 3);
        assert_eq!(loc, (0, TITLEBAR).into());
    }

    #[test]
    fn dialogs_open_over_their_parent() {
        assert_eq!(centered((200, 100).into(), content()), (200, 200).into());
    }

    #[test]
    fn frame_and_content_are_inverse() {
        for trim in [Trim::NONE, TITLE, BOTH] {
            assert_eq!(content_rect(frame_rect(content(), trim), trim), content());
        }
    }

    #[test]
    fn zones_cover_the_area_without_gaps() {
        // Ancho y alto impares, y área que no empieza en el origen.
        let area = Rect::new((10, 40).into(), (1367, 727).into());
        let rect = |zone| zone_rect(area, zone);
        assert_eq!(rect(Zone::Left).merge(rect(Zone::Right)), area);
        assert_eq!(rect(Zone::Left).size.w + rect(Zone::Right).size.w, area.size.w);
        let corners = [Zone::TopLeft, Zone::TopRight, Zone::BottomLeft, Zone::BottomRight];
        let covered: i32 = corners.map(rect).iter().map(|r| r.size.w * r.size.h).sum();
        assert_eq!(covered, area.size.w * area.size.h);
        assert!(!rect(Zone::TopLeft).overlaps(rect(Zone::BottomRight)));
        for columns in [
            &[Zone::LeftThird, Zone::CenterThird, Zone::RightThird][..],
            &[Zone::LeftQuarter, Zone::CenterHalf, Zone::RightQuarter],
            &[Zone::LeftTwoThirds, Zone::RightThird],
        ] {
            let mut next = area.loc.x;
            for column in columns.iter().map(|zone| rect(*zone)) {
                assert_eq!((column.loc.x, column.size.h), (next, area.size.h));
                next += column.size.w;
            }
            assert_eq!(next, area.loc.x + area.size.w);
        }
    }

    #[test]
    fn zones_know_which_edges_they_touch() {
        let edges = |left, right, top, bottom| Edges {
            left,
            right,
            top,
            bottom,
        };
        assert_eq!(Zone::Left.edges(), edges(true, false, true, true));
        assert_eq!(Zone::BottomRight.edges(), edges(false, true, false, true));
        assert_eq!(Zone::CenterThird.edges(), edges(false, false, true, true));
        assert!(Zone::CenterHalf.is_center() && !Zone::LeftTwoThirds.is_center());
    }

    #[test]
    fn arrows_leave_the_zones_of_the_layout_panel() {
        let step = |direction| snap_step(Layout::Snapped(Zone::CenterThird), direction);
        assert_eq!(step(Direction::Left), Step::Layout(Layout::Snapped(Zone::Left)));
        assert_eq!(step(Direction::Right), Step::Layout(Layout::Snapped(Zone::Right)));
        assert_eq!(step(Direction::Up), Step::Layout(Layout::Maximized));
        assert_eq!(step(Direction::Down), Step::Layout(Layout::Floating));
    }

    #[test]
    fn dragging_to_an_edge_snaps() {
        let output = Rect::new((1280, 0).into(), (1280, 800).into());
        let at = |x: f64, y: f64| snap_at(output, (1280.0 + x, y).into());
        assert_eq!(at(0.0, 400.0), Some(Layout::Snapped(Zone::Left)));
        assert_eq!(at(1279.0, 400.0), Some(Layout::Snapped(Zone::Right)));
        assert_eq!(at(600.0, 0.0), Some(Layout::Maximized));
        assert_eq!(at(0.0, 10.0), Some(Layout::Snapped(Zone::TopLeft)));
        assert_eq!(at(20.0, 0.0), Some(Layout::Snapped(Zone::TopLeft)));
        assert_eq!(at(1279.0, 10.0), Some(Layout::Snapped(Zone::TopRight)));
        assert_eq!(at(0.0, 790.0), Some(Layout::Snapped(Zone::BottomLeft)));
        assert_eq!(at(1279.0, 790.0), Some(Layout::Snapped(Zone::BottomRight)));
        assert_eq!(at(600.0, 799.0), None);
        assert_eq!(at(600.0, 400.0), None);
        assert_eq!(at(-10.0, 400.0), None);
    }

    #[test]
    fn arrows_walk_through_the_zones() {
        use Direction::{Down, Left, Right, Up};
        let walk = |steps: &[Direction]| {
            steps
                .iter()
                .fold(Step::Layout(Layout::Floating), |step, direction| match step {
                    Step::Layout(layout) => snap_step(layout, *direction),
                    other => other,
                })
        };
        let zone = |zone| Step::Layout(Layout::Snapped(zone));
        assert_eq!(walk(&[Left]), zone(Zone::Left));
        assert_eq!(walk(&[Left, Up]), zone(Zone::TopLeft));
        assert_eq!(walk(&[Left, Up, Right]), zone(Zone::TopRight));
        assert_eq!(walk(&[Left, Up, Right, Down]), zone(Zone::Right));
        assert_eq!(walk(&[Left, Right]), Step::Layout(Layout::Floating));
        assert_eq!(walk(&[Left, Up, Up]), Step::Layout(Layout::Maximized));
        assert_eq!(walk(&[Up, Down]), Step::Layout(Layout::Floating));
        assert_eq!(walk(&[Up, Down, Down]), Step::Minimize);
        assert_eq!(walk(&[Right, Down, Down]), Step::Minimize);
        assert_eq!(walk(&[Up, Up]), Step::Keep);
        assert_eq!(snap_step(Layout::Fullscreen, Left), Step::Keep);
    }

    #[test]
    fn torn_off_window_stays_under_the_pointer() {
        let maximized = Rect::from_size((1280, 800).into());
        let size = (400, 300).into();
        let rect = torn_off(maximized, size, (640.0, 10.0).into());
        assert_eq!(rect.loc, (440, 0).into());
        assert_eq!(torn_off(maximized, size, (1280.0, 10.0).into()).loc.x, 880);
        assert_eq!(torn_off(maximized, size, (0.0, 10.0).into()).loc.x, 0);
        // Tomada del contenido, más abajo que el alto que recupera.
        assert_eq!(
            torn_off(maximized, size, (640.0, 600.0).into()).loc,
            (440, 375).into()
        );
    }

    #[test]
    fn corners_split_the_window_in_four() {
        let rect = Rect::new((100, 100).into(), (400, 300).into());
        let corner = |x, y| {
            let edges = nearest_corner(rect, Point::from((x, y)));
            assert!(edges.left != edges.right && edges.top != edges.bottom);
            (edges.left, edges.top)
        };
        assert_eq!(corner(110.0, 110.0), (true, true));
        assert_eq!(corner(490.0, 110.0), (false, true));
        assert_eq!(corner(290.0, 260.0), (true, false));
        assert_eq!(corner(310.0, 260.0), (false, false));
    }

    #[test]
    fn pointer_stays_on_some_monitor() {
        let areas = [
            Rect::from_size((1280, 800).into()),
            Rect::new((1280, 0).into(), (800, 600).into()),
        ];
        assert_eq!(
            nearest(&areas, (100.0, 100.0).into()),
            Some((100.0, 100.0).into())
        );
        // Debajo del segundo monitor, que es más bajo.
        let point = nearest(&areas, (1900.0, 700.0).into()).unwrap();
        assert!(
            point.x == 1900.0 && point.y < 600.0 && point.y > 598.0,
            "{point:?}"
        );
        assert_eq!(nearest(&[], (1.0, 1.0).into()), None);
    }
}
