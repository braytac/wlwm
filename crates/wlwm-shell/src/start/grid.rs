//! Diseño `pinned-grid`: panel que flota, con la búsqueda arriba, una cuadrícula de anclados y lo
//! recomendado, como Windows 11.

use serde::Deserialize;
use toml::Table;
use wlwm_ui::{Align, Fonts, Label, Node, Rect, Style};

use super::{
    Key, Outcome, StartMenuLayout, StartMsg, Traits,
    common::{
        FOLDER, INDENT, Row, Target, all_apps, category_row, chevron, launch, move_tile, neighbor, new_apps,
        outline, scrollbar, sized, toggle, view_letters,
    },
    finder::Finder,
};
use crate::{
    catalog::Category,
    images::Symbol,
    recent::Recent,
    view::{Ctx, Msg, area, editable, fill, text},
};

pub const NAME: &str = "pinned-grid";

const HEADING_BUTTON: f32 = 24.0;
/// Lo que sobresale a la izquierda del ícono el fondo de una fila elegida.
const ROW_MARGIN: f32 = 8.0;
const MAX_NEW: usize = 6;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    width: i32,
    height: i32,
    /// Entre el menú y la barra o el borde del monitor.
    margin: i32,
    top: i32,
    /// A cada lado de la búsqueda.
    side: i32,
    /// A cada lado de los títulos.
    heading_side: i32,
    search_height: i32,
    /// Centro del título de los anclados.
    heading: i32,
    pinned: Pinned,
    recommended: Recommended,
    list: List,
    footer_height: i32,
    footer_button: i32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pinned {
    left: i32,
    top: i32,
    columns: i32,
    rows: i32,
    cell_width: i32,
    cell_height: i32,
    icon_size: i32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recommended {
    /// Centro de su título.
    heading: i32,
    top: i32,
    left: i32,
    columns: i32,
    rows: i32,
    cell_width: i32,
    cell_height: i32,
    icon_size: i32,
}

/// Lista de todas las aplicaciones.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    top: i32,
    row_height: i32,
    icon_size: i32,
    text_left: i32,
}

pub fn build(options: &Table) -> Result<Box<dyn StartMenuLayout>, toml::de::Error> {
    let options: Options = options.clone().try_into()?;
    let (pinned, recommended, list) = (options.pinned, options.recommended, options.list);
    let sizes = [
        options.margin,
        options.top,
        options.side,
        options.heading_side,
        options.search_height,
        options.heading,
        options.footer_height,
        options.footer_button,
        pinned.left,
        pinned.top,
        pinned.icon_size,
        recommended.heading,
        recommended.top,
        recommended.left,
        recommended.icon_size,
        list.top,
        list.icon_size,
        list.text_left,
    ];
    // Se divide por estas.
    let divisors = [
        options.width,
        options.height,
        pinned.cell_width,
        pinned.cell_height,
        recommended.cell_width,
        recommended.cell_height,
        list.row_height,
    ];
    let counts = [pinned.columns, pinned.rows, recommended.columns, recommended.rows];
    let valid = sizes.iter().all(|size| (0..=4096).contains(size))
        && divisors.iter().all(|size| (8..=4096).contains(size))
        && counts.iter().all(|count| (1..=32).contains(count));
    if !valid {
        return Err(serde::de::Error::custom("hay una medida fuera de rango"));
    }
    Ok(Box::new(Grid::new(options)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    /// Todas las aplicaciones.
    All,
    /// Todo lo recomendado.
    More,
}

/// Lo que se puede elegir con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// «Todas las aplicaciones», o «Atrás» en las otras páginas.
    Switch,
    /// Un anclado, contando los de las páginas anteriores.
    Pin(usize),
    /// Una fila de la lista.
    Row(usize),
    More,
    Recommended(usize),
    User,
    Power,
}

impl Spot {
    /// Tab va de una zona a la siguiente.
    fn zone(self) -> u8 {
        match self {
            Self::Switch => 0,
            Self::Pin(_) | Self::Row(_) => 1,
            Self::More => 2,
            Self::Recommended(_) => 3,
            Self::User | Self::Power => 4,
        }
    }
}

enum Suggestion<'a> {
    New(&'a str),
    File(&'a Recent),
}

impl Suggestion<'_> {
    fn msg(&self) -> Msg {
        match self {
            Self::New(app) => launch(app),
            Self::File(recent) => Msg::OpenFile(recent.path.clone()),
        }
    }
}

/// Dónde quedó cada parte: en un monitor bajo hay menos filas de anclados.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    width: f32,
    height: f32,
    columns: usize,
    rows: usize,
    /// Cuánto sube lo que va debajo de los anclados.
    lift: f32,
    /// Alto sin el pie.
    body: f32,
    /// Va la parte de lo recomendado.
    recommended: bool,
}

struct Drag {
    pin: usize,
    from: (f64, f64),
    to: (f64, f64),
}

struct Grid {
    options: Options,
    finder: Finder,
    page: Page,
    /// Página de anclados.
    pins: usize,
    focus: Option<Spot>,
    letters: bool,
    /// Categorías desplegadas.
    open: Vec<Category>,
    offset: f32,
    drag: Option<Drag>,
}

/// Anclados instalados, con su lugar entre los grupos.
fn pins<'a>(ctx: &Ctx<'a>) -> Vec<((usize, usize), &'a str)> {
    let groups = ctx.store.groups.iter().enumerate();
    groups
        .flat_map(|(group, content)| {
            let tiles = content.tiles.iter().enumerate();
            tiles.map(move |(tile, content)| ((group, tile), content.app.as_str()))
        })
        .filter(|(_, app)| ctx.catalog.apps.get(app).is_some())
        .collect()
}

/// Los programas nuevos primero y después los archivos.
fn suggestions<'a>(ctx: &Ctx<'a>) -> Vec<Suggestion<'a>> {
    let apps = new_apps(ctx).into_iter().take(MAX_NEW);
    let files = ctx.recent.iter().filter(|_| ctx.show_recent);
    let files = files.map(Suggestion::File);
    apps.map(|(_, app)| Suggestion::New(app)).chain(files).collect()
}

/// Filas de `row` que hay que sacar para achicar `height`.
fn rows_for(height: i32, row: i32) -> i32 {
    (height + row - 1) / row
}

fn is_choice(row: Option<&Row>) -> bool {
    row.is_some_and(|row| row.msg().is_some())
}

impl Grid {
    fn new(options: Options) -> Self {
        Self {
            options,
            finder: Finder::default(),
            page: Page::Home,
            pins: 0,
            focus: None,
            letters: false,
            open: Vec::new(),
            offset: 0.0,
            drag: None,
        }
    }

