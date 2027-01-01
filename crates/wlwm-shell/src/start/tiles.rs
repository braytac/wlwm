//! Diseño `tiles`: riel, lista alfabética y mosaicos, como Windows 10.

use std::cmp::Ordering;

use serde::Deserialize;
use toml::Table;
use wlwm_ui::{Align, Fonts, Label, Node, Rect, Style};

use super::{
    Key, Outcome, StartMenuLayout, StartMsg, Traits,
    common::{
        FOLDER, INDENT, Row, Target, category_row, chevron, launch, move_tile, neighbor, outline, rows,
        scrollbar, sized, toggle, view_letters,
    },
    finder::Finder,
};
use crate::{
    catalog::Category,
    field::Field,
    images::Symbol,
    store::TileSize,
    view::{CONTROL_PANEL, Ctx, Msg, area, editable, fill, text},
};

pub const NAME: &str = "tiles";

/// Un grupo mide seis mosaicos pequeños de ancho.
const COLUMNS: usize = 6;
/// Alto del cuadro de búsqueda.
const SEARCH_BOX: f32 = 40.0;
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    width: i32,
    height: i32,
    rail_width: i32,
    rail_open_width: i32,
    list_width: i32,
    list_top: i32,
    row_height: i32,
    icon_size: i32,
    tile: TileMetrics,
    tiles_left: i32,
    tiles_top: i32,
    group_header: i32,
    group_gap: i32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct TileMetrics {
    small: i32,
    medium: i32,
    wide: i32,
    gap: i32,
}

pub fn build(options: &Table) -> Result<Box<dyn StartMenuLayout>, toml::de::Error> {
    let options: Options = options.clone().try_into()?;
    let tile = options.tile;
    let sizes = [
        options.width,
        options.height,
        options.rail_width,
        options.rail_open_width,
        options.list_width,
        options.list_top,
        options.row_height,
        options.icon_size,
        options.tiles_left,
        options.tiles_top,
        options.group_header,
        options.group_gap,
        tile.small,
        tile.medium,
        tile.wide,
        tile.gap,
    ];
    if sizes.iter().any(|size| !(0..=4096).contains(size)) || options.row_height < 8 || tile.small < 8 {
        return Err(serde::de::Error::custom("hay una medida fuera de rango"));
    }
    Ok(Box::new(Tiles::new(options)))
}

/// Qué está elegido con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    None,
    Row(usize),
    Tile(usize),
    Rail(usize),
}

/// Un mosaico en su lugar, medido desde el comienzo de los mosaicos.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    group: usize,
    tile: usize,
    rect: Rect,
}

struct Drag {
    group: usize,
    tile: usize,
    from: (f64, f64),
    to: (f64, f64),
}

struct Tiles {
    options: Options,
    finder: Finder,
    focus: Focus,
    letters: bool,
    /// Categorías desplegadas.
    open: Vec<Category>,
    rail_open: bool,
    list_offset: f32,
    tiles_offset: f32,
    renaming: Option<(usize, Field)>,
    drag: Option<Drag>,
}

impl Tiles {
    fn new(options: Options) -> Self {
        Self {
            options,
            finder: Finder::default(),
            focus: Focus::None,
            letters: false,
            open: Vec::new(),
            rail_open: false,
            list_offset: 0.0,
            tiles_offset: 0.0,
            renaming: None,
            drag: None,
        }
    }

    fn searching(&self) -> bool {
        self.finder.active()
    }

    /// Ancho de un grupo de mosaicos.
    fn group_width(&self) -> i32 {
        let tile = self.options.tile;
        COLUMNS as i32 * (tile.small + tile.gap) - tile.gap
    }

    fn list_height(&self, height: i32) -> f32 {
        (height - self.options.list_top).max(0) as f32
    }

    /// Lleva los dos desplazamientos a un lugar posible.
    fn clamp(&mut self, (width, height): (i32, i32), ctx: &Ctx) {
        let row = self.options.row_height as f32;
        let rows = rows(ctx, &self.open).len() as f32 * row;
        let most = (rows - self.list_height(height)).max(0.0);
        self.list_offset = self.list_offset.clamp(0.0, most);
        let (_, _, tiles) = self.place(width, ctx);
        self.tiles_offset = self.tiles_offset.clamp(0.0, (tiles - height as f32).max(0.0));
    }

