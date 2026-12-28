//! Descripción de una interfaz y ubicación de sus partes.

use wlwm_theme::{Color, Fill};

use crate::{Canvas, Fonts, Image, Label, Region};

/// Zonas a redibujar como máximo; si hay más, se unen.
const MAX_DAMAGE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn contains(self, (x, y): (f64, f64)) -> bool {
        let inside = |value: f64, from: f32, size: f32| value >= from.into() && value < (from + size).into();
        inside(x, self.x, self.width) && inside(y, self.y, self.height)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }

    /// Lo que comparten. Queda vacío si no se tocan.
    pub fn intersection(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// Píxeles que ocupa, con la misma cuenta que usa el dibujo.
    fn pixels(self, scale: f64) -> Region {
        let edge = |value: f32| (f64::from(value) * scale).round() as i32;
        let (x, y) = (edge(self.x), edge(self.y));
        Region::new(
            x,
            y,
            edge(self.x + self.width) - x,
            edge(self.y + self.height) - y,
        )
    }

    /// Píxeles que toca, con uno de margen por el suavizado.
    fn region(self, scale: f64) -> Region {
        let edge = |value: f32| f64::from(value) * scale;
        let (x, y) = (edge(self.x).floor() as i32 - 1, edge(self.y).floor() as i32 - 1);
        let right = edge(self.x + self.width).ceil() as i32 + 1;
        let bottom = edge(self.y + self.height).ceil() as i32 + 1;
        Region::new(x, y, right - x, bottom - y)
    }
}

/// Medida de un lado.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    /// Lo que necesite el contenido.
    #[default]
    Fit,
    Fixed(f32),
    /// Lo que sobre, repartido entre los que lo piden.
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Color,
}

/// Fondo de un nodo.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Style {
    pub fill: Option<Fill>,
    /// Se dibuja encima del contenido.
    pub border: Option<Border>,
    /// Radio de las esquinas. El del nodo principal recorta toda la superficie.
    pub radius: f32,
    /// Reemplaza al color de los textos de adentro.
    pub text: Option<Color>,
}

impl Style {
    pub fn fill(fill: impl Into<Fill>) -> Self {
        Self {
            fill: Some(fill.into()),
            ..Self::default()
        }
    }

    pub fn filled(mut self, fill: impl Into<Fill>) -> Self {
        self.fill = Some(fill.into());
        self
    }

    pub fn text(mut self, color: Color) -> Self {
        self.text = Some(color);
        self
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border = Some(Border { width, color });
        self
    }