    fn shape(&self, size: (i32, i32), ctx: &Ctx) -> Shape {
        let (options, pinned) = (&self.options, self.options.pinned);
        let missing = (options.height - size.1).max(0);
        let removed = rows_for(missing, pinned.cell_height).min(pinned.rows - 1);
        let columns = ((size.0 - 2 * pinned.left) / pinned.cell_width).clamp(1, pinned.columns);
        let body = (size.1 - options.footer_height).max(0);
        let mut rows = pinned.rows - removed;
        if !ctx.show_recent {
            // Los anclados ocupan también el lugar de lo recomendado.
            rows = rows.max((body - pinned.top) / pinned.cell_height);
        }
        Shape {
            width: size.0 as f32,
            height: size.1 as f32,
            columns: columns as usize,
            rows: rows as usize,
            lift: (removed * pinned.cell_height) as f32,
            body: body as f32,
            recommended: ctx.show_recent,
        }
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.letters = false;
        self.open.clear();
        self.offset = 0.0;
        self.focus = None;
    }

    fn pin_rect(&self, shape: &Shape, slot: usize) -> Rect {
        let pinned = self.options.pinned;
        let (column, row) = (slot % shape.columns, slot / shape.columns);
        Rect::new(
            (pinned.left + column as i32 * pinned.cell_width) as f32,
            (pinned.top + row as i32 * pinned.cell_height) as f32,
            pinned.cell_width as f32,
            pinned.cell_height as f32,
        )
    }

    /// Columnas de lo recomendado que entran.
    fn recommended_columns(&self, shape: &Shape) -> usize {
        let part = self.options.recommended;
        let room = shape.width as i32 - part.left;
        (room / part.cell_width).clamp(1, part.columns) as usize
    }

    /// Lugar de lo recomendado: el de la página principal, o en la suya sin desplazar.
    fn recommended_rect(&self, shape: &Shape, index: usize) -> Rect {
        let part = self.options.recommended;
        let columns = self.recommended_columns(shape);
        let top = match self.page {
            Page::More => 0.0,
            _ => part.top as f32 - shape.lift,
        };
        Rect::new(
            part.left as f32 - ROW_MARGIN + (index % columns) as f32 * part.cell_width as f32,
            top + (index / columns) as f32 * part.cell_height as f32,
            part.cell_width as f32,
            part.cell_height as f32,
        )
    }

    /// Cuántos recomendados entran en la página principal.
    fn recommended_count(&self, shape: &Shape) -> usize {
        if !shape.recommended {
            return 0;
        }
        let part = self.options.recommended;
        let room = shape.body - (part.top as f32 - shape.lift);
        let rows = (room / part.cell_height as f32).floor().max(0.0) as usize;
        rows.min(part.rows as usize) * self.recommended_columns(shape)
    }

    /// Parte de abajo del título, y lo que se desplaza en las páginas con lista.
    fn view_height(&self, shape: &Shape) -> f32 {
        (shape.body - self.options.list.top as f32).max(0.0)
    }

    fn content_height(&self, shape: &Shape, ctx: &Ctx) -> f32 {
        match self.page {
            Page::Home => 0.0,
            Page::All => (all_apps(ctx, &self.open).len() as i32 * self.options.list.row_height) as f32,
            Page::More => {
                let rows = suggestions(ctx).len().div_ceil(self.recommended_columns(shape));
                (rows as i32 * self.options.recommended.cell_height) as f32
            }
        }
    }

    fn pin_pages(&self, shape: &Shape, ctx: &Ctx) -> usize {
        pins(ctx).len().div_ceil(shape.columns * shape.rows).max(1)
    }

    /// Lo que se ve existe, aunque hayan cambiado los programas o el monitor.
    fn clamp(&mut self, shape: &Shape, ctx: &Ctx) {
        self.pins = self.pins.min(self.pin_pages(shape, ctx) - 1);
        let most = (self.content_height(shape, ctx) - self.view_height(shape)).max(0.0);
        self.offset = self.offset.clamp(0.0, most);
    }

    fn footer_rect(&self, shape: &Shape, spot: Spot) -> Rect {
        let options = &self.options;
        let side = options.footer_button as f32;
        let y = shape.body + (options.footer_height as f32 - side) / 2.0;
        let right = shape.width - options.heading_side as f32 + 11.0;
        match spot {
            Spot::User => {
                let left = options.heading_side as f32 - ROW_MARGIN;
                let width = (right - side - left - 8.0).clamp(0.0, 240.0);
                Rect::new(left, y, width, side)
            }
            _ => Rect::new(right - side, y, side, side),
        }
    }

    /// Todo lo que se puede elegir en esta página, con su lugar. Las filas de una lista se
    /// recorren aparte.
    fn spots(&self, shape: &Shape, ctx: &Ctx) -> Vec<(Spot, Rect)> {
        let options = &self.options;
        let right = shape.width - options.heading_side as f32 - 100.0;
        let heading = |center: f32| Rect::new(right, center - 12.0, 100.0, HEADING_BUTTON);
        let mut spots = vec![(Spot::Switch, heading(options.heading as f32))];
        if self.page == Page::Home {
            let each = shape.columns * shape.rows;
            let first = self.pins * each;
            let last = pins(ctx).len().min(first + each);
            spots.extend((first..last).map(|pin| (Spot::Pin(pin), self.pin_rect(shape, pin - first))));
            let shown = self.recommended_count(shape);
            let suggestions = suggestions(ctx).len();
            if suggestions > shown && shown > 0 {
                let center = options.recommended.heading as f32 - shape.lift;
                spots.push((Spot::More, heading(center)));
            }
            spots.extend((0..suggestions.min(shown)).map(|index| {
                let spot = Spot::Recommended(index);
                (spot, self.recommended_rect(shape, index))
            }));
        }
        spots.extend([Spot::User, Spot::Power].map(|spot| (spot, self.footer_rect(shape, spot))));
        spots
    }

    fn msg(&self, spot: Spot, ctx: &Ctx) -> Option<Msg> {
        Some(match spot {
            Spot::Switch if self.page == Page::Home => Msg::Start(StartMsg::AllApps),
            Spot::Switch => Msg::Start(StartMsg::Home),
            Spot::Pin(pin) => launch(pins(ctx).get(pin)?.1),
            Spot::Row(row) => all_apps(ctx, &self.open).get(row)?.msg()?,
            Spot::More => Msg::Start(StartMsg::Recommended),
            Spot::Recommended(index) => suggestions(ctx).get(index)?.msg(),
            Spot::User => Msg::UserMenu,
            Spot::Power => Msg::PowerMenu,
        })
    }