    /// Ubica los mosaicos y los encabezados. Devuelve también el alto que ocupan.
    fn place(&self, width: i32, ctx: &Ctx) -> (Vec<Placed>, Vec<Rect>, f32) {
        let options = &self.options;
        let pitch = self.group_width() + options.group_gap;
        let columns = ((width - options.tiles_left) / pitch.max(1)).max(1) as usize;
        let mut bottoms = vec![options.tiles_top; columns];
        let (mut tiles, mut headers) = (Vec::new(), Vec::new());
        let cell = options.tile.small + options.tile.gap;
        for (group, content) in ctx.store.groups.iter().enumerate() {
            // Va en la columna más corta, y entre iguales en la primera.
            let column = (0..columns).min_by_key(|column| bottoms[*column]).unwrap_or(0);
            let (x, y) = (column as i32 * pitch, bottoms[column]);
            // Los de programas que ya no están conservan su lugar por si vuelven, como al actualizar.
            let installed = |index: &usize| ctx.catalog.apps.get(&content.tiles[*index].app).is_some();
            let shown: Vec<usize> = (0..content.tiles.len()).filter(installed).collect();
            if shown.is_empty() {
                // Sin nada que mostrar no ocupa lugar; el ancho 0 lo deja fuera del dibujo y del arrastre.
                headers.push(Rect::new(x as f32, y as f32, 0.0, 0.0));
                continue;
            }
            headers.push(Rect::new(
                x as f32,
                y as f32,
                self.group_width() as f32,
                options.group_header as f32,
            ));
            let top = y + options.group_header;
            let sizes: Vec<_> = shown.iter().map(|index| content.tiles[*index].size).collect();
            let mut rows = 0;
            for ((tile, size), (left, row)) in shown.into_iter().zip(&sizes).zip(pack(&sizes)) {
                let (width, height) = self.tile_size(*size);
                let rect = Rect::new(
                    (x + left as i32 * cell) as f32,
                    (top + row as i32 * cell) as f32,
                    width as f32,
                    height as f32,
                );
                tiles.push(Placed { group, tile, rect });
                rows = rows.max(row + span(*size).1);
            }
            bottoms[column] = top + (rows as i32 * cell - options.tile.gap).max(0);
        }
        let bottom = bottoms.into_iter().max().unwrap_or(0) + options.group_gap;
        (tiles, headers, bottom as f32)
    }

    fn tile_size(&self, size: TileSize) -> (i32, i32) {
        let tile = self.options.tile;
        match size {
            TileSize::Small => (tile.small, tile.small),
            TileSize::Medium => (tile.medium, tile.medium),
            TileSize::Wide => (tile.wide, tile.medium),
        }
    }

    fn view_list(&self, height: i32, ctx: &mut Ctx) -> Node<Msg> {
        let options = &self.options;
        let colors = ctx.skin.colors;
        let (width, row_height) = (options.list_width as f32, options.row_height as f32);
        let catalog = ctx.catalog;
        let rows = rows(ctx, &self.open);
        let view = self.list_height(height);
        let first = (self.list_offset / row_height).floor() as usize;
        let count = (view / row_height).ceil() as usize + 1;
        let label = |content: &str| Label::new(content, colors.panel_text);
        // Las letras van centradas sobre la columna de íconos.
        let size = options.icon_size as f32;
        let letter_label = |letter: char| label(&letter.to_string()).align(Align::Center);
        let mut children = Vec::new();
        for (index, row) in rows.iter().enumerate().skip(first).take(count) {
            let node = match row {
                Row::Recent => area(
                    width,
                    row_height,
                    vec![(
                        (16.0, 0.0),
                        text(label(&ctx.texts.start.recent), width - 16.0, row_height),
                    )],
                ),
                Row::Letter(letter) => area(
                    width,
                    row_height,
                    vec![((16.0, 2.0), text(letter_label(*letter), size, row_height))],
                )
                .hover(fill(colors.row_hover))
                .on(Msg::Start(StartMsg::Letters)),
                Row::App(id) | Row::Inside(id) => {
                    let name = catalog.apps.get(id).map_or("", |entry| entry.name.as_str());
                    let icon = ctx.app_icon(Some(id), options.icon_size);
                    let left = if matches!(row, Row::Inside(_)) {
                        16.0 + INDENT
                    } else {
                        16.0
                    };
                    let name_left = left + size + 8.0;
                    area(
                        width,
                        row_height,
                        vec![
                            ((left, (row_height - size) / 2.0), icon),
                            (
                                (name_left, 0.0),
                                text(label(name), width - name_left - 4.0, row_height),
                            ),
                        ],
                    )
                    .hover(fill(colors.row_hover))
                    .on(launch(id))
                }
                Row::Category(category, open) => {
                    let icon = ctx.named_icon(FOLDER, options.icon_size);
                    let arrow = ctx.symbol(chevron(*open), 12, colors.panel_text_secondary);
                    let name = label(ctx.texts.category(*category));
                    let name_left = 24.0 + size;
                    let parts = vec![
                        ((16.0, (row_height - size) / 2.0), icon),
                        ((name_left, 0.0), text(name, width - name_left - 28.0, row_height)),
                        ((width - 24.0, (row_height - 12.0) / 2.0), arrow),
                    ];
                    area(width, row_height, parts)
                        .hover(fill(colors.row_hover))
                        .on(Msg::Start(StartMsg::Category(*category)))
                }
            };
            let node = if self.focus == Focus::Row(index) {
                node.style(outline(colors.panel_text))
            } else {
                node
            };
            children.push(((0.0, index as f32 * row_height), node));
        }
        let total = rows.len() as f32 * row_height;
        let list = area(width, total, children);
        let mut layers = vec![(
            (0.0, 0.0),
            sized(Node::scroll(list, self.list_offset), width, view),
        )];
        layers.extend(scrollbar(
            self.list_offset,
            view,
            total,
            (self.options.rail_width as f32, width),
            ctx,
        ));
        area(width, view, layers)
    }

