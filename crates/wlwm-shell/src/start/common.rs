//! Lo que comparten los diseños del menú inicio.

use std::cmp::Ordering;

use wlwm_config::ProgramList;
use wlwm_ui::{Align, Label, Node, Rect, Style};

use super::{Key, StartMsg};
use crate::{
    catalog::{Catalog, Category},
    images::Symbol,
    search::plain,
    store::Group,
    view::{Ctx, Msg, area, fill, text},
};

/// Una aplicación deja de ser nueva a los siete días.
const RECENT: i64 = 7 * 24 * 60 * 60;
const MAX_RECENT: usize = 3;
/// Ícono de una categoría, el de las carpetas del tema.
pub const FOLDER: &str = "folder";
/// Cuánto se corren los programas de una categoría.
pub const INDENT: f32 = 16.0;

pub fn launch(app: &str) -> Msg {
    Msg::Launch {
        app: app.to_owned(),
        action: None,
    }
}

pub fn sized(node: Node<Msg>, width: f32, height: f32) -> Node<Msg> {
    use wlwm_ui::Length::Fixed;
    node.width(Fixed(width)).height(Fixed(height))
}

pub fn outline(color: wlwm_theme::Color) -> Style {
    Style::default().border(1.0, color)
}

/// Aplicaciones instaladas hace poco y cuándo, de la más nueva a la más vieja. Ninguna si no se
/// muestran los elementos recientes.
pub fn new_apps<'a>(ctx: &Ctx<'a>) -> Vec<(i64, &'a str)> {
    if !ctx.show_recent {
        return Vec::new();
    }
    let mut recent: Vec<(i64, &str)> = ctx
        .catalog
        .shown()
        .filter_map(|(id, _)| Some((*ctx.store.seen.get(id)?, id)))
        .filter(|(seen, _)| ctx.now.saturating_sub(*seen) < RECENT)
        .collect();
    recent.sort_by_key(|(seen, _)| std::cmp::Reverse(*seen));
    recent
}

/// Filas de la lista: las nuevas y después todas. `open` son las categorías desplegadas.
pub fn rows<'a>(ctx: &Ctx<'a>, open: &[Category]) -> Vec<Row<'a>> {
    let recent = new_apps(ctx);
    let mut rows = Vec::new();
    if !recent.is_empty() {
        rows.push(Row::Recent);
        rows.extend(recent.iter().take(MAX_RECENT).map(|(_, id)| Row::App(id)));
    }
    rows.extend(all_apps(ctx, open));
    rows
}

/// Las categorías que tienen algo, por orden alfabético, con sus programas.
pub fn categories<'a>(ctx: &Ctx<'a>) -> Vec<(Category, Vec<&'a str>)> {
    let mut found: Vec<(Category, Vec<&str>)> = Category::ALL
        .into_iter()
        .map(|category| {
            let apps = ctx.catalog.shown().filter(|(_, entry)| category.holds(entry));
            (category, apps.map(|(id, _)| id).collect())
        })
        .filter(|(_, apps): &(_, Vec<_>)| !apps.is_empty())
        .collect();
    // Lo que no tiene categoría va al final.
    found.sort_by_cached_key(|(category, _)| {
        (*category == Category::Other, plain(ctx.texts.category(*category)))
    });
    found
}

/// Las categorías, y debajo de las desplegadas sus programas.
pub fn category_rows<'a>(ctx: &Ctx<'a>, open: &[Category]) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    for (category, apps) in categories(ctx) {
        let shown = open.contains(&category);
        rows.push(Row::Category(category, shown));
        if shown {
            rows.extend(apps.into_iter().map(Row::Inside));
        }
    }
    rows
}

/// Despliega o pliega `category`.
pub fn toggle(open: &mut Vec<Category>, category: Category) {
    if open.contains(&category) {
        open.retain(|other| *other != category);
    } else {
        open.push(category);
    }
}

/// Dónde quedó la fila de `category`.
pub fn category_row(rows: &[Row], category: Category) -> Option<usize> {
    let wanted = |row: &Row| matches!(row, Row::Category(other, _) if *other == category);
    rows.iter().position(wanted)
}

/// La flecha de una categoría: hacia abajo si se puede desplegar.
pub fn chevron(open: bool) -> Symbol {
    if open {
        Symbol::ChevronUp
    } else {
        Symbol::ChevronDown
    }
}

/// Todas las aplicaciones, por categoría o por letra.
pub fn all_apps<'a>(ctx: &Ctx<'a>, open: &[Category]) -> Vec<Row<'a>> {
    if ctx.programs == ProgramList::Categories {
        return category_rows(ctx, open);
    }
    let mut rows = Vec::new();
    let mut last = None;
    for (id, entry) in ctx.catalog.shown() {
        let letter = Catalog::letter(&entry.name);
        if last != Some(letter) {
            rows.push(Row::Letter(letter));
            last = Some(letter);
        }
        rows.push(Row::App(id));
    }
    rows
}