    /// Primer elemento de la lista de esta página, si tiene.
    fn first_in_list(&self, ctx: &Ctx) -> Option<Spot> {
        match self.page {
            Page::Home => None,
            Page::All => {
                let rows = all_apps(ctx, &self.open);
                (0..rows.len())
                    .find(|row| is_choice(rows.get(*row)))
                    .map(Spot::Row)
            }
            Page::More => (!suggestions(ctx).is_empty()).then_some(Spot::Recommended(0)),
        }
    }

    fn move_focus(&mut self, key: Key, shape: &Shape, ctx: &Ctx) {
        let spots = self.spots(shape, ctx);
        let first_pin = Some(Spot::Pin(self.pins * shape.columns * shape.rows))
            .filter(|spot| spots.iter().any(|(other, _)| other == spot));
        let first = self.first_in_list(ctx).or(first_pin).unwrap_or(Spot::Switch);
        let Some(focus) = self.focus else {
            self.focus = Some(first);
            return self.reveal(shape, ctx);
        };
        let next = match (focus, key) {
            (_, Key::Tab) => {
                let mut zones: Vec<Spot> = spots.iter().map(|(spot, _)| *spot).collect();
                zones.extend(self.first_in_list(ctx));
                let after = zones.iter().filter(|spot| spot.zone() > focus.zone());
                let next = after.min_by_key(|spot| spot.zone());
                Some(next.copied().unwrap_or(Spot::Switch))
            }
            (Spot::Row(row), _) => self.move_row(row, key, shape, ctx),
            (Spot::Recommended(index), _) if self.page == Page::More => {
                let columns = self.recommended_columns(shape);
                let last = suggestions(ctx).len().saturating_sub(1);
                let page = columns * (self.view_height(shape) / 48.0) as usize;
                match key {
                    Key::Up if index < columns => Some(Spot::Switch),
                    Key::Up => Some(Spot::Recommended(index - columns)),
                    Key::Down if index + columns > last => Some(Spot::User),
                    Key::Down => Some(Spot::Recommended(index + columns)),
                    Key::Left => Some(Spot::Recommended(index.saturating_sub(1))),
                    Key::Right => Some(Spot::Recommended((index + 1).min(last))),
                    Key::PageUp => Some(Spot::Recommended(index.saturating_sub(page))),
                    Key::PageDown => Some(Spot::Recommended((index + page).min(last))),
                    Key::Home => Some(Spot::Recommended(0)),
                    Key::End => Some(Spot::Recommended(last)),
                    _ => None,
                }
            }
            (Spot::Switch, Key::Down) if self.page != Page::Home => Some(first),
            (Spot::User | Spot::Power, Key::Up) if self.page != Page::Home => Some(first),
            (Spot::User | Spot::Power, Key::Left) => Some(Spot::User),
            (Spot::User | Spot::Power, Key::Right) => Some(Spot::Power),
            (Spot::Pin(_), Key::Home) => first_pin,
            (Spot::Pin(_), Key::End) => spots
                .iter()
                .rev()
                .map(|(spot, _)| *spot)
                .find(|spot| matches!(spot, Spot::Pin(_))),
            (_, Key::PageUp | Key::PageDown) if self.page == Page::Home => {
                self.turn(key == Key::PageDown, shape, ctx);
                return;
            }
            (_, Key::Up | Key::Down | Key::Left | Key::Right) => {
                let places: Vec<Rect> = spots.iter().map(|(_, rect)| *rect).collect();
                let at = spots.iter().position(|(spot, _)| *spot == focus);
                at.and_then(|at| neighbor(&places, at, key))
                    .map(|index| spots[index].0)
            }
            _ => None,
        };
        self.focus = next.or(self.focus);
        self.reveal(shape, ctx);
    }

    fn move_row(&self, row: usize, key: Key, shape: &Shape, ctx: &Ctx) -> Option<Spot> {
        let rows = all_apps(ctx, &self.open);
        let page = (self.view_height(shape) / self.options.list.row_height as f32) as usize;
        let is_choice = |row: &usize| is_choice(rows.get(*row));
        let last = rows.len().saturating_sub(1);
        match key {
            Key::Up => {
                return (0..row)
                    .rev()
                    .find(is_choice)
                    .map(Spot::Row)
                    .or(Some(Spot::Switch));
            }
            Key::Down => (row + 1..rows.len()).find(is_choice),
            Key::PageUp => (row.saturating_sub(page)..rows.len()).find(is_choice),
            Key::PageDown => (0..=(row + page).min(last)).rev().find(is_choice),
            Key::Home => (0..rows.len()).find(is_choice),
            Key::End => (0..rows.len()).rev().find(is_choice),
            _ => None,
        }
        .map(Spot::Row)
    }

    /// Pasa la página de anclados.
    fn turn(&mut self, forward: bool, shape: &Shape, ctx: &Ctx) {
        let last = self.pin_pages(shape, ctx) - 1;
        self.pins = if forward {
            (self.pins + 1).min(last)
        } else {
            self.pins.saturating_sub(1)
        };
        self.focus = self
            .focus
            .map(|_| Spot::Pin(self.pins * shape.columns * shape.rows));
    }

    /// Mueve la lista para que se vea lo elegido con el teclado.
    fn reveal(&mut self, shape: &Shape, ctx: &Ctx) {
        let (top, height) = match self.focus {
            Some(Spot::Row(row)) => {
                let height = self.options.list.row_height as f32;
                (row as f32 * height, height)
            }
            Some(Spot::Recommended(index)) if self.page == Page::More => {
                let rect = self.recommended_rect(shape, index);
                (rect.y, rect.height)
            }
            _ => return,
        };
        let view = self.view_height(shape);
        self.offset = self.offset.min(top).max(top + height - view);
        self.clamp(shape, ctx);
    }

    /// Marca lo elegido con el teclado.
    fn focused(&self, node: Node<Msg>, spot: Spot, ctx: &Ctx) -> Node<Msg> {
        if self.focus == Some(spot) {
            let style = outline(ctx.skin.colors.panel_text).radius(ctx.skin.radius.control);
            node.style(style)
        } else {
            node
        }
    }

    fn row_hover(ctx: &Ctx) -> Style {
        fill(ctx.skin.colors.row_hover).radius(ctx.skin.radius.control)
    }