    fn view_tiles(&self, (width, height): (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let store = ctx.store;
        let (tiles, headers, total) = self.place(width, ctx);
        let pointer = ctx.pointer.map(|(x, y)| {
            let left = f64::from(self.options.tiles_left);
            (x - left, y + f64::from(self.tiles_offset))
        });
        let mut children = Vec::new();
        for (index, (group, rect)) in store.groups.iter().zip(headers).enumerate() {
            if rect.width == 0.0 {
                continue;
            }
            let header = match &self.renaming {
                Some((renamed, field)) if *renamed == index => area(
                    rect.width,
                    28.0,
                    vec![(
                        (6.0, 0.0),
                        editable(field, colors.panel_text, 12, rect.width - 12.0, 28.0, fonts),
                    )],
                )
                .style(outline(colors.accent)),
                _ => {
                    // Sin nombre, la invitación a ponerlo aparece solo con el puntero encima.
                    let hovered = pointer.is_some_and(|(x, y)| {
                        (rect.x..rect.x + rect.width).contains(&(x as f32))
                            && (rect.y..rect.y + 28.0).contains(&(y as f32))
                    });
                    let (name, color) = match group.name.as_str() {
                        "" if hovered => (ctx.texts.start.group_name.as_str(), colors.panel_text_secondary),
                        name => (name, colors.panel_text),
                    };
                    let label = Label::new(name, color);
                    area(
                        rect.width,
                        28.0,
                        vec![((0.0, 6.0), text(label, rect.width, 28.0))],
                    )
                    .hover(fill(colors.row_hover))
                    .on(Msg::Start(StartMsg::Rename(index)))
                }
            };
            children.push(((rect.x, rect.y), header));
        }
        let mut dragged = None;
        for (index, placed) in tiles.iter().enumerate() {
            let Some(tile) = store
                .groups
                .get(placed.group)
                .and_then(|g| g.tiles.get(placed.tile))
            else {
                continue;
            };
            let node = self.view_tile(&tile.app, tile.size, self.focus == Focus::Tile(index), ctx);
            let Rect { x, y, .. } = placed.rect;
            match &self.drag {
                Some(drag) if (drag.group, drag.tile) == (placed.group, placed.tile) => {
                    let (dx, dy) = (drag.to.0 - drag.from.0, drag.to.1 - drag.from.1);
                    dragged = Some(((x + dx as f32, y + dy as f32), node));
                }
                _ => children.push(((x, y), node)),
            }
        }
        children.extend(dragged);
        let view = (width - self.options.tiles_left) as f32;
        let content = area(view, total.max(height as f32), children);
        let mut layers = vec![(
            (0.0, 0.0),
            sized(Node::scroll(content, self.tiles_offset), view, height as f32),
        )];
        layers.extend(scrollbar(
            self.tiles_offset,
            height as f32,
            total,
            (self.options.tiles_left as f32, view),
            ctx,
        ));
        area(view, height as f32, layers)
    }

    fn view_tile(&self, app: &str, size: TileSize, focused: bool, ctx: &mut Ctx) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let (width, height) = self.tile_size(size);
        let icon_size = tile_icon(size);
        let place = (
            (width - icon_size) as f32 / 2.0,
            (height - icon_size) as f32 / 2.0,
        );
        let mut children = vec![(place, ctx.app_icon(Some(app), icon_size))];
        let (width, height) = (width as f32, height as f32);
        if size != TileSize::Small {
            let name = ctx.catalog.apps.get(app).map_or("", |entry| entry.name.as_str());
            let label = Label::new(name, colors.tile_text);
            children.push(((8.0, height - 22.0), text(label, width - 12.0, 18.0)));
        }
        let border = |width, color| Style::fill(colors.tile_background).border(width, color);
        let node = area(width, height, children)
            .hover(border(2.0, colors.tile_border_hover))
            .on(launch(app));
        if focused {
            node.style(border(2.0, colors.panel_text))
        } else {
            node.style(fill(colors.tile_background))
        }
    }