    pub fn radius(mut self, radius: i32) -> Self {
        self.radius = radius as f32;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Content<M> {
    Row(Vec<Node<M>>),
    Column(Vec<Node<M>>),
    /// Cada hijo en su posición.
    Stack(Vec<((f32, f32), Node<M>)>),
    /// Un hijo más alto que el lugar que tiene, corrido hacia arriba.
    Scroll(Box<Node<M>>, f32),
    Label(Label),
    Image(Image),
}

/// Parte de una interfaz. `M` es lo que se informa al usarla.
#[derive(Debug, Clone, PartialEq)]
pub struct Node<M> {
    width: Length,
    height: Length,
    padding: f32,
    gap: f32,
    centered: bool,
    style: Style,
    hover: Option<Style>,
    message: Option<M>,
    content: Content<M>,
}

impl<M> Node<M> {
    fn new(content: Content<M>) -> Self {
        Self {
            width: Length::Fit,
            height: Length::Fit,
            padding: 0.0,
            gap: 0.0,
            centered: false,
            style: Style::default(),
            hover: None,
            message: None,
            content,
        }
    }

    pub fn row(children: Vec<Self>) -> Self {
        Self::new(Content::Row(children))
    }

    pub fn column(children: Vec<Self>) -> Self {
        Self::new(Content::Column(children))
    }

    pub fn stack(children: Vec<((f32, f32), Self)>) -> Self {
        Self::new(Content::Stack(children))
    }

    /// Muestra la parte de `child` que empieza en `offset` y recorta el resto.
    pub fn scroll(child: Self, offset: f32) -> Self {
        Self::new(Content::Scroll(Box::new(child), offset))
    }

    /// Lugar vacío, o un bloque de color con [`Node::style`].
    pub fn space(width: f32, height: f32) -> Self {
        Self::new(Content::Stack(Vec::new()))
            .width(Length::Fixed(width))
            .height(Length::Fixed(height))
    }

    pub fn label(label: Label) -> Self {
        Self::new(Content::Label(label))
    }

    pub fn image(image: Image) -> Self {
        Self::new(Content::Image(image))
    }

    pub fn width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    pub fn height(mut self, height: Length) -> Self {
        self.height = height;
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    /// Separación entre hijos.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Centra a los hijos de una fila o columna en el sentido que no los acomoda.
    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Fondo con el puntero encima.
    pub fn hover(mut self, style: Style) -> Self {
        self.hover = Some(style);
        self
    }

    /// Hace que el nodo responda al puntero.
    pub fn on(mut self, message: M) -> Self {
        self.message = Some(message);
        self
    }

    /// Tamaño que toma con este ancho y sin límite de alto.
    pub fn size(&self, fonts: &mut Fonts, width: f32) -> (f32, f32) {
        self.measure(fonts, (width, f32::INFINITY))
    }

    /// Tamaño que toma si dispone de `room`. `Fill` cuenta como `Fit`.
    fn measure(&self, fonts: &mut Fonts, room: (f32, f32)) -> (f32, f32) {
        let fixed = |length, room| match length {
            Length::Fixed(value) => value,
            _ => room,
        };
        let inner = (
            (fixed(self.width, room.0) - 2.0 * self.padding).max(0.0),
            (fixed(self.height, room.1) - 2.0 * self.padding).max(0.0),
        );
        let known = |length| matches!(length, Length::Fixed(_));
        let content = if known(self.width) && known(self.height) {
            inner
        } else {
            self.content_size(fonts, inner)
        };
        let side = |length, content: f32| match length {
            Length::Fixed(value) => value,
            _ => content + 2.0 * self.padding,
        };
        (side(self.width, content.0), side(self.height, content.1))
    }

    fn content_size(&self, fonts: &mut Fonts, room: (f32, f32)) -> (f32, f32) {
        let gaps = |children: &[Self]| self.gap * children.len().saturating_sub(1) as f32;
        match &self.content {
            Content::Row(children) => {
                let start = (gaps(children), 0.0_f32);
                children.iter().fold(start, |(w, h), child| {
                    let size = child.measure(fonts, ((room.0 - w).max(0.0), room.1));
                    (w + size.0, h.max(size.1))
                })
            }
            Content::Column(children) => {
                let start = (0.0_f32, gaps(children));
                children.iter().fold(start, |(w, h), child| {
                    let size = child.measure(fonts, (room.0, (room.1 - h).max(0.0)));
                    (w.max(size.0), h + size.1)
                })
            }
            Content::Stack(children) => {
                children
                    .iter()
                    .fold((0.0_f32, 0.0_f32), |(w, h), ((x, y), child)| {
                        let size = child.measure(fonts, room);
                        (w.max(x + size.0), h.max(y + size.1))
                    })
            }
            Content::Scroll(child, _) => child.measure(fonts, (room.0, f32::INFINITY)),
            Content::Label(label) => fonts.measure(label, room.0),
            Content::Image(image) => {
                let (width, height) = image.size();
                (width as f32, height as f32)
            }
        }
    }
}

/// Lo que se dibuja, ya ubicado.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    rect: Rect,
    /// Lo que cae afuera no se ve.
    clip: Option<Rect>,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// Relleno y radio.
    Fill(Fill, f32),
    Border(Border, f32),
    Label(Label),
    Image(Image),
}

impl Item {
    /// Zona que puede pintar. La sombra de un texto cae un poco afuera.
    fn bounds(&self) -> Rect {
        let mut rect = self.rect;
        if matches!(self.kind, Kind::Label(_)) {
            rect.width += 1.0;
            rect.height += 1.0;
        }
        self.clip.map_or(rect, |clip| rect.intersection(clip))
    }

    fn draw(&self, canvas: &mut Canvas, fonts: &mut Fonts) {
        match &self.kind {
            Kind::Fill(color, radius) => canvas.fill_rounded(self.rect, *radius, *color),
            Kind::Border(border, radius) => {
                canvas.outline_rounded(self.rect, *radius, border.width, border.color);
            }
            Kind::Label(label) => canvas.text(fonts, self.rect, label),
            Kind::Image(image) => canvas.image(self.rect, image),
        }
    }
}

/// Algo que responde al puntero.
#[derive(Debug, Clone, PartialEq)]
struct Target<M> {
    /// Lo que se ve.
    rect: Rect,
    /// Lo que ocuparía sin recortes.
    whole: Rect,
    message: M,
}

/// Interfaz ubicada: qué dibujar y qué responde al puntero.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene<M> {
    items: Vec<Item>,
    targets: Vec<Target<M>>,
    /// Lugar y alto del contenido de la última parte que se corre.
    scrolled: Option<(Rect, f32)>,
    /// Forma de la superficie y su radio, si tiene esquinas redondeadas.
    shape: Option<(Rect, f32)>,
}

impl<M> Default for Scene<M> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            targets: Vec::new(),
            scrolled: None,
            shape: None,
        }
    }
}