    fn view_input(&self, shape: &Shape, ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let options = &self.options;
        let colors = ctx.skin.colors;
        let (width, height) = (
            shape.width - 2.0 * options.side as f32,
            options.search_height as f32,
        );
        let symbol = ctx.symbol(Symbol::Search, 16, colors.panel_text_secondary);
        let room = width - 56.0;
        let input = if self.finder.field.is_empty() && !self.finder.asked {
            let hint = Label::new(ctx.texts.start.hint.as_str(), colors.panel_text_secondary).size(14);
            text(hint, room, height)
        } else {
            editable(&self.finder.field, colors.panel_text, 14, room, height, fonts)
        };
        let border = if self.finder.active() {
            colors.accent
        } else {
            colors.control_border
        };
        let style = Style::fill(colors.field_background).border(1.0, border);
        // Con esquinas rectas, el cuadro también.
        let style = if ctx.skin.radius.control > 0 {
            style.radius(options.search_height / 2)
        } else {
            style
        };
        let parts = vec![((16.0, (height - 16.0) / 2.0), symbol), ((43.0, 0.0), input)];
        area(width, height, parts)
            .style(style)
            .on(Msg::Start(StartMsg::Search))
    }

    /// Título de una parte, centrado en `center`, y su botón.
    fn view_heading(
        &self,
        (title, center): (&str, f32),
        button: Option<(Spot, &str, Symbol)>,
        shape: &Shape,
        ctx: &mut Ctx,
        fonts: &mut Fonts,
    ) -> Vec<((f32, f32), Node<Msg>)> {
        let colors = ctx.skin.colors;
        let side = self.options.heading_side as f32;
        let title = Label::new(title, colors.panel_text).size(14).bold();
        let mut children = vec![(
            (side, center - HEADING_BUTTON / 2.0),
            text(title, shape.width - 2.0 * side - 100.0, HEADING_BUTTON),
        )];
        let Some((spot, label, symbol)) = button else {
            return children;
        };
        let label = Label::new(label, colors.panel_text);
        let long = fonts.measure(&label, 200.0).0;
        let width = long + 31.0;
        let icon = ctx.symbol(symbol, 10, colors.panel_text);
        // La flecha de volver va antes del texto.
        let (icon_x, text_x) = if symbol == Symbol::Back {
            (7.0, 22.0)
        } else {
            (long + 15.0, 7.0)
        };
        let parts = vec![
            ((icon_x, 7.0), icon),
            ((text_x, 0.0), text(label, long + 1.0, HEADING_BUTTON)),
        ];
        let radius = ctx.skin.radius.control;
        let style = |fill| {
            Style::fill(fill)
                .border(1.0, colors.control_border)
                .radius(radius)
        };
        let focused = self.focus == Some(spot);
        let mut resting = style(colors.control_background);
        if focused {
            resting = resting.border(1.0, colors.panel_text);
        }
        let node = area(width, HEADING_BUTTON, parts)
            .style(resting)
            .hover(style(colors.search_card));
        if let Some(msg) = self.msg(spot, ctx) {
            let x = shape.width - side - width;
            children.push(((x, center - HEADING_BUTTON / 2.0), node.on(msg)));
        }
        children
    }

    fn view_pin(&self, app: &str, spot: Spot, ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let pinned = self.options.pinned;
        let (width, height) = (pinned.cell_width as f32, pinned.cell_height as f32);
        let name = ctx.catalog.apps.get(app).map_or("", |entry| entry.name.as_str());
        let label = Label::new(name, ctx.skin.colors.panel_text)
            .align(Align::Center)
            .lines(2);
        let room = width - 8.0;
        let line = fonts.measure(&label.clone().lines(1), room).1;
        let tall = fonts.measure(&label, room).1.min(height - 61.0 + line / 2.0);
        let icon = ctx.app_icon(Some(app), pinned.icon_size);
        let node = area(
            width,
            height,
            vec![
                (((width - pinned.icon_size as f32) / 2.0, 16.0), icon),
                // El primer renglón queda siempre a la misma altura.
                ((4.0, 61.0 - (line / 2.0).round()), text(label, room, tall)),
            ],
        )
        .hover(Self::row_hover(ctx))
        .on(launch(app));
        self.focused(node, spot, ctx)
    }

    fn view_suggestion(&self, suggestion: &Suggestion, spot: Spot, ctx: &mut Ctx) -> Node<Msg> {
        let part = self.options.recommended;
        let colors = ctx.skin.colors;
        let (width, height) = (part.cell_width as f32, part.cell_height as f32);
        let texts = ctx.texts;
        let (icon, name, detail) = match suggestion {
            Suggestion::New(app) => {
                let name = ctx.catalog.apps.get(app).map_or("", |entry| entry.name.as_str());
                let icon = ctx.app_icon(Some(app), part.icon_size);
                (icon, name.to_owned(), texts.start.new.clone())
            }
            Suggestion::File(recent) => {
                let name = recent.path.file_name().unwrap_or_default().to_string_lossy();
                let icon = ctx.named_icon(&recent.icon, part.icon_size);
                (icon, name.into_owned(), texts.ago(recent.used, ctx.now))
            }
        };
        let left = ROW_MARGIN + part.icon_size as f32 + 13.0;
        let room = width - left - 8.0;
        let node = area(
            width,
            height,
            vec![
                ((ROW_MARGIN + 1.0, (height - part.icon_size as f32) / 2.0), icon),
                (
                    (left, 10.0),
                    text(Label::new(name, colors.panel_text), room, 16.0),
                ),
                (
                    (left, 26.0),
                    text(Label::new(detail, colors.panel_text_secondary), room, 16.0),
                ),
            ],
        )
        .hover(Self::row_hover(ctx))
        .on(suggestion.msg());
        self.focused(node, spot, ctx)
    }