    fn view_rail(&self, height: i32, ctx: &mut Ctx) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let side = self.options.rail_width as f32;
        let width = if self.rail_open {
            self.options.rail_open_width as f32
        } else {
            side
        };
        let item = |symbol, label: &str, msg, focused, ctx: &mut Ctx| {
            let icon = ctx.symbol(symbol, 16, colors.panel_text);
            let mut children = vec![(((side - 16.0) / 2.0 + 1.0, (side - 16.0) / 2.0), icon)];
            if self.rail_open {
                let label = Label::new(label, colors.panel_text).size(14);
                children.push(((side, 0.0), text(label, width - side - 8.0, side)));
            }
            let node = area(width, side, children).hover(fill(colors.row_hover)).on(msg);
            if focused {
                node.style(outline(colors.panel_text))
            } else {
                node
            }
        };
        let texts = ctx.texts;
        let mut children = Vec::new();
        let items = rail_items(ctx);
        let focused = |index| self.focus == Focus::Rail(index);
        let top = item(
            Symbol::Menu,
            &texts.start.title,
            Msg::Start(StartMsg::Rail),
            focused(0),
            ctx,
        );
        children.push(((0.0, 4.0), top));
        let count = items.len();
        for (index, (symbol, label, msg)) in items.into_iter().enumerate() {
            let y = height as f32 - side * (count - index) as f32;
            let node = item(symbol, &label, msg, focused(index + 1), ctx);
            children.push(((0.0, y), node));
        }
        let rail = area(width, height as f32, children);
        if self.rail_open {
            rail.style(fill(colors.rail_background))
                .on(Msg::Start(StartMsg::Rail))
        } else {
            rail
        }
    }

    fn view_input(&self, width: f32, ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let symbol = ctx.symbol(Symbol::Search, 16, colors.panel_text);
        let input = editable(
            &self.finder.field,
            colors.panel_text,
            14,
            width - 56.0,
            SEARCH_BOX,
            fonts,
        );
        area(
            width,
            SEARCH_BOX,
            vec![((12.0, 12.0), symbol), ((40.0, 0.0), input)],
        )
        .style(Style::fill(colors.search_card).border(1.0, colors.accent))
    }

    /// Mueve la vista para que se vea lo elegido con el teclado.
    fn reveal(&mut self, size: (i32, i32), ctx: &Ctx) {
        let into_view = |offset: &mut f32, top: f32, bottom: f32, view: f32| {
            *offset = offset.min(top).max(bottom - view);
        };
        match self.focus {
            Focus::Row(index) => {
                let row = self.options.row_height as f32;
                let view = self.list_height(size.1);
                let top = index as f32 * row;
                into_view(&mut self.list_offset, top, top + row, view);
            }
            Focus::Tile(index) => {
                let (tiles, ..) = self.place(size.0, ctx);
                if let Some(Placed { rect, .. }) = tiles.get(index) {
                    let margin = self.options.group_header as f32;
                    let (top, bottom) = (rect.y - margin, rect.y + rect.height + 8.0);
                    into_view(&mut self.tiles_offset, top, bottom, size.1 as f32);
                }
            }
            _ => {}
        }
        self.clamp(size, ctx);
    }

    fn move_focus(&mut self, key: Key, size: (i32, i32), ctx: &Ctx) {
        let rows = rows(ctx, &self.open);
        let (tiles, ..) = self.place(size.0, ctx);
        let places: Vec<Rect> = tiles.iter().map(|placed| placed.rect).collect();
        let rail = rail_items(ctx).len() + 1;
        let is_choice = |index: &usize| rows.get(*index).is_some_and(|row| row.msg().is_some());
        let first_row = (0..rows.len()).find(is_choice).map_or(Focus::None, Focus::Row);
        let first_tile = if tiles.is_empty() {
            Focus::Rail(rail - 1)
        } else {
            Focus::Tile(0)
        };
        self.focus = match (self.focus, key) {
            (Focus::None, Key::Up) => Focus::Rail(rail - 1),
            (Focus::None, Key::Right | Key::Tab) => first_tile,
            (Focus::None, _) => first_row,

            (Focus::Row(at), Key::Down) => (at + 1..rows.len())
                .find(is_choice)
                .map_or(self.focus, Focus::Row),
            (Focus::Row(at), Key::Up) => (0..at).rev().find(is_choice).map_or(self.focus, Focus::Row),
            (Focus::Row(at), Key::PageDown) => {
                let to = (at + self.page(size.1)).min(rows.len() - 1);
                (0..=to).rev().find(is_choice).map_or(self.focus, Focus::Row)
            }
            (Focus::Row(at), Key::PageUp) => {
                let to = at.saturating_sub(self.page(size.1));
                (to..rows.len()).find(is_choice).map_or(self.focus, Focus::Row)
            }
            (Focus::Row(_), Key::Home) => first_row,
            (Focus::Row(_), Key::End) => (0..rows.len())
                .rev()
                .find(is_choice)
                .map_or(self.focus, Focus::Row),
            (Focus::Row(_), Key::Right | Key::Tab) => first_tile,
            (Focus::Row(_), Key::Left) => Focus::Rail(rail - 1),

            (Focus::Rail(at), Key::Up) => Focus::Rail(at.saturating_sub(1)),
            (Focus::Rail(at), Key::Down) => Focus::Rail((at + 1).min(rail - 1)),
            (Focus::Rail(_), Key::Right | Key::Tab) => first_row,

            (Focus::Tile(_), Key::Tab) => Focus::Rail(rail - 1),
            (Focus::Tile(at), Key::Left | Key::Right | Key::Up | Key::Down) => {
                match neighbor(&places, at, key) {
                    Some(next) => Focus::Tile(next),
                    None if key == Key::Left => first_row,
                    None => self.focus,
                }
            }
            (focus, _) => focus,
        };
        self.reveal(size, ctx);
    }

    /// Filas que entran en la lista.
    fn page(&self, height: i32) -> usize {
        (self.list_height(height) / self.options.row_height as f32) as usize
    }

    fn activate(&self, size: (i32, i32), ctx: &Ctx) -> Option<Msg> {
        match self.focus {
            Focus::None => None,
            Focus::Row(index) => rows(ctx, &self.open).get(index)?.msg(),
            Focus::Tile(index) => {
                let (tiles, ..) = self.place(size.0, ctx);
                let placed = tiles.get(index)?;
                let tile = ctx.store.groups.get(placed.group)?.tiles.get(placed.tile)?;
                Some(launch(&tile.app))
            }
            Focus::Rail(0) => Some(Msg::Start(StartMsg::Rail)),
            Focus::Rail(index) => rail_items(ctx).into_iter().nth(index - 1).map(|(.., msg)| msg),
        }
    }

    /// Punto del menú, medido desde el comienzo de los mosaicos.
    fn in_tiles(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            x - f64::from(self.options.tiles_left),
            y + f64::from(self.tiles_offset),
        )
    }
}

