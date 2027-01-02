//! Controles de los diálogos: qué son, cómo se arman y cómo se ven.
//!
//! Van en posiciones fijas, como en los diálogos de Windows XP. Quien arma una ventana los agrega
//! con [`Ui`] en cada cuadro; lo que recuerdan entre cuadros está en [`crate::toolkit`].

use std::rc::Rc;

use wlwm_ui::{Align, Color, Fill, Fonts, Image, Label, Length, Node, Rect, Style, field::Field};

use crate::{
    art::{self, Arrow, Look, color},
    icons::Icons,
};

pub type Element = Node<()>;

/// Nombre de un control, y un número si hay varios iguales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id(pub &'static str, pub u32);

impl From<&'static str> for Id {
    fn from(name: &'static str) -> Self {
        Self(name, 0)
    }
}

/// Lo que hizo el usuario con un control.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Press,
    On(bool),
    /// Elemento elegido de una lista o un menú.
    Pick(usize),
    /// Doble clic o Intro sobre un elemento.
    Open(usize),
    /// Casilla de un elemento.
    Toggle(usize),
    /// Clic en el título de una columna.
    Sort(usize),
    Number(i32),
    Text(String),
    /// Se pulsa, se arrastra o se suelta sobre un dibujo.
    Down(f32, f32),
    Drag(f32, f32),
    Up,
    /// Flechas del teclado sobre un dibujo.
    Step(i32, i32),
}

pub type Event = (Id, Value);

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub icon: Option<Image>,
    pub check: Option<bool>,
    /// La casilla se ve, pero apagada.
    pub locked: bool,
    /// Un texto por columna.
    pub cells: Vec<String>,
    /// El primer texto va en negrita.
    pub bold: bool,
    /// Segundo renglón de la primera columna, en una lista alta.
    pub note: String,
    /// La última columna es una novedad.
    pub fresh: bool,
    /// Un punto de color adelante, que dice cómo está.
    pub lamp: Option<Color>,
    /// Lo que se cuenta al posar el puntero sobre la primera columna.
    pub about: String,
}

impl Row {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            cells: vec![text.into()],
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct List {
    /// Título y ancho de cada columna. Vacío: una sola, sin título.
    pub columns: Vec<(String, f32)>,
    /// Compartidas: una lista larga se dibuja muchas veces sin cambiar.
    pub rows: Rc<[Row]>,
    pub selected: Option<usize>,
    /// Filas de dos renglones.
    pub tall: bool,
    /// Los títulos se pueden pulsar para ordenar.
    pub sortable: bool,
    /// Columna por la que está ordenada, y si es de menor a mayor.
    pub sort: Option<(usize, bool)>,
}

impl List {
    /// Alto de una fila.
    pub fn row(&self) -> f32 {
        if self.tall { TALL_ROW } else { ROW }
    }
}

pub const ROW: f32 = 17.0;
const TALL_ROW: f32 = 34.0;
/// Alto del encabezado de una lista.
pub const HEAD: f32 = 19.0;
/// Ancho de una barra de desplazamiento, y alto de sus flechas.
pub const BAR: f32 = 17.0;
/// Alto de una fila de una lista desplegada y de un menú.
pub const DROP_ROW: f32 = 16.0;
pub const MENU_ROW: f32 = 19.0;

#[derive(Debug, Clone, Default)]
pub struct MenuItem {
    pub text: String,
    pub mark: bool,
    pub disabled: bool,
}

/// Cómo se ve lo que abre un menú.
#[derive(Debug, Clone)]
pub enum Face {
    /// Título de la barra de menús.
    Title(String),
    /// Botón de la barra de herramientas.
    Tool(Option<Image>),
    /// Flecha al final de un renglón que se escribe.
    Drop,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Text(Label),
    Element(Element),
    Button {
        text: String,
        default: bool,
    },
    Check {
        text: String,
        on: bool,
    },
    Radio {
        text: String,
        on: bool,
    },
    Combo {
        items: Vec<String>,
        selected: Option<usize>,
    },
    Slider {
        value: i32,
        most: i32,
    },
    List(List),
    Field {
        text: String,
        password: bool,
        /// Sin borde: va dentro de otra cosa.
        bare: bool,
    },
    Spin {
        value: i32,
        least: i32,
        most: i32,
        digits: usize,
    },
    Tab {
        text: String,
        selected: bool,
    },
    Link {
        icon: Option<Image>,
        text: String,
        color: Color,
    },
    Menu {
        face: Face,
        items: Vec<MenuItem>,
        width: f32,
    },
    /// Botón chato de la barra de herramientas.
    Tool {
        icon: Option<Image>,
        text: String,
    },
    /// Una categoría.
    Category {
        icon: Option<Image>,
        text: String,
    },
    /// Un ícono de la vista clásica.
    Icon {
        icon: Option<Image>,
        text: String,
    },
    /// Cabecera de una caja del panel azul.
    Fold {
        text: String,
        open: bool,
        main: bool,
    },
    /// Barra de desplazamiento suelta: corrimiento, alto del contenido y del lugar.
    Scroll {
        offset: f32,
        content: f32,
    },
    /// Dibujo que atiende el puntero.
    Canvas(Element),
}

impl Kind {
    pub fn takes_focus(&self) -> bool {
        match self {
            Self::Text(_) | Self::Element(_) | Self::Scroll { .. } => false,
            Self::Menu { face, .. } => !matches!(face, Face::Title(_)),
            Self::Tab { selected, .. } => *selected,
            _ => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Control {
    pub id: Id,
    pub rect: Rect,
    /// Lo que cae afuera no se ve ni responde.
    pub clip: Option<Rect>,
    pub enabled: bool,
    pub kind: Kind,
}

/// Lo que un control recuerda entre cuadros.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub look: Look,
    pub focused: bool,
    /// Otro botón tiene el foco, así que Intro es de él y no del predeterminado.
    pub other: bool,
    /// Muestra el recuadro de foco: solo si se usó el teclado.
    pub outlined: bool,
    pub offset: f32,
    pub field: Field,
    pub part: Option<Part>,
}

/// Zona de un control compuesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Body,
    /// Título de una columna.
    Head(usize),
    Row(usize),
    Check(usize),
    Up,
    Down,
    /// Fondo de la barra, por encima o por debajo de la parte móvil.
    PageUp,
    PageDown,
    Thumb,
}

/// Arma los controles de una ventana.
pub struct Ui<'a> {
    pub fonts: &'a mut Fonts,
    pub icons: &'a mut Icons,
    pub scale: f64,
    pub controls: Vec<Control>,
    origin: (f32, f32),
    clip: Option<Rect>,
    enabled: bool,
}

pub fn label(text: impl Into<String>, color: Color) -> Label {
    Label::new(text, color)
}

/// `child` ocupa exactamente `rect`.
pub fn place(rect: Rect, child: Element) -> ((f32, f32), Element) {
    let sized = child
        .width(Length::Fixed(rect.width))
        .height(Length::Fixed(rect.height));
    ((rect.x, rect.y), sized)
}

pub fn fill(rect: Rect, fill: impl Into<Fill>) -> ((f32, f32), Element) {
    place(rect, Node::space(0.0, 0.0).style(Style::fill(fill)))
}

fn stack(children: Vec<((f32, f32), Element)>) -> Element {
    Node::stack(children)
}

impl<'a> Ui<'a> {
    pub fn new(fonts: &'a mut Fonts, icons: &'a mut Icons, scale: f64) -> Self {
        Self {
            fonts,
            icons,
            scale,
            controls: Vec::new(),
            origin: (0.0, 0.0),
            clip: None,
            enabled: true,
        }
    }