    fn view_home(&self, shape: &Shape, ctx: &mut Ctx, fonts: &mut Fonts) -> Vec<((f32, f32), Node<Msg>)> {
        let colors = ctx.skin.colors;
        let texts = &ctx.texts.start;
        let mut children = self.view_heading(
            (&texts.pinned, self.options.heading as f32),
            Some((Spot::Switch, &texts.all, Symbol::Next)),
            shape,
            ctx,
            fonts,
        );
        let each = shape.columns * shape.rows;
        let mut dragged = None;
        for (index, (_, app)) in pins(ctx).into_iter().enumerate() {
            let node = |ctx: &mut Ctx, fonts: &mut Fonts| self.view_pin(app, Spot::Pin(index), ctx, fonts);
            let here = index / each == self.pins;
            match &self.drag {
                Some(drag) if drag.pin == index => {
                    let (x, y) = (drag.to.0 as f32, drag.to.1 as f32);
                    let cell = self.options.pinned;
                    let corner = (x - cell.cell_width as f32 / 2.0, y - 32.0);
                    dragged = Some((corner, node(ctx, fonts)));
                }
                _ if here => {
                    let rect = self.pin_rect(shape, index % each);
                    children.push(((rect.x, rect.y), node(ctx, fonts)));
                }
                _ => {}
            }
        }
        let pages = self.pin_pages(shape, ctx);
        if pages > 1 {
            // Puntos al costado, uno por página.
            let top = self.options.pinned.top as f32
                + (shape.rows as f32 * self.options.pinned.cell_height as f32 - pages as f32 * 16.0) / 2.0;
            for page in 0..pages {
                let (side, color) = if page == self.pins {
                    (6.0, colors.panel_text)
                } else {
                    (4.0, colors.panel_text_secondary)
                };
                let dot = Node::space(side, side).style(fill(color).radius(side as i32 / 2));
                let corner = ((16.0 - side) / 2.0, (16.0 - side) / 2.0);
                let node = area(16.0, 16.0, vec![(corner, dot)]).on(Msg::Start(StartMsg::PinPage(page)));
                children.push(((shape.width - 24.0, top + page as f32 * 16.0), node));
            }
        }

        let shown = self.recommended_count(shape);
        if shown > 0 {
            let suggestions = suggestions(ctx);
            let more = (suggestions.len() > shown).then_some((Spot::More, texts.more.as_str(), Symbol::Next));
            let center = self.options.recommended.heading as f32 - shape.lift;
            children.extend(self.view_heading((&texts.recommended, center), more, shape, ctx, fonts));
            for (index, suggestion) in suggestions.iter().take(shown).enumerate() {
                let rect = self.recommended_rect(shape, index);
                let node = self.view_suggestion(suggestion, Spot::Recommended(index), ctx);
                children.push(((rect.x, rect.y), node));
            }
            if suggestions.is_empty() {
                children.push(self.view_empty(self.options.recommended.top as f32 - shape.lift, shape, ctx));
            }
        }
        children.extend(dragged);
        children
    }

    fn view_empty(&self, top: f32, shape: &Shape, ctx: &Ctx) -> ((f32, f32), Node<Msg>) {
        let side = self.options.heading_side as f32;
        let label = Label::new(
            ctx.texts.start.no_recommended.as_str(),
            ctx.skin.colors.panel_text_secondary,
        );
        let width = shape.width - 2.0 * side;
        ((side, top), text(label.lines(2), width, 40.0))
    }

    /// Página con un título, «Atrás» y una lista que se desplaza.
    fn view_page(
        &self,
        title: &str,
        shape: &Shape,
        ctx: &mut Ctx,
        fonts: &mut Fonts,
    ) -> Vec<((f32, f32), Node<Msg>)> {
        let back = Some((Spot::Switch, ctx.texts.start.back.as_str(), Symbol::Back));
        let mut children = self.view_heading((title, self.options.heading as f32), back, shape, ctx, fonts);
        let top = self.options.list.top as f32;
        let (width, view) = (shape.width, self.view_height(shape));
        if self.letters {
            children.push(((0.0, top), view_letters((width, view), ctx)));
            return children;
        }
        let total = self.content_height(shape, ctx);
        let rows = match self.page {
            Page::More => self.view_all_suggestions(shape, ctx),
            _ => self.view_rows(shape, ctx),
        };
        if rows.is_empty() {
            children.push(self.view_empty(top, shape, ctx));
            return children;
        }
        let list = area(width, total, rows);
        let mut layers = vec![((0.0, 0.0), sized(Node::scroll(list, self.offset), width, view))];
        layers.extend(scrollbar(self.offset, view, total, (0.0, width), ctx));
        children.push(((0.0, top), area(width, view, layers)));
        children
    }

    fn view_all_suggestions(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        suggestions(ctx)
            .iter()
            .enumerate()
            .map(|(index, suggestion)| {
                let rect = self.recommended_rect(shape, index);
                let node = self.view_suggestion(suggestion, Spot::Recommended(index), ctx);
                ((rect.x, rect.y), node)
            })
            .collect()
    }

    fn view_rows(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        let list = self.options.list;
        let colors = ctx.skin.colors;
        let side = self.options.side as f32;
        let (width, height) = (shape.width - 2.0 * side, list.row_height as f32);
        let icon_size = list.icon_size as f32;
        let icon_left = list.text_left as f32 - side - 20.0 - icon_size;
        let first = (self.offset / height).floor() as usize;
        let count = (self.view_height(shape) / height).ceil() as usize + 1;
        let rows = all_apps(ctx, &self.open);
        let mut children = Vec::new();
        for (index, row) in rows.iter().enumerate().skip(first).take(count) {
            let node = match row {
                Row::App(id) | Row::Inside(id) => {
                    let name = ctx.catalog.apps.get(id).map_or("", |entry| entry.name.as_str());
                    let label = Label::new(name, colors.panel_text);
                    let shift = if matches!(row, Row::Inside(_)) {
                        INDENT
                    } else {
                        0.0
                    };
                    let left = list.text_left as f32 - side + shift;
                    let icon = ctx.app_icon(Some(id), list.icon_size);
                    let parts = vec![
                        ((icon_left + shift, (height - icon_size) / 2.0), icon),
                        ((left, 0.0), text(label, width - left - 8.0, height)),
                    ];
                    area(width, height, parts)
                        .hover(Self::row_hover(ctx))
                        .on(launch(id))
                }
                Row::Letter(letter) => {
                    let label = Label::new(letter.to_string(), colors.panel_text).align(Align::Center);
                    let label = text(label.size(14), icon_size, height);
                    area(width, height, vec![((icon_left, 0.0), label)])
                        .hover(Self::row_hover(ctx))
                        .on(Msg::Start(StartMsg::Letters))
                }
                Row::Category(category, open) => {
                    let label = Label::new(ctx.texts.category(*category), colors.panel_text);
                    let left = list.text_left as f32 - side;
                    let icon = ctx.named_icon(FOLDER, list.icon_size);
                    let arrow = ctx.symbol(chevron(*open), 12, colors.panel_text_secondary);
                    let parts = vec![
                        ((icon_left, (height - icon_size) / 2.0), icon),
                        ((left, 0.0), text(label, width - left - 40.0, height)),
                        ((width - 28.0, (height - 12.0) / 2.0), arrow),
                    ];
                    area(width, height, parts)
                        .hover(Self::row_hover(ctx))
                        .on(Msg::Start(StartMsg::Category(*category)))
                }
                Row::Recent => continue,
            };
            let node = self.focused(node, Spot::Row(index), ctx);
            children.push(((side, index as f32 * height), node));
        }
        children
    }