impl<M> Scene<M> {
    /// Ubica `root` en una superficie de `size`.
    pub fn new(root: Node<M>, size: (f32, f32), fonts: &mut Fonts, pointer: Option<(f64, f64)>) -> Self {
        let mut placer = Placer {
            clip: None,
            ink: None,
            fonts,
            pointer,
            scene: Self::default(),
        };
        let whole = Rect::new(0.0, 0.0, size.0, size.1);
        let radius = root.style.radius;
        placer.scene.shape = (radius > 0.0).then_some((whole, radius));
        placer.place(root, whole);
        placer.scene
    }

    /// Lo que hay bajo un punto, de adelante hacia atrás.
    pub fn at(&self, point: (f64, f64)) -> Option<&M> {
        self.targets
            .iter()
            .rev()
            .find(|target| target.rect.contains(point))
            .map(|target| &target.message)
    }

    /// Dónde quedó el elemento de adelante que responde con `message`.
    pub fn place_of(&self, message: &M) -> Option<Rect>
    where
        M: PartialEq,
    {
        self.target(message).map(|target| target.rect)
    }

    fn target(&self, message: &M) -> Option<&Target<M>>
    where
        M: PartialEq,
    {
        self.targets
            .iter()
            .rev()
            .find(|target| target.message == *message)
    }

    /// Todo lo que responde, en el orden en que se dibuja.
    pub fn messages(&self) -> impl Iterator<Item = &M> {
        self.targets.iter().map(|target| &target.message)
    }

    /// Hasta dónde se puede correr el contenido.
    pub fn scroll_limit(&self) -> f32 {
        self.scrolled
            .map_or(0.0, |(view, height)| (height - view.height).max(0.0))
    }

    /// Lo que hay que correr el contenido para ver entero lo que responde con `message`.
    pub fn scroll_to(&self, message: &M) -> f32
    where
        M: PartialEq,
    {
        let (Some((view, _)), Some(target)) = (self.scrolled, self.target(message)) else {
            return 0.0;
        };
        let (rect, whole) = (target.rect, target.whole);
        if rect == whole {
            0.0
        } else if whole.y < view.y {
            whole.y - view.y
        } else {
            (whole.y + whole.height - view.y - view.height).max(0.0)
        }
    }

    /// Marca con un borde lo que eligió el teclado.
    pub fn outline(&mut self, message: &M, border: Border, radius: f32)
    where
        M: PartialEq,
    {
        if let Some(target) = self.target(message) {
            let item = Item {
                rect: target.whole,
                clip: (target.rect != target.whole).then_some(target.rect),
                kind: Kind::Border(border, radius),
            };
            self.items.push(item);
        }
    }

    /// Todo lo que toca `area`, en el orden en que se dibuja.
    pub fn within(&self, area: Rect) -> impl Iterator<Item = &M> {
        self.targets
            .iter()
            .filter(move |target| target.rect.overlaps(area))
            .map(|target| &target.message)
    }

    /// Zonas en las que esta interfaz se ve distinta de `old`, dentro de `surface`.
    pub fn damage<N>(&self, old: &Scene<N>, surface: Region, scale: f64) -> Vec<Region> {
        let same = |(a, b): (&Item, &Item)| a == b;
        let (new, old) = (&self.items, &old.items);
        let start = new.iter().zip(old).take_while(|pair| same(*pair)).count();
        let (new, old) = (&new[start..], &old[start..]);
        let end = new
            .iter()
            .rev()
            .zip(old.iter().rev())
            .take_while(|pair| same(*pair))
            .count();
        let (new, old) = (&new[..new.len() - end], &old[..old.len() - end]);

        let mut regions = Vec::new();
        let mut add = |item: &Item| {
            let region = item.bounds().region(scale).intersection(surface);
            if !region.is_empty() {
                merge(&mut regions, region);
            }
        };
        if new.len() == old.len() {
            // Misma estructura: alcanza con lo que cambió de a uno.
            for (a, b) in new.iter().zip(old).filter(|(a, b)| a != b) {
                add(a);
                add(b);
            }
        } else {
            new.iter().chain(old).for_each(add);
        }
        regions
    }