impl StartMenuLayout for Tiles {
    fn traits(&self) -> Traits {
        Traits {
            margin: 0,
            resizable: true,
            tile_sizes: true,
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
            ctx.app_icon(Some(id), self.options.icon_size);
        }
        ctx.named_icon(FOLDER, self.options.icon_size);
        let store = ctx.store;
        for tile in store.groups.iter().flat_map(|group| &group.tiles) {
            ctx.app_icon(Some(&tile.app), tile_icon(tile.size));
        }
    }

    fn selected(&self, size: (i32, i32), ctx: &Ctx) -> Option<Msg> {
        if self.searching() {
            return self.finder.selected();
        }
        self.activate(size, ctx)
    }

    fn size(&self, wanted: Option<(i32, i32)>, room: (i32, i32)) -> (i32, i32) {
        let options = &self.options;
        let (width, height) = wanted.unwrap_or((options.width, options.height));
        // El ancho va de a columnas de mosaicos enteras.
        let pitch = (self.group_width() + options.group_gap).max(1);
        let most = ((room.0 - options.tiles_left) / pitch).max(1);
        let columns = ((width - options.tiles_left + pitch / 2) / pitch).clamp(1, most);
        let least = (options.rail_width * 6).min(room.1);
        let width = options.tiles_left + columns * pitch;
        (
            width.min(room.0).max(1),
            height.clamp(least, room.1.max(least)).max(1),
        )
    }