    fn view_footer(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        let colors = ctx.skin.colors;
        let height = self.options.footer_height as f32;
        let back = Node::space(shape.width, height).style(fill(ctx.skin.fills.panel_footer));
        let line = Node::space(shape.width, 1.0).style(fill(colors.panel_border));
        let mut children = vec![((0.0, shape.body), back), ((0.0, shape.body), line)];

        let user = self.footer_rect(shape, Spot::User);
        let face = ctx.symbol(Symbol::User, 16, colors.panel_text);
        let circle = Style::fill(colors.control_background)
            .border(1.0, colors.control_border)
            .radius(16);
        let face = area(32.0, 32.0, vec![((8.0, 8.0), face)]).style(circle);
        let name = Label::new(ctx.user.name.as_str(), colors.panel_text);
        let parts = vec![
            ((ROW_MARGIN + 1.0, (user.height - 32.0) / 2.0), face),
            ((53.0, 0.0), text(name, user.width - 61.0, user.height)),
        ];
        let node = area(user.width, user.height, parts)
            .hover(Self::row_hover(ctx))
            .on(Msg::UserMenu);
        children.push(((user.x, user.y), self.focused(node, Spot::User, ctx)));

        let power = self.footer_rect(shape, Spot::Power);
        let icon = ctx.symbol(Symbol::Power, 16, colors.panel_text);
        let margin = (power.width - 16.0) / 2.0;
        let node = area(power.width, power.height, vec![((margin, margin), icon)])
            .hover(Self::row_hover(ctx))
            .on(Msg::PowerMenu);
        children.push(((power.x, power.y), self.focused(node, Spot::Power, ctx)));
        children
    }

    /// Anclado en este punto del menú.
    fn pin_at(&self, at: (f64, f64), shape: &Shape, ctx: &Ctx) -> Option<usize> {
        let each = shape.columns * shape.rows;
        let slot = (0..each).find(|slot| self.pin_rect(shape, *slot).contains(at))?;
        let pin = self.pins * each + slot;
        (pin < pins(ctx).len()).then_some(pin)
    }
}

impl StartMenuLayout for Grid {
    fn traits(&self) -> Traits {
        Traits {
            margin: self.options.margin,
            resizable: false,
            tile_sizes: false,
        }
    }

    fn open(&mut self) {
        *self = Self::new(self.options.clone());
    }

    fn search(&mut self) {
        self.open();
        self.finder.asked = true;
    }

    fn preload(&self, ctx: &mut Ctx) {
        let catalog = ctx.catalog;
        for (id, _) in catalog.shown() {
            ctx.app_icon(Some(id), self.options.list.icon_size);
        }
        ctx.named_icon(FOLDER, self.options.list.icon_size);
        for (_, app) in pins(ctx) {
            ctx.app_icon(Some(app), self.options.pinned.icon_size);
        }
        for suggestion in suggestions(ctx) {
            let size = self.options.recommended.icon_size;
            match suggestion {
                Suggestion::New(app) => ctx.app_icon(Some(app), size),
                Suggestion::File(recent) => ctx.named_icon(&recent.icon, size),
            };
        }
    }

    fn selected(&self, _: (i32, i32), ctx: &Ctx) -> Option<Msg> {
        if self.finder.active() {
            return self.finder.selected();
        }
        self.msg(self.focus?, ctx)
    }

    fn size(&self, _: Option<(i32, i32)>, room: (i32, i32)) -> (i32, i32) {
        let options = &self.options;
        // Si no entra, pierde filas de anclados enteras.
        let missing = (options.height - room.1).max(0);
        let rows = rows_for(missing, options.pinned.cell_height).min(options.pinned.rows - 1);
        let height = options.height - rows * options.pinned.cell_height;
        (options.width.min(room.0).max(1), height.min(room.1).max(1))
    }