    /// Dibuja lo que cae en `region` sobre un lienzo nuevo.
    pub fn draw(&self, region: Region, scale: f64, fonts: &mut Fonts) -> Option<Canvas> {
        let mut canvas = Canvas::part(region, scale)?;
        for item in &self.items {
            let Some(clip) = item.clip else {
                if !item.bounds().region(scale).intersection(region).is_empty() {
                    item.draw(&mut canvas, fonts);
                }
                continue;
            };
            // Lo recortado se dibuja aparte, en un lienzo que no sale del recorte.
            let visible = item
                .bounds()
                .region(scale)
                .intersection(clip.pixels(scale))
                .intersection(region);
            if !visible.is_empty()
                && let Some(mut part) = Canvas::part(visible, scale)
            {
                item.draw(&mut part, fonts);
                canvas.overlay(&part);
            }
        }
        if let Some((rect, radius)) = self.shape {
            canvas.cut_corners(rect, radius);
        }
        Some(canvas)
    }
}

/// Suma `region` a una lista de zonas separadas entre sí.
pub(crate) fn merge(regions: &mut Vec<Region>, mut region: Region) {
    while let Some(index) = regions
        .iter()
        .position(|other| !other.intersection(region).is_empty())
    {
        region = region.union(regions.swap_remove(index));
    }
    if regions.len() == MAX_DAMAGE {
        region = regions.drain(..).fold(region, Region::union);
    }
    regions.push(region);
}

struct Placer<'a, M> {
    clip: Option<Rect>,
    /// Color que pide para sus textos lo que contiene al nodo.
    ink: Option<Color>,
    fonts: &'a mut Fonts,
    pointer: Option<(f64, f64)>,
    scene: Scene<M>,
}