    fn view(&mut self, size: (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        self.clamp(size, ctx);
        let (width, height) = size;
        let children = if self.searching() {
            let (width, height) = (width as f32, height as f32);
            vec![
                ((0.0, 0.0), self.finder.view((width, height - SEARCH_BOX), ctx)),
                ((0.0, height - SEARCH_BOX), self.view_input(width, ctx, fonts)),
            ]
        } else {
            let list = if self.letters {
                view_letters((self.options.list_width as f32, self.list_height(height)), ctx)
            } else {
                self.view_list(height, ctx)
            };
            vec![
                (
                    (self.options.rail_width as f32, self.options.list_top as f32),
                    list,
                ),
                (
                    (self.options.tiles_left as f32, 0.0),
                    self.view_tiles(size, ctx, fonts),
                ),
                // Desplegado, el riel tapa la lista.
                ((0.0, 0.0), self.view_rail(height, ctx)),
            ]
        };
        area(width as f32, height as f32, children)
            .style(fill(ctx.skin.colors.panel_background))
            .on(Msg::Nothing)
    }

    fn handle(&mut self, msg: StartMsg, size: (i32, i32), ctx: &Ctx) {
        self.renaming = None;
        match msg {
            StartMsg::Rail => self.rail_open = !self.rail_open,
            StartMsg::Letters => self.letters = !self.letters,
            StartMsg::Letter(letter) => {
                self.letters = false;
                let row = rows(ctx, &self.open)
                    .iter()
                    .position(|row| *row == Row::Letter(letter));
                if let Some(row) = row {
                    self.list_offset = row as f32 * self.options.row_height as f32;
                }
                self.clamp(size, ctx);
            }
            StartMsg::Rename(group) => {
                if let Some(content) = ctx.store.groups.get(group) {
                    let mut field = Field::default();
                    field.insert(&content.name);
                    self.renaming = Some((group, field));
                }
            }
            StartMsg::Category(category) => {
                toggle(&mut self.open, category);
                // Las filas de abajo se corrieron: lo elegido pasa a ser la categoría.
                if let (Focus::Row(_), Some(row)) =
                    (self.focus, category_row(&rows(ctx, &self.open), category))
                {
                    self.focus = Focus::Row(row);
                }
                self.clamp(size, ctx);
            }
            // De otros diseños.
            StartMsg::Search
            | StartMsg::Home
            | StartMsg::AllApps
            | StartMsg::Recommended
            | StartMsg::PinPage(_) => {}
        }
    }

    fn key(&mut self, key: Key, size: (i32, i32), ctx: &Ctx) -> Outcome {
        if let Some((group, field)) = &mut self.renaming {
            match key {
                Key::Enter | Key::Tab => {
                    let mut store = ctx.store.clone();
                    if let Some(group) = store.groups.get_mut(*group) {
                        group.name = field.text().trim().to_owned();
                    }
                    self.renaming = None;
                    return Outcome::Save(store);
                }
                Key::Escape => self.renaming = None,
                key => {
                    if let Some(edit) = key.edit() {
                        field.edit(edit);
                    }
                }
            }
            return Outcome::Nothing;
        }
        if self.searching() {
            let outcome = self.finder.key(key, ctx);
            if !self.searching() {
                self.open();
            }
            return outcome;
        }
        match key {
            Key::Escape if self.letters => self.letters = false,
            Key::Escape if self.rail_open => self.rail_open = false,
            Key::Escape => return Outcome::Close,
            Key::Enter => {
                return match self.activate(size, ctx) {
                    Some(msg) => Outcome::Do(msg),
                    None => Outcome::Nothing,
                };
            }
            Key::Backspace | Key::Delete => {}
            key => {
                self.letters = false;
                self.move_focus(key, size, ctx);
            }
        }
        Outcome::Nothing
    }

    fn insert(&mut self, text: &str, ctx: &Ctx) {
        if let Some((_, field)) = &mut self.renaming {
            field.insert(text);
            return;
        }
        self.finder.insert(text, ctx);
    }

    fn scroll(&mut self, at: (f64, f64), amount: f64, size: (i32, i32), ctx: &Ctx) {
        if self.searching() {
            return;
        }
        if at.0 < f64::from(self.options.tiles_left) {
            self.list_offset += amount as f32;
        } else {
            self.tiles_offset += amount as f32;
        }
        self.clamp(size, ctx);
    }

    fn drag(&mut self, from: (f64, f64), to: (f64, f64), size: (i32, i32), ctx: &Ctx) -> bool {
        if self.searching() || from.0 < f64::from(self.options.tiles_left) {
            return false;
        }
        let (from, to) = (self.in_tiles(from), self.in_tiles(to));
        if let Some(drag) = &mut self.drag {
            drag.to = to;
            return true;
        }
        let (tiles, ..) = self.place(size.0, ctx);
        let Some(placed) = tiles.iter().find(|placed| placed.rect.contains(from)) else {
            return false;
        };
        self.drag = Some(Drag {
            group: placed.group,
            tile: placed.tile,
            from,
            to,
        });
        true
    }

    fn finish_drag(&mut self, size: (i32, i32), ctx: &Ctx) -> Outcome {
        let Some(drag) = self.drag.take() else {
            return Outcome::Nothing;
        };
        let (tiles, headers, _) = self.place(size.0, ctx);
        let mut store = ctx.store.clone();
        let target = target(&tiles, &headers, (drag.group, drag.tile), drag.to);
        move_tile(&mut store.groups, (drag.group, drag.tile), target);
        Outcome::Save(store)
    }
}

fn tile_icon(size: TileSize) -> i32 {
    match size {
        TileSize::Small => 24,
        TileSize::Medium | TileSize::Wide => 36,
    }
}

/// Botones de abajo del riel, de arriba hacia abajo.
fn rail_items(ctx: &Ctx) -> Vec<(Symbol, String, Msg)> {
    let texts = &ctx.texts.start;
    let mut items = vec![(Symbol::User, ctx.user.name.clone(), Msg::UserMenu)];
    let folders = [
        (Symbol::Document, &texts.documents, &ctx.user.documents),
        (Symbol::Pictures, &texts.pictures, &ctx.user.pictures),
    ];
    for (symbol, label, folder) in folders {
        if let Some(folder) = folder {
            items.push((symbol, label.clone(), Msg::OpenFolder(folder.clone())));
        }
    }
    if let Some(entry) = ctx.catalog.apps.get(CONTROL_PANEL) {
        let open = Msg::Launch {
            app: CONTROL_PANEL.into(),
            action: None,
        };
        items.push((Symbol::Gear, entry.name.clone(), open));
    }
    items.push((Symbol::Power, texts.power.clone(), Msg::PowerMenu));
    items
}

/// Lugares que ocupa un mosaico, a lo ancho y a lo alto.
fn span(size: TileSize) -> (usize, usize) {
    match size {
        TileSize::Small => (1, 1),
        TileSize::Medium => (2, 2),
        TileSize::Wide => (4, 2),
    }
}

/// Columna y fila de cada mosaico: el primer hueco en el que entra. Los medianos y anchos van
/// alineados de a dos, y cuatro chicos seguidos ocupan el lugar de un mediano, como en Windows.
fn pack(sizes: &[TileSize]) -> Vec<(usize, usize)> {
    let mut used: Vec<[bool; COLUMNS]> = Vec::new();
    let mut places = Vec::with_capacity(sizes.len());
    for size in sizes {
        let (width, height) = span(*size);
        let free = |used: &[[bool; COLUMNS]], column: usize, row: usize| {
            (row..row + height).all(|y| {
                used.get(y)
                    .is_none_or(|line| !line[column..column + width].contains(&true))
            })
        };
        // Siempre hay lugar: abajo de todo está vacío.
        let inside: &[(usize, usize)] = match size {
            TileSize::Small => &[(0, 0), (1, 0), (0, 1), (1, 1)],
            TileSize::Medium | TileSize::Wide => &[(0, 0)],
        };
        let place = (0..)
            .step_by(2)
            .flat_map(|row| (0..=COLUMNS - width).step_by(2).map(move |column| (column, row)))
            .flat_map(|(column, row)| inside.iter().map(move |(x, y)| (column + x, row + y)))
            .find(|(column, row)| free(&used, *column, *row))
            .unwrap_or_default();
        let (column, row) = place;
        if used.len() < row + height {
            used.resize(row + height, [false; COLUMNS]);
        }
        for line in &mut used[row..row + height] {
            line[column..column + width].fill(true);
        }
        places.push(place);
    }
    places
}

/// Dónde cae lo que se suelta en `point`.
fn target(tiles: &[Placed], headers: &[Rect], dragged: (usize, usize), point: (f64, f64)) -> Target {
    let other = |placed: &&Placed| (placed.group, placed.tile) != dragged;
    if let Some(placed) = tiles
        .iter()
        .filter(other)
        .find(|placed| placed.rect.contains(point))
    {
        let middle = f64::from(placed.rect.x + placed.rect.width / 2.0);
        let after = usize::from(point.0 > middle);
        return Target::Before(placed.group, placed.tile + after);
    }
    // Sobre un hueco: el grupo de esa columna que empieza más abajo pero antes del punto.
    let bottom = |group: usize| {
        let edges = tiles.iter().filter(|placed| placed.group == group);
        edges
            .map(|placed| placed.rect.y + placed.rect.height)
            .fold(0.0, f32::max)
    };
    let group = headers
        .iter()
        .enumerate()
        .filter(|(_, rect)| {
            let inside = point.0 >= rect.x.into() && point.0 < (rect.x + rect.width).into();
            inside && point.1 >= rect.y.into()
        })
        .max_by(|a, b| a.1.y.partial_cmp(&b.1.y).unwrap_or(Ordering::Equal));
    match group {
        Some((index, _)) if point.1 < f64::from(bottom(index)) + 60.0 => Target::End(index),
        _ => Target::NewGroup,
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
        store::{Group, Store, Tile},
        system::System,
        testing::catalog,
        view::User,
    };

    const SIZE: (i32, i32) = (648, 640);

    struct Fixture {
        skin: Skin,
        texts: Texts,
        catalog: Catalog,
        store: Store,
        images: Images,
        user: User,
        system: System,
        programs: ProgramList,
        show_recent: bool,
    }

    impl Fixture {
        fn new() -> Self {
            let files: Vec<(String, String)> = ('a'..='z')
                .map(|c| (format!("{c}.desktop"), format!("Name={c}pp\nExec={c}")))
                .collect();
            let files: Vec<_> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let mut store = Store::default();
            for app in ["a.desktop", "b.desktop", "c.desktop"] {
                store.pin_to_start(app);
            }
            Self {
                skin: Skin::builtin(Mode::Dark),
                texts: Texts::new("es", ""),
                catalog: catalog(&files),
                store,
                images: Images::default(),
                user: User::default(),
                system: System::default(),
                programs: ProgramList::All,
                show_recent: true,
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
                recent: &[],
                programs: self.programs,
                show_recent: self.show_recent,
                now: 0,
                pointer: None,
            }
        }
    }

    fn tiles(fixture: &Fixture) -> Tiles {
        Tiles::new(fixture.skin.start_menu.options.clone().try_into().unwrap())
    }

    #[test]
    fn tiles_fill_the_first_gap() {
        use TileSize::{Medium, Small, Wide};
        assert_eq!(
            pack(&[Medium, Wide, Small, Small, Medium, Small, Small, Small]),
            [(0, 0), (2, 0), (0, 2), (1, 2), (2, 2), (0, 3), (1, 3), (4, 2)]
        );
        assert_eq!(pack(&[Wide, Wide, Medium]), [(0, 0), (0, 2), (4, 0)]);
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        let mut fixture = Fixture::new();
        let mut menu = tiles(&fixture);
        let ctx = fixture.ctx();
        let press = |menu: &mut Tiles, keys: &[Key]| {
            keys.iter().map(|key| menu.key(*key, SIZE, &ctx)).last().unwrap()
        };
        assert_eq!(
            press(&mut menu, &[Key::Down, Key::Down, Key::Enter]),
            Outcome::Do(launch("b.desktop"))
        );
        assert_eq!(
            press(&mut menu, &[Key::End, Key::Enter]),
            Outcome::Do(launch("z.desktop"))
        );
        assert!(menu.list_offset > 0.0, "la última fila quedó fuera de la vista");
        assert_eq!(
            press(&mut menu, &[Key::Tab, Key::Right, Key::Enter]),
            Outcome::Do(launch("b.desktop"))
        );
        assert_eq!(
            press(&mut menu, &[Key::Tab, Key::Enter]),
            Outcome::Do(Msg::PowerMenu)
        );
        assert_eq!(press(&mut menu, &[Key::Escape]), Outcome::Close);
    }

    #[test]
    fn categories_open_in_place() {
        let mut fixture = Fixture::new();
        fixture.programs = ProgramList::Categories;
        fixture.catalog = catalog(&[
            ("a.desktop", "Name=app\nExec=a\nCategories=Game;"),
            ("b.desktop", "Name=bpp\nExec=b\nCategories=Office;"),
        ]);
        let mut menu = tiles(&fixture);
        let ctx = fixture.ctx();
        let category = |category| Msg::Start(StartMsg::Category(category));
        menu.key(Key::Down, SIZE, &ctx);
        menu.key(Key::Down, SIZE, &ctx);
        assert_eq!(
            menu.key(Key::Enter, SIZE, &ctx),
            Outcome::Do(category(Category::Office))
        );
        menu.handle(StartMsg::Category(Category::Office), SIZE, &ctx);
        menu.handle(StartMsg::Category(Category::Games), SIZE, &ctx);
        assert_eq!(menu.focus, Focus::Row(0));
        menu.key(Key::Down, SIZE, &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), Outcome::Do(launch("a.desktop")));
        menu.key(Key::End, SIZE, &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), Outcome::Do(launch("b.desktop")));
    }

    #[test]
    fn typing_searches() {
        let mut fixture = Fixture::new();
        let mut menu = tiles(&fixture);
        let ctx = fixture.ctx();
        menu.insert(" ", &ctx);
        assert!(!menu.searching());
        menu.insert("KP", &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), Outcome::Do(launch("k.desktop")));
        menu.insert("zz", &ctx);
        assert_eq!(menu.key(Key::Enter, SIZE, &ctx), Outcome::Nothing);
        assert_eq!(menu.key(Key::Escape, SIZE, &ctx), Outcome::Nothing);
        assert!(!menu.searching());
    }

    #[test]
    fn tiles_can_be_moved_and_groups_named() {
        let mut fixture = Fixture::new();
        let mut menu = tiles(&fixture);
        // De izquierda a derecha: a, b, c.
        let at = |tile: f64| (324.0 + 104.0 * tile + 50.0, 100.0);
        let order = |outcome: &Outcome| match outcome {
            Outcome::Save(store) => store
                .groups
                .iter()
                .map(|group| group.tiles.iter().map(|tile| &tile.app[..1]).collect::<String>())
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let ctx = fixture.ctx();
        for (to, expected) in [
            ((at(2.0).0 + 20.0, 100.0), vec!["bca"]),
            ((at(1.0).0 - 20.0, 100.0), vec!["abc"]),
            ((at(0.0).0, 180.0), vec!["bca"]),
            ((at(0.0).0, 500.0), vec!["bc", "a"]),
        ] {
            assert!(menu.drag(at(0.0), to, SIZE, &ctx));
            assert_eq!(order(&menu.finish_drag(SIZE, &ctx)), expected, "{to:?}");
        }
        assert!(!menu.drag((100.0, 100.0), at(0.0), SIZE, &ctx));

        menu.handle(StartMsg::Rename(0), SIZE, &ctx);
        menu.insert("Trabajo ", &ctx);
        match menu.key(Key::Enter, SIZE, &ctx) {
            Outcome::Save(store) => assert_eq!(store.groups[0].name, "Trabajo"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn it_fits_the_screen_and_the_skin() {
        let fixture = Fixture::new();
        let menu = tiles(&fixture);
        assert_eq!(menu.size(None, (1920, 1040)), (648, 640));
        assert_eq!(menu.size(Some((900, 700)), (1920, 1040)), (972, 700));
        assert_eq!(menu.size(Some((99_999, -5)), (1920, 1040)), (1620, 288));
        assert_eq!(menu.size(None, (500, 200)), (500, 200));

        let mut broken = fixture.skin.start_menu.clone();
        broken.options.insert("row_height".into(), 0.into());
        assert!(super::super::layout(&broken).is_err());
        broken.layout = "no-existe".into();
        let Err(error) = super::super::layout(&broken) else {
            panic!("se aceptó un diseño que no existe");
        };
        assert!(error.contains("no-existe"), "{error}");
    }

    #[test]
    fn a_group_without_installed_apps_takes_no_room() {
        let mut fixture = Fixture::new();
        let gone = Group {
            name: "Vacío".into(),
            tiles: vec![Tile {
                app: "borrada.desktop".into(),
                size: TileSize::Medium,
            }],
        };
        fixture.store.groups.insert(0, gone);
        let mut menu = tiles(&fixture);
        let mut fonts = Fonts::new(&fixture.skin.fonts);
        let node = menu.view(SIZE, &mut fixture.ctx(), &mut fonts);
        let scene = wlwm_ui::Scene::new(node, (648.0, 640.0), &mut fonts, None);
        assert_eq!(scene.at((374.0, 100.0)), Some(&launch("a.desktop")));
    }

    #[test]
    fn removed_apps_do_not_break_the_tiles() {
        let mut fixture = Fixture::new();
        fixture.store.groups[0].tiles.insert(
            0,
            Tile {
                app: "borrada.desktop".into(),
                size: TileSize::Wide,
            },
        );
        let mut menu = tiles(&fixture);
        let mut fonts = Fonts::new(&fixture.skin.fonts);
        let node = menu.view(SIZE, &mut fixture.ctx(), &mut fonts);
        let scene = wlwm_ui::Scene::new(node, (648.0, 640.0), &mut fonts, None);
        assert_eq!(scene.at((374.0, 100.0)), Some(&launch("a.desktop")));
        assert_eq!(scene.at((80.0, 60.0)), Some(&launch("a.desktop")));
        assert_eq!(scene.at((24.0, 620.0)), Some(&Msg::PowerMenu));
    }
}