    fn view(&mut self, size: (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let shape = self.shape(size, ctx);
        self.clamp(&shape, ctx);
        let options = &self.options;
        let input = self.view_input(&shape, ctx, fonts);
        let mut children = if self.finder.active() {
            let top = (options.top + options.search_height) as f32 + 8.0;
            let room = (shape.width - 24.0, shape.height - top - 12.0);
            vec![((12.0, top), self.finder.view(room, ctx))]
        } else {
            let texts = &ctx.texts.start;
            let mut children = match self.page {
                Page::Home => self.view_home(&shape, ctx, fonts),
                Page::All => self.view_page(&texts.all, &shape, ctx, fonts),
                Page::More => self.view_page(&texts.recommended, &shape, ctx, fonts),
            };
            // El pie tapa lo que no entra.
            children.extend(self.view_footer(&shape, ctx));
            children
        };
        children.push(((options.side as f32, options.top as f32), input));
        let colors = ctx.skin.colors;
        area(shape.width, shape.height, children)
            .style(
                Style::fill(colors.panel_background)
                    .border(1.0, colors.panel_border)
                    .radius(ctx.skin.radius.panel),
            )
            .on(Msg::Nothing)
    }

    fn handle(&mut self, msg: StartMsg, size: (i32, i32), ctx: &Ctx) {
        let shape = self.shape(size, ctx);
        match msg {
            StartMsg::Search => self.finder.asked = true,
            StartMsg::Home => self.go(Page::Home),
            StartMsg::AllApps => self.go(Page::All),
            StartMsg::Recommended => self.go(Page::More),
            StartMsg::PinPage(page) => {
                self.pins = page;
                self.focus = None;
            }
            StartMsg::Letters => self.letters = !self.letters,
            StartMsg::Letter(letter) => {
                self.letters = false;
                let row = all_apps(ctx, &self.open)
                    .iter()
                    .position(|row| *row == Row::Letter(letter));
                if let Some(row) = row {
                    self.offset = (row as i32 * self.options.list.row_height) as f32;
                }
            }
            StartMsg::Category(category) => {
                toggle(&mut self.open, category);
                // Las filas de abajo se corrieron: lo elegido pasa a ser la categoría.
                if let (Some(Spot::Row(_)), Some(row)) =
                    (self.focus, category_row(&all_apps(ctx, &self.open), category))
                {
                    self.focus = Some(Spot::Row(row));
                }
            }
            // De otros diseños.
            StartMsg::Rail | StartMsg::Rename(_) => {}
        }
        self.clamp(&shape, ctx);
    }

    fn key(&mut self, key: Key, size: (i32, i32), ctx: &Ctx) -> Outcome {
        if self.finder.active() {
            return self.finder.key(key, ctx);
        }
        let shape = self.shape(size, ctx);
        match key {
            Key::Escape if self.letters => self.letters = false,
            Key::Escape if self.page != Page::Home => self.go(Page::Home),
            Key::Escape => return Outcome::Close,
            Key::Enter => {
                let msg = self.focus.and_then(|spot| self.msg(spot, ctx));
                return msg.map_or(Outcome::Nothing, Outcome::Do);
            }
            Key::Backspace | Key::Delete => {}
            key => {
                self.letters = false;
                self.move_focus(key, &shape, ctx);
            }
        }
        Outcome::Nothing
    }

    fn insert(&mut self, text: &str, ctx: &Ctx) {
        self.finder.insert(text, ctx);
    }

    fn scroll(&mut self, _: (f64, f64), amount: f64, size: (i32, i32), ctx: &Ctx) {
        if self.finder.active() || self.letters {
            return;
        }
        let shape = self.shape(size, ctx);
        if self.page == Page::Home {
            // Un paso de la rueda, una página.
            if amount != 0.0 {
                self.turn(amount > 0.0, &shape, ctx);
            }
            return;
        }
        self.offset += amount as f32;
        self.clamp(&shape, ctx);
    }

    fn drag(&mut self, from: (f64, f64), to: (f64, f64), size: (i32, i32), ctx: &Ctx) -> bool {
        if let Some(drag) = &mut self.drag {
            drag.to = (drag.from.0 + to.0 - from.0, drag.from.1 + to.1 - from.1);
            return true;
        }
        if self.finder.active() || self.page != Page::Home {
            return false;
        }
        let Some(pin) = self.pin_at(from, &self.shape(size, ctx), ctx) else {
            return false;
        };
        self.drag = Some(Drag { pin, from, to });
        true
    }

    fn finish_drag(&mut self, size: (i32, i32), ctx: &Ctx) -> Outcome {
        let Some(drag) = self.drag.take() else {
            return Outcome::Nothing;
        };
        let shape = self.shape(size, ctx);
        let pins = pins(ctx);
        let place = |pin: usize| pins.get(pin).map(|(place, _)| *place);
        // Queda en el lugar en el que se suelta; en un hueco de la cuadrícula, al final.
        let pinned = self.options.pinned;
        let bottom = f64::from(pinned.top + shape.rows as i32 * pinned.cell_height);
        let to = match self.pin_at(drag.to, &shape, ctx) {
            Some(pin) => pin,
            None if (f64::from(pinned.top)..bottom).contains(&drag.to.1) => pins.len().saturating_sub(1),
            None => return Outcome::Nothing,
        };
        let (Some(from), false) = (place(drag.pin), to == drag.pin) else {
            return Outcome::Nothing;
        };
        let before = if to > drag.pin { to + 1 } else { to };
        let target = match place(before) {
            Some((group, tile)) => Target::Before(group, tile),
            None => Target::End(ctx.store.groups.len().saturating_sub(1)),
        };
        let mut store = ctx.store.clone();
        move_tile(&mut store.groups, from, target);
        Outcome::Save(store)
    }
}

#[cfg(test)]
mod tests {
    use wlwm_config::ProgramList;
    use wlwm_theme::{Mode, Skin};

    use super::*;
    use crate::{
        catalog::Catalog,
        i18n::Texts,
        images::Images,
        store::{Group, Store},
        system::System,
        testing::catalog,
        view::User,
    };

    const SIZE: (i32, i32) = (640, 724);

    struct Fixture {
        skin: Skin,
        texts: Texts,
        catalog: Catalog,
        store: Store,
        images: Images,
        user: User,
        recent: Vec<Recent>,
        system: System,
        programs: ProgramList,
        show_recent: bool,
    }

    impl Fixture {
        /// Veintiséis aplicaciones, todas ancladas: son dos páginas.
        fn new() -> Self {
            let files: Vec<(String, String)> = ('a'..='z')
                .map(|c| (format!("{c}.desktop"), format!("Name={c}pp\nExec={c}")))
                .collect();
            let files: Vec<_> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let mut store = Store::default();
            for (app, _) in &files {
                if *app == "e.desktop" {
                    store.groups.push(Group::default());
                }
                store.pin_to_start(app);
            }
            let recent = |name: &str| Recent {
                path: name.into(),
                icon: String::new(),
                used: 0,
            };
            Self {
                skin: Skin::load("win11", Mode::Dark, &[]).unwrap(),
                texts: Texts::new("es", ""),
                catalog: catalog(&files),
                store,
                images: Images::default(),
                user: User::default(),
                system: System::default(),
                programs: ProgramList::All,
                show_recent: true,
                recent: vec![recent("/1"), recent("/2"), recent("/3")],
            }
        }

        fn ctx(&mut self) -> Ctx<'_> {
            Ctx {
                skin: &self.skin,
                texts: &self.texts,
                catalog: &self.catalog,
                store: &self.store,
                images: &mut self.images,
                user: &self.user,
                system: &self.system,
                recent: &self.recent,
                programs: self.programs,
                show_recent: self.show_recent,
                now: 0,
                pointer: None,
            }
        }
    }

    fn grid(fixture: &Fixture) -> Grid {
        Grid::new(fixture.skin.start_menu.options.clone().try_into().unwrap())
    }

    fn scene(menu: &mut Grid, size: (i32, i32), fixture: &mut Fixture) -> wlwm_ui::Scene<Msg> {
        let mut fonts = Fonts::new(&fixture.skin.fonts);
        let node = menu.view(size, &mut fixture.ctx(), &mut fonts);
        wlwm_ui::Scene::new(node, (size.0 as f32, size.1 as f32), &mut fonts, None)
    }

    fn app(letter: char) -> Outcome {
        Outcome::Do(launch(&format!("{letter}.desktop")))
    }