    /// Lo que sigue se ubica desde `origin`.
    pub fn at(&mut self, origin: (f32, f32)) {
        self.origin = origin;
    }

    /// Lo que sigue se recorta a `clip`, en coordenadas de la ventana.
    pub fn clip(&mut self, clip: Option<Rect>) {
        self.clip = clip;
    }

    /// Lo que sigue se puede usar o queda gris.
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn add(&mut self, id: impl Into<Id>, rect: Rect, kind: Kind) {
        let rect = Rect::new(
            rect.x + self.origin.0,
            rect.y + self.origin.1,
            rect.width,
            rect.height,
        );
        self.controls.push(Control {
            id: id.into(),
            rect,
            clip: self.clip,
            enabled: self.enabled,
            kind,
        });
    }

    pub fn text_width(&mut self, text: &str, bold: bool) -> f32 {
        let mut label = label(text, color::BLACK);
        label.bold = bold;
        self.fonts.measure(&label, f32::INFINITY).0
    }

    /// Un dibujo de [`art`] del tamaño de `rect`.
    pub fn draw(&mut self, rect: Rect, body: String) {
        let piece = self.icons.piece((rect.width, rect.height), self.scale, body);
        self.add("", rect, Kind::Element(piece));
    }

    pub fn image(&mut self, rect: Rect, image: Option<Image>) {
        if let Some(image) = image {
            self.add("", rect, Kind::Element(Node::image(image)));
        }
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.add(
            "",
            rect,
            Kind::Element(Node::space(0.0, 0.0).style(Style::fill(color))),
        );
    }

    pub fn label(&mut self, rect: Rect, label: Label) {
        self.add("", rect, Kind::Text(label));
    }

    /// Un renglón que empieza en `x`, `y`.
    pub fn text(&mut self, x: f32, y: f32, width: f32, text: &str) {
        let color = if self.enabled {
            color::BLACK
        } else {
            color::DISABLED
        };
        self.label(Rect::new(x, y, width, 15.0), label(text, color));
    }

    /// Texto de hasta `lines` renglones.
    pub fn paragraph(&mut self, x: f32, y: f32, width: f32, lines: usize, text: &str) {
        let label = label(text, color::BLACK).lines(lines);
        self.label(Rect::new(x, y, width, 15.0 * lines as f32), label);
    }

    pub fn group(&mut self, x: f32, y: f32, width: f32, height: f32, title: &str) {
        let measured = if title.is_empty() {
            0.0
        } else {
            self.text_width(title, false)
        };
        // El borde pasa por el medio del título.
        let rect = Rect::new(x, y + 7.0, width, height - 7.0);
        self.draw(rect, art::group(rect.width, rect.height, measured));
        self.label(
            Rect::new(x + 10.0, y, measured + 2.0, 15.0),
            label(title, color::GROUP_TITLE),
        );
    }

    pub fn button(&mut self, id: impl Into<Id>, x: f32, y: f32, width: f32, text: &str) {
        let kind = Kind::Button {
            text: text.into(),
            default: false,
        };
        self.add(id, Rect::new(x, y, width, 23.0), kind);
    }