/// Marca fina de por dónde va la vista, que empieza en `left`. No aparece si entra todo ni
/// si el puntero está en otro lado.
pub fn scrollbar(
    offset: f32,
    view: f32,
    total: f32,
    (left, width): (f32, f32),
    ctx: &Ctx,
) -> Option<((f32, f32), Node<Msg>)> {
    let here = |(x, _): (f64, f64)| (left..left + width).contains(&(x as f32));
    if total <= view || view <= 0.0 || !ctx.pointer.is_some_and(here) {
        return None;
    }
    let length = (view * view / total).max(24.0);
    let y = offset / (total - view) * (view - length);
    let bar = Node::space(2.0, length).style(fill(ctx.skin.colors.panel_text_secondary));
    Some(((width - 3.0, y), bar))
}

/// El abecedario, para saltar a una letra de la lista.
pub fn view_letters((width, height): (f32, f32), ctx: &Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let present: Vec<char> = ctx
        .catalog
        .shown()
        .map(|(_, entry)| Catalog::letter(&entry.name))
        .collect();
    let mut letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
    // Otros alfabetos también tienen su letra.
    letters.extend(&present);
    letters.sort_unstable();
    letters.dedup();
    let (cell, columns) = (48.0, 4);
    let rows = letters.len().div_ceil(columns) as f32;
    let left = (width - cell * columns as f32) / 2.0;
    let top = ((height - rows * cell) / 2.0).max(0.0);
    let children = letters
        .iter()
        .enumerate()
        .map(|(index, letter)| {
            let there = present.contains(letter);
            let color = if there {
                colors.panel_text
            } else {
                colors.menu_text_disabled
            };
            let label = Label::new(letter.to_string(), color)
                .align(Align::Center)
                .size(16);
            let mut node = area(cell, cell, vec![((0.0, 0.0), text(label, cell, cell))]);
            if there {
                node = node
                    .hover(fill(colors.row_hover).radius(ctx.skin.radius.control))
                    .on(Msg::Start(StartMsg::Letter(*letter)));
            }
            let (column, row) = ((index % columns) as f32, (index / columns) as f32);
            ((left + column * cell, top + row * cell), node)
        })
        .collect();
    area(width, height, children).on(Msg::Start(StartMsg::Letters))
}

/// El más cercano a `at` en la dirección de `key`.
pub fn neighbor(places: &[Rect], at: usize, key: Key) -> Option<usize> {
    let center = |rect: Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let from = center(*places.get(at)?);
    let distance = |place: &Rect| {
        let to = center(*place);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (along, across) = match key {
            Key::Left => (-dx, dy),
            Key::Right => (dx, dy),
            Key::Up => (-dy, dx),
            _ => (dy, dx),
        };
        // Lo que está de costado cuenta como más lejos.
        (along > 1.0).then_some(along + across.abs() * 2.0)
    };
    places
        .iter()
        .enumerate()
        .filter_map(|(index, place)| Some((distance(place)?, index)))
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal))
        .map(|(_, index)| index)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Row<'a> {
    Recent,
    Letter(char),
    App(&'a str),
    /// Una categoría, y si está desplegada.
    Category(Category, bool),
    /// Un programa de la categoría de arriba.
    Inside(&'a str),
}

impl Row<'_> {
    /// Lo que hace al elegirla con el teclado. Las que no hacen nada se saltean.
    pub fn msg(&self) -> Option<Msg> {
        match self {
            Self::App(id) | Self::Inside(id) => Some(launch(id)),
            Self::Category(category, _) => Some(Msg::Start(StartMsg::Category(*category))),
            Self::Recent | Self::Letter(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Antes del mosaico `.1` del grupo `.0`.
    Before(usize, usize),
    /// Al final de un grupo.
    End(usize),
    NewGroup,
}

pub fn move_tile(groups: &mut Vec<Group>, (group, tile): (usize, usize), target: Target) {
    let Some(tiles) = groups.get_mut(group).map(|group| &mut group.tiles) else {
        return;
    };
    if tile >= tiles.len() {
        return;
    }
    let moved = tiles.remove(tile);
    match target {
        Target::Before(to, index) => {
            // Al sacarlo, los siguientes de su grupo se corrieron un lugar.
            let index = if to == group && index > tile {
                index - 1
            } else {
                index
            };
            if let Some(group) = groups.get_mut(to) {
                group.tiles.insert(index.min(group.tiles.len()), moved);
            }
        }
        Target::End(to) => {
            if let Some(group) = groups.get_mut(to) {
                group.tiles.push(moved);
            }
        }
        Target::NewGroup => groups.push(Group {
            name: String::new(),
            tiles: vec![moved],
        }),
    }
    groups.retain(|group| !group.tiles.is_empty());
}