    fn file(path: &str) -> Outcome {
        Outcome::Do(Msg::OpenFile(path.into()))
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        let ctx = fixture.ctx();
        let mut press = |keys: &[Key]| {
            let outcomes = keys.iter().map(|key| {
                let outcome = menu.key(*key, SIZE, &ctx);
                if let Outcome::Do(Msg::Start(msg)) = &outcome {
                    menu.handle(*msg, SIZE, &ctx);
                }
                outcome
            });
            outcomes.last().unwrap()
        };
        use Key::{Down, End, Enter, Escape, Home, Left, PageDown, Right, Tab, Up};
        assert_eq!(press(&[Enter]), Outcome::Nothing);
        assert_eq!(press(&[Down, Enter]), app('a'));
        assert_eq!(press(&[Right, Down, Enter]), app('h'));
        assert_eq!(press(&[PageDown, Right, Enter]), app('z'));
        assert_eq!(press(&[Key::PageUp, End, Enter]), app('x'));
        assert_eq!(press(&[Home, Enter]), app('a'));
        // Botón de todo lo recomendado, lo recomendado y el pie.
        assert_eq!(
            press(&[Tab, Enter]),
            Outcome::Do(Msg::Start(StartMsg::Recommended))
        );
        assert_eq!(press(&[Down, Down, Enter]), file("/3"));
        assert_eq!(press(&[Up, Right, Enter]), file("/2"));
        assert_eq!(press(&[Escape, Down, Tab, Tab, Right, Enter]), file("/2"));
        assert_eq!(press(&[Tab, Enter]), Outcome::Do(Msg::UserMenu));
        assert_eq!(press(&[Right, Enter]), Outcome::Do(Msg::PowerMenu));
        // Todas las aplicaciones.
        assert_eq!(press(&[Tab, Enter]), Outcome::Do(Msg::Start(StartMsg::AllApps)));
        assert_eq!(press(&[Down, Down, Enter]), app('b'));
        assert_eq!(press(&[End, Enter]), app('z'));
        assert_eq!(press(&[Home, Up, Enter]), Outcome::Do(Msg::Start(StartMsg::Home)));
        assert_eq!(press(&[Down, Left, Escape]), Outcome::Close);
    }

    #[test]
    fn without_recent_items_there_are_only_pins() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        let rows = menu.shape(SIZE, &fixture.ctx()).rows;
        fixture.show_recent = false;
        let ctx = fixture.ctx();
        assert!(menu.shape(SIZE, &ctx).rows > rows);
        assert!(suggestions(&ctx).is_empty());
        // Con Tab se pasa de los anclados al pie.
        let recommended = Outcome::Do(Msg::Start(StartMsg::Recommended));
        for _ in 0..6 {
            menu.key(Key::Tab, SIZE, &ctx);
            assert_ne!(menu.key(Key::Enter, SIZE, &ctx), recommended);
        }
    }

    #[test]
    fn lists_scroll_to_what_is_chosen() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        let ctx = fixture.ctx();
        menu.handle(StartMsg::AllApps, SIZE, &ctx);
        menu.key(Key::Down, SIZE, &ctx);
        menu.key(Key::End, SIZE, &ctx);
        // 52 filas de 40 en 519.
        assert_eq!(menu.offset, 52.0 * 40.0 - 519.0);
        menu.handle(StartMsg::Letter('C'), SIZE, &ctx);
        assert_eq!(menu.offset, 4.0 * 40.0);
        assert_eq!(
            scene(&mut menu, SIZE, &mut fixture).at((200.0, 200.0)),
            Some(&launch("c.desktop"))
        );
    }

    #[test]
    fn categories_open_in_place() {
        let mut fixture = Fixture::new();
        fixture.programs = ProgramList::Categories;
        fixture.catalog = catalog(&[
            ("a.desktop", "Name=app\nExec=a\nCategories=Game;"),
            ("b.desktop", "Name=bpp\nExec=b\nCategories=Office;"),
        ]);
        let mut menu = grid(&fixture);
        let ctx = fixture.ctx();
        menu.handle(StartMsg::AllApps, SIZE, &ctx);
        menu.key(Key::Down, SIZE, &ctx);
        let games = StartMsg::Category(Category::Games);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), Outcome::Do(Msg::Start(games)));
        menu.handle(games, SIZE, &ctx);
        menu.key(Key::Down, SIZE, &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), app('a'));
        // Al volver a entrar están plegadas.
        menu.handle(StartMsg::Home, SIZE, &ctx);
        menu.handle(StartMsg::AllApps, SIZE, &ctx);
        assert_eq!(all_apps(&ctx, &menu.open).len(), 2);
    }

    #[test]
    fn typing_searches() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        let ctx = fixture.ctx();
        menu.insert("kp", &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), app('k'));
        assert_eq!(menu.key(Key::Escape, SIZE, &ctx), Outcome::Nothing);
        assert!(!menu.finder.active());
    }

    #[test]
    fn pins_can_be_moved() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        let at = |column: f64, row: f64| (80.0 + 96.0 * column, 170.0 + 84.0 * row);
        let ctx = fixture.ctx();
        let mut order = |from, to| {
            assert!(menu.drag(from, to, SIZE, &ctx));
            match menu.finish_drag(SIZE, &ctx) {
                Outcome::Save(store) => {
                    let tiles = store.groups.iter().flat_map(|group| &group.tiles);
                    tiles.map(|tile| &tile.app[..1]).take(8).collect::<String>()
                }
                _ => String::new(),
            }
        };
        assert_eq!(order(at(0.0, 0.0), at(2.0, 0.0)), "bcadefgh");
        assert_eq!(order(at(5.0, 0.0), at(1.0, 0.0)), "afbcdegh");
        // De un grupo a otro, que acá no se ven.
        assert_eq!(order(at(0.0, 0.0), at(3.0, 0.0)), "bcdaefgh");
        assert_eq!(order(at(1.0, 0.0), at(1.0, 0.2)), "");
        assert_eq!(order(at(1.0, 0.0), (300.0, 700.0)), "");
        assert!(!menu.drag((300.0, 600.0), at(0.0, 0.0), SIZE, &ctx));
    }

    #[test]
    fn a_short_screen_loses_rows() {
        let mut fixture = Fixture::new();
        let mut menu = grid(&fixture);
        assert_eq!(menu.size(None, (1920, 1000)), (640, 724));
        let size = menu.size(Some((900, 900)), (1254, 694));
        assert_eq!(size, (640, 640));
        // Una fila menos: lo recomendado sube con ella.
        let scene = scene(&mut menu, size, &mut fixture);
        assert_eq!(scene.at((80.0, 380.0)), Some(&launch("m.desktop")));
        assert_eq!(scene.at((200.0, 487.0)), Some(&Msg::OpenFile("/1".into())));
        assert_eq!(scene.at((568.0, 608.0)), Some(&Msg::PowerMenu));
        for size in [(1, 1), (200, 150), (640, 300)] {
            menu.key(Key::Down, size, &fixture.ctx());
            self::scene(&mut menu, size, &mut fixture);
        }
    }
}