    /// El que se activa con Intro.
    pub fn default_button(&mut self, id: impl Into<Id>, x: f32, y: f32, width: f32, text: &str) {
        let kind = Kind::Button {
            text: text.into(),
            default: true,
        };
        self.add(id, Rect::new(x, y, width, 23.0), kind);
    }

    fn marked(&mut self, x: f32, y: f32, text: &str) -> Rect {
        Rect::new(x, y, 13.0 + 6.0 + self.text_width(text, false) + 2.0, 15.0)
    }

    pub fn check(&mut self, id: impl Into<Id>, x: f32, y: f32, text: &str, on: bool) {
        let rect = self.marked(x, y, text);
        let text = text.into();
        self.add(id, rect, Kind::Check { text, on });
    }

    pub fn radio(&mut self, id: impl Into<Id>, x: f32, y: f32, text: &str, on: bool) {
        let rect = self.marked(x, y, text);
        let text = text.into();
        self.add(id, rect, Kind::Radio { text, on });
    }

    pub fn combo(
        &mut self,
        id: impl Into<Id>,
        x: f32,
        y: f32,
        width: f32,
        items: Vec<String>,
        selected: Option<usize>,
    ) {
        self.add(id, Rect::new(x, y, width, 21.0), Kind::Combo { items, selected });
    }

    pub fn slider(&mut self, id: impl Into<Id>, x: f32, y: f32, width: f32, value: i32, most: i32) {
        let value = value.clamp(0, most);
        self.add(id, Rect::new(x, y, width, 29.0), Kind::Slider { value, most });
    }

    pub fn field(&mut self, id: impl Into<Id>, x: f32, y: f32, width: f32, text: &str, password: bool) {
        let text = text.into();
        self.add(
            id,
            Rect::new(x, y, width, 21.0),
            Kind::Field {
                text,
                password,
                bare: false,
            },
        );
    }

    pub fn list(&mut self, id: impl Into<Id>, rect: Rect, list: List) {
        self.add(id, rect, Kind::List(list));
    }

    pub fn spin(
        &mut self,
        id: impl Into<Id>,
        (x, y, width): (f32, f32, f32),
        value: i32,
        (least, most): (i32, i32),
        digits: usize,
    ) {
        let kind = Kind::Spin {
            value,
            least,
            most,
            digits,
        };
        self.add(id, Rect::new(x, y, width, 21.0), kind);
    }

    /// Alto de un enlace que tiene `width` de lugar: si no entra en un renglón, ocupa dos.
    pub fn link_height(&mut self, width: f32, icon: bool, text: &str) -> f32 {
        let left = if icon { 24.0 } else { 0.0 };
        if left + self.text_width(text, false) + 2.0 > width {
            30.0
        } else {
            16.0
        }
    }

    /// Enlace del ancho de su texto.
    pub fn link(&mut self, id: impl Into<Id>, x: f32, y: f32, width: f32, icon: Option<Image>, text: &str) {
        let height = self.link_height(width, icon.is_some(), text);
        let left = if icon.is_some() { 24.0 } else { 0.0 };
        let width = (left + self.text_width(text, false) + 2.0).min(width);
        let kind = Kind::Link {
            icon,
            text: text.into(),
            color: color::LINK,
        };
        self.add(id, Rect::new(x, y, width, height), kind);
    }