impl<M> Placer<'_, M> {
    fn item(&mut self, rect: Rect, kind: Kind) {
        let clip = self.clip;
        // Una lista larga no guarda lo que quedó fuera de la vista.
        if clip.is_none_or(|clip| clip.overlaps(rect)) {
            self.scene.items.push(Item { rect, clip, kind });
        }
    }

    fn place(&mut self, node: Node<M>, rect: Rect) {
        let visible = self.clip.map_or(rect, |clip| rect.intersection(clip));
        let hovered = self.pointer.is_some_and(|point| visible.contains(point));
        let style = node.hover.filter(|_| hovered).unwrap_or(node.style);
        let ink = self.ink;
        self.ink = style.text.or(ink);
        if let Some(fill) = style.fill {
            self.item(rect, Kind::Fill(fill, style.radius));
        }
        if let Some(message) = node.message {
            self.scene.targets.push(Target {
                rect: visible,
                whole: rect,
                message,
            });
        }
        let padding = node.padding;
        let inner = Rect::new(
            rect.x + padding,
            rect.y + padding,
            (rect.width - 2.0 * padding).max(0.0),
            (rect.height - 2.0 * padding).max(0.0),
        );
        match node.content {
            Content::Label(mut label) => {
                label.color = self.ink.unwrap_or(label.color);
                self.item(inner, Kind::Label(label));
            }
            Content::Image(image) => self.item(inner, Kind::Image(image)),
            Content::Stack(children) => {
                for ((x, y), child) in children {
                    let size = child.measure(self.fonts, (inner.width, inner.height));
                    let side = |length, size, room: f32| {
                        if length == Length::Fill {
                            room.max(0.0)
                        } else {
                            size
                        }
                    };
                    let width = side(child.width, size.0, inner.width - x);
                    let height = side(child.height, size.1, inner.height - y);
                    self.place(child, Rect::new(inner.x + x, inner.y + y, width, height));
                }
            }
            Content::Scroll(child, offset) => {
                let (_, height) = child.measure(self.fonts, (inner.width, f32::INFINITY));
                self.scene.scrolled = Some((inner, height));
                let rect = Rect::new(inner.x, inner.y - offset, inner.width, height.max(inner.height));
                let outer = self.clip;
                self.clip = Some(outer.map_or(inner, |outer| outer.intersection(inner)));
                self.place(*child, rect);
                self.clip = outer;
            }
            Content::Row(children) => self.line(children, true, node.gap, node.centered, inner),
            Content::Column(children) => self.line(children, false, node.gap, node.centered, inner),
        }
        if let Some(border) = style.border {
            self.item(rect, Kind::Border(border, style.radius));
        }
        self.ink = ink;
    }

    /// Ubica una fila, o una columna si no es `horizontal`.
    fn line(&mut self, children: Vec<Node<M>>, horizontal: bool, gap: f32, centered: bool, inner: Rect) {
        // `along` es el sentido en el que se acomodan; `across`, el otro.
        let split = |(width, height): (f32, f32)| {
            if horizontal {
                (width, height)
            } else {
                (height, width)
            }
        };
        let (room, depth) = split((inner.width, inner.height));
        let lengths = |node: &Node<M>| {
            if horizontal {
                (node.width, node.height)
            } else {
                (node.height, node.width)
            }
        };
        let mut left = room - gap * children.len().saturating_sub(1) as f32;
        let mut fills = 0;
        let sizes: Vec<_> = children
            .iter()
            .map(|child| {
                if lengths(child).0 == Length::Fill {
                    fills += 1;
                }
                let available = if horizontal {
                    (left.max(0.0), inner.height)
                } else {
                    (inner.width, left.max(0.0))
                };
                let size = split(child.measure(self.fonts, available));
                if lengths(child).0 != Length::Fill {
                    left -= size.0;
                }
                size
            })
            .collect();
        let share = left.max(0.0) / fills.max(1) as f32;

        let mut position = 0.0;
        for (child, (along, across)) in children.into_iter().zip(sizes) {
            let (along_length, across_length) = lengths(&child);
            let along = if along_length == Length::Fill {
                share
            } else {
                along
            };
            let across = if across_length == Length::Fill {
                depth
            } else {
                across
            };
            let shift = if centered { (depth - across) / 2.0 } else { 0.0 };
            let rect = if horizontal {
                Rect::new(inner.x + position, inner.y + shift, along, across)
            } else {
                Rect::new(inner.x + shift, inner.y + position, across, along)
            };
            position += along + gap;
            self.place(child, rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::rgb(255, 0, 0);
    const BLUE: Color = Color::rgb(0, 0, 255);

    fn fonts() -> Fonts {
        Fonts::new(&wlwm_theme::Skin::builtin(wlwm_theme::Mode::Light).fonts)
    }

    fn block(width: Length, height: Length, id: u32) -> Node<u32> {
        let fill = Style::fill;
        Node::row(Vec::new())
            .width(width)
            .height(height)
            .style(fill(RED))
            .hover(fill(BLUE))
            .on(id)
    }

    fn rects(scene: &Scene<u32>) -> Vec<Rect> {
        scene.targets.iter().map(|target| target.rect).collect()
    }

    #[test]
    fn rows_share_what_is_left() {
        use Length::{Fill, Fixed};
        let root = Node::row(vec![
            block(Fixed(20.0), Fixed(10.0), 1),
            block(Fill, Fill, 2),
            block(Fill, Fixed(10.0), 3),
        ])
        .padding(5.0)
        .gap(10.0)
        .centered();
        let scene = Scene::new(root, (150.0, 40.0), &mut fonts(), None);
        assert_eq!(
            rects(&scene),
            [
                Rect::new(5.0, 15.0, 20.0, 10.0),
                Rect::new(35.0, 5.0, 50.0, 30.0),
                Rect::new(95.0, 15.0, 50.0, 10.0),
            ]
        );
        assert_eq!(scene.at((40.0, 6.0)), Some(&2));
        assert_eq!(scene.at((30.0, 20.0)), None);
        assert_eq!(scene.within(Rect::new(0.0, 0.0, 50.0, 40.0)).count(), 2);
    }

    #[test]
    fn columns_measure_their_content() {
        use Length::Fixed;
        let inner = Node::column(vec![
            block(Fixed(20.0), Fixed(10.0), 1),
            block(Fixed(30.0), Fixed(5.0), 2),
        ])
        .gap(2.0)
        .padding(1.0)
        .on(3);
        let scene = Scene::new(
            Node::stack(vec![((7.0, 8.0), inner)]),
            (100.0, 100.0),
            &mut fonts(),
            None,
        );
        assert_eq!(rects(&scene)[0], Rect::new(7.0, 8.0, 32.0, 19.0));
        assert_eq!(rects(&scene)[2], Rect::new(8.0, 21.0, 30.0, 5.0));
    }

    #[test]
    fn more_content_than_room_does_not_break() {
        use Length::{Fill, Fixed};
        let children = vec![block(Fixed(500.0), Fixed(10.0), 1), block(Fill, Fill, 2)];
        let scene = Scene::new(Node::row(children).padding(90.0), (50.0, 5.0), &mut fonts(), None);
        assert!(
            rects(&scene)
                .iter()
                .all(|rect| rect.width >= 0.0 && rect.height >= 0.0)
        );
    }

    #[test]
    fn only_what_changes_is_damaged() {
        use Length::Fixed;
        let surface = Region::new(0, 0, 200, 40);
        let mut fonts = fonts();
        let mut scene = |count: u32, pointer| {
            let children = (0..count)
                .map(|id| ((id as f32 * 40.0, 0.0), block(Fixed(20.0), Fixed(20.0), id)))
                .collect();
            Scene::new(Node::stack(children), (100.0, 20.0), &mut fonts, pointer)
        };
        let base = scene(2, None);
        assert_eq!(base.damage(&scene(2, None), surface, 2.0), []);
        let hovered = scene(2, Some((45.0, 5.0)));
        assert_eq!(hovered.damage(&base, surface, 2.0), [Region::new(79, 0, 42, 40)]);
        let added = scene(3, None);
        assert_eq!(added.damage(&base, surface, 2.0), [Region::new(159, 0, 41, 40)]);
        assert_eq!(base.damage(&added, surface, 2.0), [Region::new(159, 0, 41, 40)]);
        assert_eq!(base.damage(&Scene::<()>::default(), surface, 2.0).len(), 2);
    }

    #[test]
    fn damage_never_grows_without_limit() {
        let mut regions = Vec::new();
        for i in 0..1000 {
            merge(&mut regions, Region::new(i * 10, 0, 5, 5));
            assert!(regions.len() <= MAX_DAMAGE);
        }
        let covered = regions.iter().copied().reduce(Region::union).unwrap();
        assert_eq!(covered, Region::new(0, 0, 9995, 5));
        // Una zona que toca a varias las junta.
        merge(&mut regions, Region::new(0, 0, 20_000, 5));
        assert_eq!(regions.len(), 1);
    }

    #[test]
    fn rounded_surfaces_are_transparent_outside_their_corners() {
        let child = Node::space(40.0, 40.0).style(Style::fill(BLUE));
        let root = Node::<u32>::stack(vec![((0.0, 0.0), child)]).style(Style::fill(RED).radius(8));
        let mut fonts = fonts();
        let scene = Scene::new(root, (40.0, 40.0), &mut fonts, None);
        // Da lo mismo dibujarla entera o por partes.
        for region in [Region::new(0, 0, 80, 80), Region::new(60, 60, 20, 20)] {
            let canvas = scene.draw(region, 2.0, &mut fonts).unwrap();
            let alpha = |x: i32, y: i32| {
                let index = (y - region.y) * region.width + x - region.x;
                canvas.data()[index as usize * 4 + 3]
            };
            assert_eq!((alpha(79, 79), alpha(65, 65)), (0, 255));
        }
    }

    #[test]
    fn scrolled_content_stays_inside_its_view() {
        let row = |id| block(Length::Fill, Length::Fixed(10.0), id);
        let list = Node::column((0..10).map(row).collect()).width(Length::Fill);
        let view = Node::scroll(list, 15.0)
            .width(Length::Fixed(20.0))
            .height(Length::Fixed(30.0));
        let root = Node::stack(vec![((0.0, 10.0), view)]);
        let mut fonts = fonts();
        let scene = Scene::new(root, (40.0, 60.0), &mut fonts, None);
        assert_eq!(scene.at((5.0, 9.0)), None);
        assert_eq!(scene.at((5.0, 11.0)), Some(&1));
        assert_eq!(scene.at((5.0, 39.0)), Some(&4));
        assert_eq!(scene.at((5.0, 41.0)), None);
        assert_eq!(scene.scroll_limit(), 70.0);
        let reach = [0, 2, 4, 9].map(|id| scene.scroll_to(&id));
        assert_eq!(reach, [-15.0, 0.0, 5.0, 55.0]);

        let canvas = scene.draw(Region::new(0, 0, 40, 60), 1.0, &mut fonts).unwrap();
        let painted: Vec<_> = (0..60).filter(|y| canvas.data()[y * 40 * 4 + 3] != 0).collect();
        assert_eq!(painted, (10..40).collect::<Vec<_>>());
    }
}