    pub fn menu(&mut self, id: impl Into<Id>, rect: Rect, face: Face, items: Vec<MenuItem>) {
        let widest = items
            .iter()
            .map(|item| self.text_width(&item.text, false))
            .fold(0.0, f32::max);
        let width = widest + 60.0;
        self.add(id, rect, Kind::Menu { face, items, width });
    }
}

/// Alto de todas las filas de un menú o una lista desplegada.
pub fn popup_row(kind: &Kind) -> (f32, usize, f32) {
    match kind {
        Kind::Combo { items, .. } => (DROP_ROW, items.len(), 1.0),
        Kind::Menu { items, .. } => (MENU_ROW, items.len(), 3.0),
        _ => (0.0, 0, 0.0),
    }
}

/// Parte móvil de una barra de `height` con `content` por mostrar en `view`: dónde está y su alto.
pub fn thumb(height: f32, offset: f32, content: f32, view: f32) -> (f32, f32) {
    let room = (height - 2.0 * BAR).max(0.0);
    let size = (room * view / content.max(1.0)).clamp(8.0_f32.min(room), room);
    let most = (content - view).max(1.0);
    (BAR + (room - size) * (offset / most).clamp(0.0, 1.0), size)
}

/// Alto del contenido y de lo que se ve de una lista.
pub fn list_heights(list: &List, rect: Rect) -> (f32, f32) {
    let head = if list.columns.is_empty() { 0.0 } else { HEAD };
    (list.rows.len() as f32 * list.row(), rect.height - 2.0 - head)
}

/// Dónde empieza el texto de una fila: después de la casilla, el ícono y el punto.
fn text_start(row: &Row) -> f32 {
    let check = if row.check.is_some() { 17.0 } else { 0.0 };
    let icon = if row.icon.is_some() { 19.0 } else { 0.0 };
    let lamp = if row.lamp.is_some() { 14.0 } else { 0.0 };
    3.0 + check + icon + lamp
}

/// El texto entero que hay en `x` de una fila, si se ve cortado. `second` es el segundo renglón.
fn cut_cell(ui: &mut Ui, list: &List, row: &Row, inner: f32, x: f32, second: bool) -> Option<String> {
    let first = list.columns.first().map_or(inner, |(_, width)| *width);
    let note = list.tall && second && x < first;
    if note {
        let room = first - text_start(row) - 4.0;
        return (ui.text_width(&row.note, false) > room).then(|| row.note.clone());
    }
    let mut start = 0.0;
    for (column, text) in row.cells.iter().enumerate() {
        let last = column + 1 >= list.columns.len();
        let end = if last {
            inner
        } else {
            start + list.columns[column].1
        };
        if x >= start && x < end {
            let left = if column == 0 { text_start(row) } else { start + 5.0 };
            let bold = (row.bold && column == 0) || (row.fresh && last);
            return (ui.text_width(text, bold) > end - left - 4.0).then(|| text.clone());
        }
        start = end;
    }
    None
}

/// El texto entero de lo que está bajo el puntero, si no entra en su lugar, o lo que la fila cuenta
/// de sí misma.
pub fn cut_text(ui: &mut Ui, control: &Control, offset: f32, (x, y): (f32, f32)) -> Option<String> {
    let rect = control.rect;
    match &control.kind {
        Kind::Text(label) => {
            let (wide, tall) = ui.fonts.measure(&label.clone().lines(usize::MAX), rect.width);
            (wide > rect.width || tall > rect.height + 1.0).then(|| label.text.to_string())
        }
        Kind::List(list) => {
            let (content, view) = list_heights(list, rect);
            let inner = rect.width - 2.0 - if content > view { BAR } else { 0.0 };
            let y = y - (rect.y + rect.height - 1.0 - view);
            if y < 0.0 {
                return None;
            }
            let at = (y + offset) / list.row();
            let row = list.rows.get(at as usize)?;
            let cut = cut_cell(ui, list, row, inner, x - rect.x, at.fract() >= 0.5);
            let first = list.columns.first().map_or(inner, |(_, width)| *width);
            if row.about.is_empty() || x - rect.x > first {
                return cut;
            }
            Some(cut.map_or_else(|| row.about.clone(), |name| format!("{name}\n{}", row.about)))
        }
        _ => None,
    }
}

/// Cuadro con un texto, cerca de `at` y adentro de una ventana de `size`.
pub fn render_tip(ui: &mut Ui, text: &str, (x, y): (f32, f32), size: (f32, f32)) -> ((f32, f32), Element) {
    let label = label(text, color::BLACK).lines(usize::MAX);
    let (wide, tall) = ui.fonts.measure(&label, (size.0 - 20.0).min(400.0));
    let (width, height) = (wide + 9.0, (tall + 5.0).min(size.1));
    // Debajo del puntero, o encima si no entra.
    let top = if y + 20.0 + height <= size.1 {
        y + 20.0
    } else {
        (y - height - 4.0).max(0.0)
    };
    let left = (x + 2.0).min(size.0 - width - 2.0).max(0.0);
    let style = Style::fill(color::TIP).border(1.0, color::BLACK);
    let parts = vec![
        place(
            Rect::new(0.0, 0.0, width, height),
            Node::space(0.0, 0.0).style(style),
        ),
        // Un poco más ancho que lo medido: el redondeo no puede partir otro renglón.
        place(Rect::new(4.0, 2.0, wide + 1.0, tall), Node::label(label)),
    ];
    place(Rect::new(left, top, width, height), stack(parts))
}

/// Dibuja una barra de desplazamiento.
fn scrollbar(
    ui: &mut Ui,
    rect: Rect,
    offset: f32,
    (content, view): (f32, f32),
    part: Option<Part>,
    look: Look,
) -> Vec<((f32, f32), Element)> {
    let at = |wanted| if part == Some(wanted) { look } else { Look::Normal };
    let (from, size) = thumb(rect.height, offset, content, view);
    let mut pieces = Vec::new();
    let mut add = |y: f32, height: f32, body: String| {
        let area = Rect::new(rect.x, rect.y + y, rect.width, height);
        let piece = ui.icons.piece((area.width, area.height), ui.scale, body);
        pieces.push(place(area, piece));
    };
    add(0.0, rect.height, art::track(rect.width, rect.height));
    add(0.0, BAR, art::arrow(rect.width, BAR, Arrow::Up, at(Part::Up)));
    let bottom = rect.height - BAR;
    add(
        bottom,
        BAR,
        art::arrow(rect.width, BAR, Arrow::Down, at(Part::Down)),
    );
    add(from, size, art::thumb(rect.width, size, at(Part::Thumb)));
    pieces
}

/// Recuadro punteado del foco.
fn outline(ui: &mut Ui, rect: Rect) -> ((f32, f32), Element) {
    let body = format!(
        r##"<rect x=".5" y=".5" width="{}" height="{}" fill="none" stroke="#000" stroke-dasharray="1 1"/>"##,
        rect.width - 1.0,
        rect.height - 1.0
    );
    let piece = ui.icons.piece((rect.width, rect.height), ui.scale, body);
    place(rect, piece)
}

fn white_box(rect: Rect, enabled: bool) -> ((f32, f32), Element) {
    let (paper, border) = if enabled {
        (color::WHITE, color::FIELD_BORDER)
    } else {
        (Color::rgb(0xf5, 0xf4, 0xea), Color::rgb(0xc9, 0xc7, 0xba))
    };
    place(
        rect,
        Node::space(0.0, 0.0).style(Style::fill(paper).border(1.0, border)),
    )
}

fn drawing(ui: &mut Ui, rect: Rect, body: String) -> ((f32, f32), Element) {
    let piece = ui.icons.piece((rect.width, rect.height), ui.scale, body);
    place(rect, piece)
}

/// El control ya dibujado, en su lugar.
pub fn render(control: &Control, state: &State, ui: &mut Ui) -> ((f32, f32), Element) {
    let Rect { width, height, .. } = control.rect;
    let whole = Rect::new(0.0, 0.0, width, height);
    let ink = if control.enabled {
        color::BLACK
    } else {
        color::DISABLED
    };
    let look = if control.enabled {
        state.look
    } else {
        Look::Disabled
    };
    let mut parts: Vec<((f32, f32), Element)> = Vec::new();
    match &control.kind {
        Kind::Text(label) => parts.push(place(whole, Node::label(label.clone()))),
        Kind::Element(element) => parts.push(place(whole, element.clone())),
        Kind::Canvas(element) => {
            parts.push(place(whole, element.clone()));
            if state.outlined {
                parts.push(outline(ui, whole));
            }
        }
        Kind::Button { text, default } => {
            let look = if look == Look::Normal && (state.focused || *default && !state.other) {
                Look::Default
            } else {
                look
            };
            parts.push(drawing(ui, whole, art::button(width, height, look)));
            let label = label(text, ink).align(Align::Center);
            parts.push(place(
                Rect::new(4.0, 0.0, width - 8.0, height - 1.0),
                Node::label(label),
            ));
            if state.outlined {
                parts.push(outline(ui, Rect::new(4.0, 4.0, width - 8.0, height - 8.0)));
            }
        }
        Kind::Check { text, on } | Kind::Radio { text, on } => {
            let body = match control.kind {
                Kind::Check { .. } => art::check(*on, look),
                _ => art::radio(*on, look),
            };
            parts.push(drawing(ui, Rect::new(0.0, 1.0, 13.0, 13.0), body));
            let area = Rect::new(19.0, 0.0, width - 19.0, height);
            parts.push(place(area, Node::label(label(text, ink))));
            if state.outlined {
                let area = Rect::new(17.0, 0.0, width - 17.0, height);
                parts.push(outline(ui, area));
            }
        }
        Kind::Combo { items, selected } => {
            parts.push(white_box(whole, control.enabled));
            let text = selected.and_then(|index| items.get(index));
            let marked = state.focused && control.enabled;
            if marked {
                let area = Rect::new(3.0, 3.0, width - 23.0, height - 6.0);
                parts.push(fill(area, color::SELECTION));
            }
            let ink = if marked { color::WHITE } else { ink };
            parts.push(place(
                Rect::new(5.0, 1.0, width - 27.0, height - 2.0),
                Node::label(label(text.map_or("", String::as_str), ink)),
            ));
            let area = Rect::new(width - 18.0, 1.0, 17.0, height - 2.0);
            parts.push(drawing(
                ui,
                area,
                art::arrow(17.0, height - 2.0, Arrow::Down, look),
            ));
        }
        Kind::Slider { value, most } => {
            for (color, y) in [("#9d9c99", 7.0), ("#f2f1e9", 8.0), ("#ffffff", 9.0)] {
                if let Ok(color) = color.parse::<Color>() {
                    parts.push(fill(Rect::new(5.0, y, width - 10.0, 1.0), color));
                }
            }
            let steps = (*most).clamp(1, 20);
            for step in 0..=steps {
                let x = 5.0 + ((width - 11.0) * step as f32 / steps as f32).round();
                parts.push(fill(Rect::new(x, 24.0, 1.0, 3.0), color::DISABLED));
            }
            let x = ((width - 11.0) * *value as f32 / (*most).max(1) as f32).round();
            parts.push(drawing(ui, Rect::new(x, 0.0, 11.0, 21.0), art::slider(look)));
            if state.outlined {
                parts.push(outline(ui, whole));
            }
        }
        Kind::List(list) => render_list(list, whole, control.enabled, state, ui, &mut parts),
        Kind::Field { password, bare, .. } => {
            if !bare {
                parts.push(white_box(whole, control.enabled));
            }
            let field = if *password {
                state.field.masked()
            } else {
                state.field.clone()
            };
            parts.push(field_text(ui, whole, &field, ink, state.focused));
        }
        Kind::Spin { value, digits, .. } => {
            parts.push(white_box(whole, control.enabled));
            let text = format!("{value:0digits$}");
            let marked = state.focused && control.enabled;
            let size = ui.text_width(&text, false);
            if marked {
                parts.push(fill(
                    Rect::new(4.0, 3.0, size + 2.0, height - 6.0),
                    color::SELECTION,
                ));
            }
            let ink = if marked { color::WHITE } else { ink };
            parts.push(place(
                Rect::new(5.0, 1.0, width - 24.0, height - 2.0),
                Node::label(label(text, ink)),
            ));
            for (part, arrow, y) in [(Part::Up, Arrow::Up, 1.0), (Part::Down, Arrow::Down, 10.0)] {
                let look = if state.part == Some(part) || !control.enabled {
                    look
                } else {
                    Look::Normal
                };
                let area = Rect::new(width - 17.0, y, 16.0, 10.0);
                parts.push(drawing(ui, area, art::arrow(16.0, 10.0, arrow, look)));
            }
        }
        Kind::Tab { text, selected } => {
            let hover = look == Look::Hover;
            parts.push(drawing(ui, whole, art::tab(width, height, *selected, hover)));
            // Las letras de la elegida quedan un píxel más arriba.
            let y = if *selected { 3.0 } else { 2.0 };
            let area = Rect::new(0.0, y, width, 15.0);
            parts.push(place(area, Node::label(label(text, ink).align(Align::Center))));
            if state.outlined {
                parts.push(outline(ui, Rect::new(4.0, 4.0, width - 8.0, height - 6.0)));
            }
        }
        Kind::Link { icon, text, color } => {
            let left = icon.as_ref().map_or(0.0, |_| 24.0);
            if let Some(icon) = icon {
                parts.push(place(Rect::new(0.0, 0.0, 16.0, 16.0), Node::image(icon.clone())));
            }
            let over = look == Look::Hover || look == Look::Pressed;
            let ink = if over { color::LINK_HOVER } else { *color };
            parts.push(place(
                Rect::new(left, 0.0, width - left, height),
                Node::label(label(text, ink).lines(2)),
            ));
            // El subrayado es de un renglón: con dos, alcanza con el color.
            if over && height < 20.0 {
                let line = ui.text_width(text, false).min(width - left);
                parts.push(fill(Rect::new(left, height - 2.0, line, 1.0), ink));
            }
            if state.outlined {
                parts.push(outline(ui, whole));
            }
        }
        Kind::Menu { face, .. } => {
            let open = state.part.is_some();
            let lit = open || look == Look::Hover;
            match face {
                Face::Title(text) => {
                    if lit {
                        parts.push(fill(whole, color::SELECTION));
                    }
                    let ink = if lit { color::WHITE } else { ink };
                    let text = label(text, ink).align(Align::Center);
                    parts.push(place(whole, Node::label(text)));
                }
                Face::Drop => {
                    parts.push(drawing(ui, whole, art::arrow(width, height, Arrow::Down, look)));
                }
                Face::Tool(icon) => {
                    tool_back(whole, look, open, &mut parts);
                    if let Some(icon) = icon {
                        let area = Rect::new(4.0, (height - 24.0) / 2.0, 24.0, 24.0);
                        parts.push(place(area, Node::image(icon.clone())));
                    }
                    let body = r##"<path d="M0 0h5L2.5 3z"/>"##;
                    let area = Rect::new(width - 9.0, height / 2.0 - 1.0, 5.0, 3.0);
                    parts.push(drawing(ui, area, body.into()));
                    if state.outlined {
                        parts.push(outline(ui, whole));
                    }
                }
            }
        }
        Kind::Tool { icon, text } => {
            if control.enabled {
                tool_back(whole, look, false, &mut parts);
            }
            if let Some(icon) = icon {
                let area = Rect::new(4.0, (height - 24.0) / 2.0, 24.0, 24.0);
                parts.push(place(area, Node::image(icon.clone())));
            }
            parts.push(place(
                Rect::new(32.0, 0.0, (width - 34.0).max(0.0), height),
                Node::label(label(text, ink)),
            ));
            if state.outlined {
                parts.push(outline(ui, whole));
            }
        }
        Kind::Category { icon, text } => {
            if let Some(icon) = icon {
                parts.push(place(Rect::new(0.0, 0.0, 48.0, 48.0), Node::image(icon.clone())));
            }
            let mut text = label(text, color::WHITE).lines(2);
            text.bold = true;
            let (wide, tall) = ui.fonts.measure(&text, width - 53.0);
            let top = ((height - tall) / 2.0).floor();
            parts.push(place(Rect::new(53.0, top, width - 53.0, tall), Node::label(text)));
            if look == Look::Hover || look == Look::Pressed {
                let area = Rect::new(53.0, top + tall - 1.0, wide.min(width - 53.0), 1.0);
                parts.push(fill(area, color::WHITE));
            }
            if state.outlined {
                parts.push(outline(ui, Rect::new(51.0, top - 1.0, width - 51.0, tall + 3.0)));
            }
        }
        Kind::Icon { icon, text } => {
            if let Some(icon) = icon {
                parts.push(place(
                    Rect::new((width - 32.0) / 2.0, 0.0, 32.0, 32.0),
                    Node::image(icon.clone()),
                ));
            }
            let mut text = label(text, color::BLACK).lines(2).align(Align::Center);
            let (wide, tall) = ui.fonts.measure(&text, width);
            if state.focused {
                text.color = color::WHITE;
                let wide = (wide + 4.0).min(width);
                let area = Rect::new(((width - wide) / 2.0).floor(), 36.0, wide, tall);
                parts.push(fill(area, color::SELECTION));
            }
            parts.push(place(Rect::new(0.0, 36.0, width, tall), Node::label(text)));
        }
        Kind::Fold { text, open, main } => {
            parts.push(drawing(ui, whole, art::header(width, height, *main)));
            let ink = if *main { color::WHITE } else { color::LINK };
            let mut text = label(text, ink);
            text.bold = true;
            let left = if *main { 32.0 } else { 12.0 };
            parts.push(place(
                Rect::new(left, 0.0, width - left - 28.0, height),
                Node::label(text),
            ));
            let over = look == Look::Hover;
            let area = Rect::new(width - 23.0, 3.0, 19.0, 19.0);
            parts.push(drawing(ui, area, art::fold(*open, *main, over)));
            if state.outlined {
                parts.push(outline(ui, Rect::new(2.0, 2.0, width - 4.0, height - 4.0)));
            }
        }
        Kind::Scroll { offset, content } => {
            let view = height;
            parts = scrollbar(ui, whole, *offset, (*content, view), state.part, look);
        }
    }
    clipped(control, stack(parts))
}

fn tool_back(whole: Rect, look: Look, open: bool, parts: &mut Vec<((f32, f32), Element)>) {
    if open || matches!(look, Look::Hover | Look::Pressed) {
        let down = open || look == Look::Pressed;
        let paper = if down {
            Color::rgb(0xe2, 0xe0, 0xd4)
        } else {
            Color::rgb(0xfa, 0xf9, 0xf4)
        };
        let style = Style::fill(paper).border(1.0, color::TOOL_HOVER).radius(3);
        parts.push(place(whole, Node::space(0.0, 0.0).style(style)));
    }
}

/// Renglón que se edita. Se corre para que siempre se vea el cursor.
fn field_text(ui: &mut Ui, rect: Rect, field: &Field, ink: Color, focused: bool) -> ((f32, f32), Element) {
    let (before, after) = field.parts();
    let caret = field_width(ui.fonts, before);
    let view = rect.width - 8.0;
    let shift = (caret + 1.0 - view).max(0.0);
    let mut parts = Vec::new();
    let selected = focused && field.is_selected();
    let ink = if selected { color::WHITE } else { ink };
    if selected {
        let area = Rect::new(-shift, 2.0, caret, rect.height - 6.0);
        parts.push(fill(area, color::SELECTION));
    }
    // Las etiquetas tienen un largo máximo: se dibuja lo que está cerca del cursor.
    let mut x = -shift;
    for text in chunks(before).into_iter().chain(chunks(after)) {
        let wide = field_width(ui.fonts, &text);
        if x + wide > 0.0 && x < view {
            let area = Rect::new(x, 0.0, wide + 2.0, rect.height - 2.0);
            parts.push(place(area, Node::label(label(text, ink))));
        }
        x += wide;
    }
    if focused && !selected {
        let area = Rect::new(caret - shift, 3.0, 1.0, rect.height - 8.0);
        parts.push(fill(area, color::BLACK));
    }
    let area = Rect::new(rect.x + 4.0, rect.y + 1.0, view, rect.height - 2.0);
    place(area, Node::scroll(stack(parts), 0.0))
}

/// Trozos de texto que entran en una etiqueta.
fn chunks(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    letters.chunks(200).map(|chunk| chunk.iter().collect()).collect()
}

/// Ancho de un texto que puede ser largo o terminar en espacios.
pub fn field_width(fonts: &mut Fonts, text: &str) -> f32 {
    let measure =
        |fonts: &mut Fonts, text: String| fonts.measure(&label(text, color::BLACK), f32::INFINITY).0;
    // Los espacios del final no cuentan al medir: se cierra con un punto y se descuenta.
    let dot = measure(fonts, ".".into());
    chunks(text)
        .into_iter()
        .map(|chunk| measure(fonts, chunk + ".") - dot)
        .sum()
}

fn render_list(
    list: &List,
    whole: Rect,
    enabled: bool,
    state: &State,
    ui: &mut Ui,
    parts: &mut Vec<((f32, f32), Element)>,
) {
    parts.push(white_box(whole, enabled));
    let (content, view) = list_heights(list, whole);
    let bar = if content > view { BAR } else { 0.0 };
    let inner = whole.width - 2.0 - bar;
    let columns: Vec<f32> = if list.columns.is_empty() {
        vec![inner]
    } else {
        list.columns.iter().map(|(_, width)| *width).collect()
    };
    let top = whole.height - 1.0 - view;
    if !list.columns.is_empty() {
        let mut x = 1.0;
        for (index, (title, width)) in list.columns.iter().enumerate() {
            let last = index + 1 == list.columns.len();
            let width = if last { inner + 1.0 - x } else { *width };
            let area = Rect::new(x, 1.0, width, HEAD);
            parts.push(drawing(ui, area, art::column(width, HEAD)));
            let area = Rect::new(x + 6.0, 1.0, width - 10.0, HEAD - 2.0);
            parts.push(place(area, Node::label(label(title, color::BLACK))));
            if let Some((_, ascending)) = list.sort.filter(|(column, _)| *column == index) {
                let mark = Rect::new(x + width - 15.0, 7.0, 9.0, 5.0);
                parts.push(drawing(ui, mark, art::sorted(ascending)));
            }
            x += width;
        }
    }
    let offset = state.offset.clamp(0.0, (content - view).max(0.0));
    let height = list.row();
    let first = (offset / height) as usize;
    let count = (view / height) as usize + 2;
    let mut rows = Vec::new();
    for (index, row) in list.rows.iter().enumerate().skip(first).take(count) {
        let y = index as f32 * height - offset;
        let selected = list.selected == Some(index);
        let mut x = 3.0;
        if let Some(on) = row.check {
            let look = if row.locked {
                Look::Disabled
            } else if state.part == Some(Part::Check(index)) {
                state.look
            } else {
                Look::Normal
            };
            rows.push(drawing(
                ui,
                Rect::new(x, y + 2.0, 13.0, 13.0),
                art::check(on, look),
            ));
            x += 17.0;
        }
        if let Some(icon) = &row.icon {
            rows.push(place(Rect::new(x, y, 16.0, 16.0), Node::image(icon.clone())));
            x += 19.0;
        }
        if let Some(color) = row.lamp {
            let body = format!(r#"<circle cx="4.5" cy="4.5" r="4" fill="{color}"/>"#);
            rows.push(drawing(ui, Rect::new(x + 2.0, y + 4.0, 9.0, 9.0), body));
            x += 14.0;
        }
        let ink = if enabled { color::BLACK } else { color::DISABLED };
        let mut start = 0.0;
        if list.tall && !row.note.is_empty() {
            let area = Rect::new(x + 2.0, y + 16.0, (columns[0] - x - 4.0).max(0.0), ROW - 1.0);
            rows.push(place(area, Node::label(label(&row.note, color::NOTE))));
        }
        for (column, (text, width)) in row.cells.iter().zip(&columns).enumerate() {
            let last = column + 1 == columns.len();
            let end = if last { inner } else { start + width };
            let left = if column == 0 { x } else { start + 5.0 };
            let area = Rect::new(left + 2.0, y, (end - left - 4.0).max(0.0), ROW - 1.0);
            if column == 0 && selected {
                let wide = (ui.text_width(text, row.bold) + 4.0).min(end - left);
                let paper = if state.focused {
                    color::SELECTION
                } else {
                    color::SELECTION_IDLE
                };
                rows.push(fill(Rect::new(left, y, wide, ROW - 1.0), paper));
            }
            // Solo se marca la primera columna.
            let marked = column == 0 && selected && state.focused && enabled;
            let fresh = row.fresh && last && enabled;
            let ink = match (marked, fresh) {
                (true, _) => color::WHITE,
                (_, true) => color::FRESH,
                _ => ink,
            };
            let mut text = label(text, ink);
            text.bold = fresh || (row.bold && column == 0);
            rows.push(place(area, Node::label(text)));
            start += width;
        }
    }
    let area = Rect::new(1.0, top, inner, view);
    parts.push(place(area, Node::scroll(stack(rows), 0.0)));
    if bar > 0.0 {
        let area = Rect::new(whole.width - 1.0 - BAR, top, BAR, view);
        parts.extend(scrollbar(
            ui,
            area,
            offset,
            (content, view),
            state.part,
            state.look,
        ));
    }
}

/// Lo que despliega una lista o un menú, con la fila `lit` marcada.
pub fn render_popup(
    kind: &Kind,
    rect: Rect,
    offset: f32,
    lit: Option<usize>,
    ui: &mut Ui,
) -> ((f32, f32), Element) {
    let (row, count, margin) = popup_row(kind);
    let menu = matches!(kind, Kind::Menu { .. });
    let border = if menu { color::MENU_BORDER } else { color::BLACK };
    let view = rect.height - 2.0 * margin;
    let content = count as f32 * row;
    let bar = if content > view + 0.5 { BAR } else { 0.0 };
    let wide = rect.width - 2.0 * margin - bar;
    let mut rows = Vec::new();
    for index in (offset / row) as usize..count {
        let y = index as f32 * row - offset;
        if y > view {
            break;
        }
        let (text, mark, disabled) = match kind {
            Kind::Combo { items, .. } => (items[index].as_str(), false, false),
            Kind::Menu { items, .. } => (
                items[index].text.as_str(),
                items[index].mark,
                items[index].disabled,
            ),
            _ => continue,
        };
        let lit = lit == Some(index) && !disabled;
        if lit {
            rows.push(fill(Rect::new(0.0, y, wide, row), color::SELECTION));
        }
        let ink = match (disabled, lit) {
            (true, _) => color::DISABLED,
            (_, true) => color::WHITE,
            _ => color::BLACK,
        };
        let left = if menu { 20.0 } else { 4.0 };
        if mark {
            let body = format!(r#"<circle cx="3.5" cy="3.5" r="3" fill="{ink}"/>"#);
            rows.push(drawing(ui, Rect::new(7.0, y + row / 2.0 - 3.5, 7.0, 7.0), body));
        }
        rows.push(place(
            Rect::new(left, y, wide - left - 2.0, row),
            Node::label(label(text, ink)),
        ));
    }
    let whole = Rect::new(0.0, 0.0, rect.width, rect.height);
    let style = Style::fill(color::WHITE).border(1.0, border);
    let mut parts = vec![
        place(whole, Node::space(0.0, 0.0).style(style)),
        place(
            Rect::new(margin, margin, wide, view),
            Node::scroll(stack(rows), 0.0),
        ),
    ];
    if bar > 0.0 {
        let area = Rect::new(rect.width - margin - BAR, margin, BAR, view);
        parts.extend(scrollbar(ui, area, offset, (content, view), None, Look::Normal));
    }
    place(rect, stack(parts))
}

/// Recorta el control si le toca.
fn clipped(control: &Control, element: Element) -> ((f32, f32), Element) {
    let rect = control.rect;
    match control.clip {
        None => place(rect, element),
        Some(clip) => {
            let inner = Rect::new(rect.x - clip.x, rect.y - clip.y, rect.width, rect.height);
            place(clip, Node::scroll(stack(vec![place(inner, element)]), 0.0))
        }
    }
}
