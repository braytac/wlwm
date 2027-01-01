//! Diseño `two-column`: programas a la izquierda y lugares del equipo a la derecha, como en
//! Windows XP, Vista y 7.

use serde::Deserialize;
use toml::Table;
use wlwm_config::ProgramList;
use wlwm_system::power::Power;
use wlwm_ui::{Align, Fonts, Label, Node, Rect, Style};

use super::{
    Key, Outcome, StartMenuLayout, StartMsg, Traits,
    common::{FOLDER, INDENT, Row, category_row, category_rows, launch, neighbor, sized, toggle},
    finder::Finder,
};
use crate::{
    catalog::Category,
    images::Symbol,
    view::{CONTROL_PANEL, Ctx, Msg, area, editable, fill, text},
};

pub const NAME: &str = "two-column";

/// Entre el borde de una fila, su ícono y su texto.
const MARGIN: f32 = 6.0;
/// Alto de la línea que separa partes de una columna.
const LINE: f32 = 9.0;
const SYMBOL: i32 = 16;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    width: i32,
    height: i32,
    /// Marco alrededor de las columnas.
    border: i32,
    /// Franja de arriba con el usuario. Cero: su imagen va sobre la columna derecha.
    header_height: i32,
    /// Lado de la imagen del usuario.
    picture: i32,
    footer_height: i32,
    /// El campo de búsqueda está siempre en el pie. Si no, aparece al escribir.
    search_field: bool,
    left: Column,
    right: Column,
    /// Lista de todos los programas y de resultados.
    list: Rows,
    /// Alto de «Todos los programas».
    all_height: i32,
    /// Las categorías se abren en menús desplegables, por fuera de este.
    #[serde(default)]
    cascade: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    /// Ancho. Cero: lo que sobra.
    width: i32,
    top: i32,
    row_height: i32,
    /// Cero: sin íconos.
    icon_size: i32,
    text_size: u16,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rows {
    row_height: i32,
    icon_size: i32,
}

pub fn build(options: &Table) -> Result<Box<dyn StartMenuLayout>, toml::de::Error> {
    let options: Options = options.clone().try_into()?;
    let (left, right) = (options.left, options.right);
    let sizes = [
        options.border,
        options.header_height,
        options.picture,
        options.footer_height,
        left.top,
        right.top,
        right.width,
        right.icon_size,
    ];
    // Se divide por estas, o sin ellas no se ve nada.
    let positive = [
        options.width,
        options.height,
        options.all_height,
        options.list.row_height,
        options.list.icon_size,
        left.width,
        left.row_height,
        left.icon_size,
        left.text_size.into(),
        right.row_height,
        right.text_size.into(),
    ];
    let valid = sizes.iter().all(|size| (0..=4096).contains(size))
        && positive.iter().all(|size| (8..=4096).contains(size))
        && options.width - left.width - 2 * options.border >= 64;
    if !valid {
        return Err(serde::de::Error::custom("hay una medida fuera de rango"));
    }
    Ok(Box::new(Columns::new(options)))
}

/// Lo que se puede elegir con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// Un anclado o uno de los más usados.
    App(usize),
    /// Fila de la lista de todos los programas.
    Row(usize),
    /// «Todos los programas», o «Atrás».
    Switch,
    /// Un lugar de la columna derecha.
    Place(usize),
    /// Botones del pie.
    Button(usize),
}

impl Spot {
    /// Tab va de una zona a la siguiente.
    fn zone(self) -> u8 {
        match self {
            Self::App(_) | Self::Row(_) => 0,
            Self::Switch => 1,
            Self::Place(_) => 2,
            Self::Button(_) => 3,
        }
    }
}

/// Fila de la columna derecha.
struct Place {
    icon: String,
    label: String,
    msg: Msg,
    bold: bool,
    separated: bool,
}

struct Button {
    /// Sin texto es solo la flecha.
    label: Option<String>,
    symbol: Symbol,
    msg: Msg,
}

/// Dónde quedó cada parte.
#[derive(Debug, Clone, Copy)]
struct Shape {
    size: (f32, f32),
    left: Rect,
    right: Rect,
    /// Zona de la izquierda sin «Todos los programas».
    list: Rect,
    switch: Rect,
    footer: Rect,
}

struct Columns {
    options: Options,
    finder: Finder,
    /// Muestra todos los programas.
    all: bool,
    /// Categorías desplegadas.
    open: Vec<Category>,
    focus: Option<Spot>,
    offset: f32,
}

/// Los anclados, en su orden, y después los más usados de los demás. Con cuántos anclados hay.
fn main_apps<'a>(ctx: &Ctx<'a>, room: usize) -> (Vec<&'a str>, usize) {
    let tiles = ctx.store.groups.iter().flat_map(|group| &group.tiles);
    let mut apps: Vec<&str> = tiles
        .map(|tile| tile.app.as_str())
        .filter(|app| ctx.catalog.apps.get(app).is_some())
        .take(room)
        .collect();
    let pinned = apps.len();
    let mut used: Vec<(&str, u32)> = ctx
        .catalog
        .shown()
        .filter_map(|(id, _)| Some((id, *ctx.store.usage.get(id)?)))
        .filter(|(id, count)| *count > 0 && !ctx.store.is_pinned_to_start(id))
        .collect();
    // El orden del catálogo desempata.
    used.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    apps.extend(used.into_iter().map(|(id, _)| id).take(room - pinned));
    (apps, pinned)
}

fn places(ctx: &Ctx, search: bool) -> Vec<Place> {
    let (user, texts) = (ctx.user, ctx.texts);
    let name = if user.name.is_empty() {
        &texts.start.home
    } else {
        &user.name
    };
    let folders = [
        ("user-home", name, &user.home),
        ("folder-documents", &texts.start.documents, &user.documents),
        ("folder-pictures", &texts.start.pictures, &user.pictures),
        ("folder-music", &texts.start.music, &user.music),
        ("computer", &texts.start.computer, &Some("/".into())),
    ];
    let mut places: Vec<Place> = folders
        .into_iter()
        .filter_map(|(icon, label, path)| {
            Some(Place {
                icon: icon.into(),
                label: label.clone(),
                msg: Msg::OpenFolder(path.clone()?),
                bold: true,
                separated: false,
            })
        })
        .collect();
    let mut add = |icon: &str, label: &str, msg, separated| {
        places.push(Place {
            icon: icon.into(),
            label: label.into(),
            msg,
            bold: false,
            separated,
        });
    };
    if let Some(entry) = ctx.catalog.apps.get(CONTROL_PANEL) {
        let icon = entry.icon.as_deref().unwrap_or("preferences-desktop");
        add(icon, &entry.name, launch(CONTROL_PANEL), true);
    }
    if search {
        let msg = Msg::Start(StartMsg::Search);
        add("system-search", &texts.menu.search, msg, true);
    }
    add("system-run", &texts.run.title, Msg::RunDialog, !search);
    places
}

/// Botones del pie, de izquierda a derecha. Solo lo que este equipo permite.
fn buttons(ctx: &Ctx, split: bool) -> Vec<Button> {
    let texts = &ctx.texts.power;
    let button = |label: &str, symbol, msg| Button {
        label: Some(label.to_owned()),
        symbol,
        msg,
    };
    let leave = button(&texts.sign_out, Symbol::SignOut, Msg::UserMenu);
    let can = |power| ctx.system.power.contains(&power);
    match (can(Power::ShutDown), split) {
        (true, true) => vec![
            button(&texts.shut_down, Symbol::Power, Msg::Power(Power::ShutDown)),
            Button {
                label: None,
                symbol: Symbol::Next,
                msg: Msg::PowerMenu,
            },
        ],
        (true, false) => vec![leave, button(&texts.shut_down, Symbol::Power, Msg::PowerMenu)],
        (false, _) => vec![leave],
    }
}

impl Columns {
    fn new(options: Options) -> Self {
        Self {
            options,
            finder: Finder::default(),
            all: false,
            open: Vec::new(),
            focus: None,
            offset: 0.0,
        }
    }

    fn shape(&self, size: (i32, i32)) -> Shape {
        let options = &self.options;
        let (width, height) = (size.0 as f32, size.1 as f32);
        let (border, header) = (options.border as f32, options.header_height as f32);
        let top = header.max(border);
        let bottom = height - (options.footer_height as f32).max(border);
        let left = Rect::new(border, top, options.left.width as f32, bottom - top);
        let start = left.x + left.width;
        let all = options.all_height as f32;
        Shape {
            size: (width, height),
            left,
            right: Rect::new(start, top, width - border - start, bottom - top),
            list: Rect {
                y: top + options.left.top as f32,
                height: left.height - options.left.top as f32 - all,
                ..left
            },
            switch: Rect::new(left.x, bottom - all, left.width, all),
            footer: Rect::new(border, bottom, width - 2.0 * border, height - bottom),
        }
    }

    /// Cuántos programas entran en la página principal.
    fn room(&self, shape: &Shape) -> usize {
        let room = (shape.list.height - LINE) / self.options.left.row_height as f32;
        room.floor().max(0.0) as usize
    }

    /// Las categorías van en menús desplegables.
    fn cascades(&self, ctx: &Ctx) -> bool {
        self.options.cascade && ctx.programs == ProgramList::Categories
    }

    /// Filas de la lista de todos los programas.
    fn rows<'a>(&self, ctx: &Ctx<'a>) -> Vec<Row<'a>> {
        match ctx.programs {
            ProgramList::Categories => category_rows(ctx, &self.open),
            ProgramList::All => ctx.catalog.shown().map(|(id, _)| Row::App(id)).collect(),
        }
    }

    fn list_height(&self, ctx: &Ctx) -> f32 {
        self.rows(ctx).len() as f32 * self.options.list.row_height as f32
    }

    fn clamp(&mut self, shape: &Shape, ctx: &Ctx) {
        let most = (self.list_height(ctx) - shape.list.height).max(0.0);
        self.offset = self.offset.clamp(0.0, most);
    }

    fn app_rects(&self, shape: &Shape, count: usize, pinned: usize) -> Vec<Rect> {
        let row = self.options.left.row_height as f32;
        let rect = |index: usize| {
            // La línea va entre los anclados y los más usados.
            let gap = if index >= pinned && pinned > 0 { LINE } else { 0.0 };
            Rect::new(
                shape.left.x + 2.0,
                shape.list.y + index as f32 * row + gap,
                shape.left.width - 4.0,
                row,
            )
        };
        (0..count).map(rect).collect()
    }

    fn place_rects(&self, shape: &Shape, places: &[Place]) -> Vec<Rect> {
        let column = self.options.right;
        let row = column.row_height as f32;
        let mut y = shape.right.y + column.top as f32;
        let mut rects = Vec::new();
        for place in places {
            if place.separated {
                y += LINE;
            }
            if y + row > shape.right.y + shape.right.height {
                break;
            }
            rects.push(Rect::new(shape.right.x + 2.0, y, shape.right.width - 4.0, row));
            y += row;
        }
        rects
    }

    /// Dónde empieza algo de `height` centrado en el pie, sin contar el borde del menú.
    fn footer_middle(&self, shape: &Shape, height: f32) -> f32 {
        let free = shape.footer.height - self.options.border as f32 - height;
        shape.footer.y + (free / 2.0).round()
    }

    /// Lugar de cada botón del pie, según lo que ocupa su texto.
    fn button_rects(&self, shape: &Shape, buttons: &[Button], fonts: &mut Fonts) -> Vec<Rect> {
        let height = 24.0;
        let y = self.footer_middle(shape, height);
        let split = self.options.search_field;
        let widths: Vec<f32> = buttons
            .iter()
            .map(|button| match &button.label {
                Some(label) => {
                    let color = wlwm_ui::Color::rgb(0, 0, 0);
                    let long = fonts.measure(&Label::new(label.as_str(), color), 200.0).0;
                    long + if split { 20.0 } else { SYMBOL as f32 + 3.0 * MARGIN }
                }
                None => 22.0,
            })
            .collect();
        // Junto al borde derecho, o al principio de la columna derecha si van con la búsqueda.
        let total: f32 = widths.iter().sum();
        let mut x = if split {
            shape.right.x + 1.5 * MARGIN
        } else {
            shape.size.0 - total - 2.0 * MARGIN
        };
        let place = |width: &f32| {
            let rect = Rect::new(x, y, *width, height);
            x += width;
            rect
        };
        widths.iter().map(place).collect()
    }

    /// Todo lo que se puede elegir, con su lugar.
    fn spots(&self, shape: &Shape, ctx: &Ctx) -> Vec<(Spot, Rect)> {
        let mut spots = Vec::new();
        if self.all {
            let row = self.options.list.row_height as f32;
            spots.extend((0..self.rows(ctx).len()).map(|index| {
                let y = shape.list.y + index as f32 * row - self.offset;
                (
                    Spot::Row(index),
                    Rect {
                        y,
                        height: row,
                        ..shape.list
                    },
                )
            }));
        } else {
            let (apps, pinned) = main_apps(ctx, self.room(shape));
            let rects = self.app_rects(shape, apps.len(), pinned);
            spots.extend(
                rects
                    .into_iter()
                    .enumerate()
                    .map(|(i, rect)| (Spot::App(i), rect)),
            );
        }
        spots.push((Spot::Switch, shape.switch));
        let rects = self.place_rects(shape, &places(ctx, !self.options.search_field));
        spots.extend(
            rects
                .into_iter()
                .enumerate()
                .map(|(i, rect)| (Spot::Place(i), rect)),
        );
        // Para moverse entre botones alcanza con su orden.
        let step = 60.0;
        let count = buttons(ctx, self.options.search_field).len();
        spots.extend((0..count).map(|index| {
            let x = shape.right.x + step * index as f32;
            (
                Spot::Button(index),
                Rect::new(x, shape.footer.y, step, shape.footer.height),
            )
        }));
        spots
    }

    fn msg(&self, spot: Spot, shape: &Shape, ctx: &Ctx) -> Option<Msg> {
        Some(match spot {
            Spot::App(index) => launch(main_apps(ctx, self.room(shape)).0.get(index)?),
            Spot::Row(index) => self.rows(ctx).get(index)?.msg()?,
            Spot::Switch => self.switch(ctx),
            Spot::Place(index) => {
                places(ctx, !self.options.search_field)
                    .into_iter()
                    .nth(index)?
                    .msg
            }
            Spot::Button(index) => {
                buttons(ctx, self.options.search_field)
                    .into_iter()
                    .nth(index)?
                    .msg
            }
        })
    }

    fn switch(&self, ctx: &Ctx) -> Msg {
        match self.all {
            true => Msg::Start(StartMsg::Home),
            false if self.cascades(ctx) => Msg::ProgramMenus,
            false => Msg::Start(StartMsg::AllApps),
        }
    }

    fn move_focus(&mut self, key: Key, shape: &Shape, ctx: &Ctx) {
        let spots = self.spots(shape, ctx);
        let has = |spot: Spot| spots.iter().any(|(other, _)| *other == spot);
        let count = self.rows(ctx).len();
        let page = (shape.list.height / self.options.list.row_height as f32) as usize;
        let first = spots[0].0;
        let row = |index: usize| Some(Spot::Row(index.min(count.saturating_sub(1))));
        let next = match (self.focus.filter(|spot| has(*spot)), key) {
            (None, Key::Up) => Some(Spot::Switch),
            (None, Key::Right) => Some(Spot::Place(0)),
            (None, _) => Some(first),
            (Some(focus), Key::Tab) => {
                let after = spots.iter().map(|(spot, _)| *spot);
                let after = after.filter(|spot| spot.zone() > focus.zone());
                Some(after.min_by_key(|spot| spot.zone()).unwrap_or(first))
            }
            (Some(Spot::Row(index)), Key::Down) if index + 1 < count => row(index + 1),
            (Some(Spot::Row(_)), Key::Down) => Some(Spot::Switch),
            (Some(Spot::Row(index)), Key::Up) => row(index.saturating_sub(1)),
            (Some(Spot::Row(index)), Key::PageDown) => row(index + page),
            (Some(Spot::Row(index)), Key::PageUp) => row(index.saturating_sub(page)),
            (Some(Spot::Row(_)), Key::Home) => row(0),
            (Some(Spot::Row(_)), Key::End) => row(count),
            (Some(Spot::Switch), Key::Up) if self.all && count > 0 => row(count),
            (Some(focus), Key::Home | Key::End) => {
                let mut zone = spots.iter().map(|(spot, _)| *spot);
                let same = |spot: &Spot| spot.zone() == focus.zone();
                match key {
                    Key::Home => zone.find(same),
                    _ => zone.rfind(same),
                }
            }
            (Some(focus), Key::Up | Key::Down | Key::Left | Key::Right) => {
                // Lo que quedó fuera de la vista no cuenta.
                let seen = |rect: &Rect| rect.overlaps(shape.list) || rect.y >= shape.list.y;
                let near: Vec<_> = spots
                    .iter()
                    .filter(|(spot, rect)| {
                        !matches!(spot, Spot::Row(_)) || (seen(rect) && rect.y < shape.switch.y)
                    })
                    .collect();
                let rects: Vec<Rect> = near.iter().map(|(_, rect)| *rect).collect();
                let at = near.iter().position(|(spot, _)| *spot == focus);
                at.and_then(|at| neighbor(&rects, at, key))
                    .map(|index| near[index].0)
            }
            _ => None,
        };
        self.focus = next.or(self.focus);
        if let Some(Spot::Row(index)) = self.focus {
            let height = self.options.list.row_height as f32;
            let top = index as f32 * height;
            self.offset = self.offset.min(top).max(top + height - shape.list.height);
            self.clamp(shape, ctx);
        }
    }

    /// Fila de la izquierda: ícono y nombre de un programa.
    fn view_app(
        &self,
        app: &str,
        size: (f32, f32),
        sizes: (i32, u16),
        chosen: bool,
        ctx: &mut Ctx,
    ) -> Node<Msg> {
        let name = ctx.catalog.apps.get(app).map_or("", |entry| entry.name.as_str());
        let icon = ctx.app_icon(Some(app), sizes.0);
        self.view_entry((icon, name, launch(app)), size, sizes, chosen, ctx)
    }

    /// Fila con un ícono y un nombre.
    fn view_entry(
        &self,
        (icon, name, msg): (Node<Msg>, &str, Msg),
        (width, height): (f32, f32),
        (icon_size, text_size): (i32, u16),
        chosen: bool,
        ctx: &Ctx,
    ) -> Node<Msg> {
        let label = Label::new(name, ctx.skin.colors.panel_text).size(text_size);
        let left = 2.0 * MARGIN + icon_size as f32;
        let parts = vec![
            ((MARGIN, ((height - icon_size as f32) / 2.0).round()), icon),
            ((left, 0.0), text(label, width - left - MARGIN, height)),
        ];
        lit(area(width, height, parts), row_style(ctx), chosen).on(msg)
    }

    fn view_left(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        let list = self.options.list;
        let row = list.row_height as f32;
        let width = shape.list.width - 4.0;
        let at = (shape.list.x + 2.0, shape.list.y);
        let mut children = Vec::new();
        if self.finder.active() {
            let (results, selected) = self.finder.results();
            if results.is_empty() {
                let texts = &ctx.texts.start;
                let empty = self.finder.field.is_empty();
                let message = if empty { &texts.hint } else { &texts.nothing };
                let label = Label::new(message.as_str(), ctx.skin.colors.panel_text_secondary);
                children.push(((at.0 + MARGIN, at.1), text(label, width - 2.0 * MARGIN, 32.0)));
            }
            let fits = (shape.list.height / row) as usize;
            for (index, app) in results.iter().take(fits).enumerate() {
                let node = self.view_app(
                    app,
                    (width, row),
                    (list.icon_size, self.options.left.text_size),
                    index == selected,
                    ctx,
                );
                children.push(((at.0, at.1 + index as f32 * row), node));
            }
            return children;
        }
        if self.all {
            let rows = self.rows(ctx);
            let height = rows.len() as f32 * row;
            let sizes = (list.icon_size, self.options.left.text_size);
            let mut nodes = Vec::new();
            for (index, entry) in rows.iter().enumerate() {
                let chosen = self.focus == Some(Spot::Row(index));
                let (left, node) = match entry {
                    Row::App(app) => (0.0, self.view_app(app, (width, row), sizes, chosen, ctx)),
                    Row::Inside(app) => {
                        let size = (width - INDENT, row);
                        (INDENT, self.view_app(app, size, sizes, chosen, ctx))
                    }
                    Row::Category(category, _) => {
                        let icon = ctx.named_icon(FOLDER, list.icon_size);
                        let open = Msg::Start(StartMsg::Category(*category));
                        let entry = (icon, ctx.texts.category(*category), open);
                        (0.0, self.view_entry(entry, (width, row), sizes, chosen, ctx))
                    }
                    Row::Recent | Row::Letter(_) => continue,
                };
                nodes.push(((left, index as f32 * row), node));
            }
            let content = area(width, height, nodes);
            let scroll = sized(Node::scroll(content, self.offset), width, shape.list.height);
            children.push((at, scroll));
            return children;
        }
        let column = self.options.left;
        let (apps, pinned) = main_apps(ctx, self.room(shape));
        let rects = self.app_rects(shape, apps.len(), pinned);
        for (index, (app, rect)) in apps.iter().zip(rects).enumerate() {
            let chosen = self.focus == Some(Spot::App(index));
            let sizes = (column.icon_size, column.text_size);
            let node = self.view_app(app, (rect.width, rect.height), sizes, chosen, ctx);
            if index == pinned && pinned > 0 {
                children.push(self.line(shape, rect.y - LINE, ctx));
            }
            children.push(((rect.x, rect.y), node));
        }
        children
    }

    /// Línea que separa partes de la columna izquierda.
    fn line(&self, shape: &Shape, y: f32, ctx: &Ctx) -> ((f32, f32), Node<Msg>) {
        let line = Node::space(shape.left.width - 28.0, 1.0).style(fill(ctx.skin.colors.panel_line));
        ((shape.left.x + 14.0, y + (LINE / 2.0).floor()), line)
    }

    fn view_field(&self, (width, height): (f32, f32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let room = width - SYMBOL as f32 - 3.0 * MARGIN;
        let input = if self.finder.active() {
            editable(
                &self.finder.field,
                colors.panel_text,
                self.options.left.text_size,
                room,
                height,
                fonts,
            )
        } else {
            let hint = Label::new(ctx.texts.start.hint.as_str(), colors.panel_text_secondary);
            text(
                if self.options.search_field {
                    hint.italic()
                } else {
                    hint
                },
                room,
                height,
            )
        };
        let icon = ctx.symbol(Symbol::Search, SYMBOL, colors.panel_text_secondary);
        let parts = vec![
            ((MARGIN, 0.0), input),
            (
                (width - SYMBOL as f32 - MARGIN, (height - SYMBOL as f32) / 2.0),
                icon,
            ),
        ];
        let style = Style::fill(colors.field_background).border(1.0, colors.control_border);
        area(width, height, parts)
            .style(style)
            .on(Msg::Start(StartMsg::Search))
    }

    /// «Todos los programas», o el campo de búsqueda si no tiene un lugar propio.
    fn view_switch(&self, shape: &Shape, ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let (colors, texts) = (ctx.skin.colors, &ctx.texts.start);
        let (width, height) = (shape.switch.width - 4.0, shape.switch.height - 4.0);
        if self.finder.active() && !self.options.search_field {
            return self.view_field((width, height), ctx, fonts);
        }
        let label = if self.all || self.finder.active() {
            &texts.back
        } else {
            &texts.all_programs
        };
        let label = Label::new(label.as_str(), colors.panel_text);
        let label = if self.options.search_field {
            label
        } else {
            label.bold()
        };
        let long = fonts.measure(&label, width).0;
        let icon = |ctx: &mut Ctx, symbol| ctx.symbol(symbol, SYMBOL, colors.start_arrow);
        let middle = (height - SYMBOL as f32) / 2.0;
        // La flecha señala adónde va.
        let parts = if self.all || self.finder.active() {
            vec![
                ((MARGIN, middle), icon(ctx, Symbol::Back)),
                ((MARGIN + 24.0, 0.0), text(label, width - 40.0, height)),
            ]
        } else if self.options.search_field {
            vec![
                ((MARGIN, middle), icon(ctx, Symbol::Next)),
                ((MARGIN + 24.0, 0.0), text(label, width - 40.0, height)),
            ]
        } else {
            let start = ((width - long - 24.0) / 2.0).max(0.0);
            vec![
                ((start, 0.0), text(label, long + 1.0, height)),
                ((start + long + 8.0, middle), icon(ctx, Symbol::Next)),
            ]
        };
        let chosen = self.focus == Some(Spot::Switch) && !self.finder.active();
        let msg = if self.finder.active() {
            Msg::Start(StartMsg::Home)
        } else {
            self.switch(ctx)
        };
        lit(area(width, height, parts), row_style(ctx), chosen).on(msg)
    }

    fn view_right(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        let column = self.options.right;
        let (colors, fills) = (ctx.skin.colors, ctx.skin.fills);
        let style = Style::fill(fills.start_places_hover)
            .text(colors.start_places_text_hover)
            .radius(ctx.skin.radius.control);
        let places = places(ctx, !self.options.search_field);
        let rects = self.place_rects(shape, &places);
        let mut children = Vec::new();
        for (index, (place, rect)) in places.into_iter().zip(rects).enumerate() {
            if place.separated {
                let line = Node::space(rect.width - 16.0, 1.0).style(fill(colors.start_places_line));
                let y = rect.y - LINE + (LINE / 2.0).floor();
                children.push(((rect.x + 8.0, y), line));
            }
            let mut left = MARGIN + 2.0;
            let mut parts = Vec::new();
            if column.icon_size > 0 {
                let size = column.icon_size as f32;
                let icon = ctx.named_icon(&place.icon, column.icon_size);
                parts.push(((MARGIN, ((rect.height - size) / 2.0).round()), icon));
                left = 2.0 * MARGIN + size;
            }
            let mut label = Label::new(place.label, colors.start_places_text).size(column.text_size);
            label.bold = place.bold && column.icon_size > 0;
            parts.push(((left, 0.0), text(label, rect.width - left - MARGIN, rect.height)));
            let node = area(rect.width, rect.height, parts);
            let chosen = self.focus == Some(Spot::Place(index)) && !self.finder.active();
            children.push(((rect.x, rect.y), lit(node, style, chosen).on(place.msg)));
        }
        children
    }

    /// Imagen del usuario y, en la franja de arriba, su nombre.
    fn view_user(&self, shape: &Shape, ctx: &mut Ctx) -> Vec<((f32, f32), Node<Msg>)> {
        let colors = ctx.skin.colors;
        let size = self.options.picture as f32;
        if size <= 0.0 {
            return Vec::new();
        }
        let inner = self.options.picture * 3 / 4;
        let icon = ctx.symbol(Symbol::User, inner, colors.accent_text);
        let shift = (size - inner as f32) / 2.0;
        let picture = area(size, size, vec![((shift, shift), icon)]).style(
            Style::fill(colors.accent)
                .border(2.0, colors.start_header_text)
                .radius(ctx.skin.radius.control),
        );
        let header = self.options.header_height as f32;
        if header <= 0.0 {
            let x = shape.right.x + (shape.right.width - size) / 2.0;
            return vec![((x.round(), shape.right.y + MARGIN), picture)];
        }
        let margin = ((header - size) / 2.0).floor();
        let label = Label::new(ctx.user.name.as_str(), colors.start_header_text)
            .size(18)
            .bold()
            .shadow(colors.window_title_shadow);
        let left = margin + size + 2.0 * MARGIN;
        vec![
            ((margin, margin), picture),
            ((left, 0.0), text(label, shape.size.0 - left - MARGIN, header)),
        ]
    }

    fn view_footer(&self, shape: &Shape, ctx: &mut Ctx, fonts: &mut Fonts) -> Vec<((f32, f32), Node<Msg>)> {
        let (colors, fills) = (ctx.skin.colors, ctx.skin.fills);
        let split = self.options.search_field;
        let mut children = Vec::new();
        if split {
            let back = Node::space(shape.left.width, shape.footer.height - self.options.border as f32)
                .style(fill(fills.panel_footer));
            children.push(((shape.left.x, shape.footer.y), back));
            let inset = 14.0;
            let size = (shape.left.width - 2.0 * inset, 24.0);
            let place = (shape.left.x + inset, self.footer_middle(shape, size.1));
            children.push((place, self.view_field(size, ctx, fonts)));
        }
        let buttons = buttons(ctx, split);
        let rects = self.button_rects(shape, &buttons, fonts);
        let style = |fill: wlwm_ui::Fill| {
            let style = Style::fill(fill).radius(ctx.skin.radius.control);
            if colors.start_power_border.a > 0 {
                style.border(1.0, colors.start_power_border)
            } else {
                style
            }
        };
        for (index, (button, rect)) in buttons.into_iter().zip(rects).enumerate() {
            let symbol = (rect.height - SYMBOL as f32) / 2.0;
            let mut parts = Vec::new();
            let shows_icon = button.label.is_none() || !split;
            if shows_icon {
                let x = if button.label.is_none() { 3.0 } else { MARGIN };
                let icon = ctx.symbol(button.symbol, SYMBOL, colors.start_power_text);
                parts.push(((x, symbol), icon));
            }
            if let Some(label) = button.label {
                let left = if shows_icon {
                    SYMBOL as f32 + 2.0 * MARGIN
                } else {
                    0.0
                };
                let align = if shows_icon { Align::Start } else { Align::Center };
                let label = Label::new(label, colors.start_power_text).align(align);
                parts.push(((left, 0.0), text(label, rect.width - left, rect.height)));
            }
            let chosen = self.focus == Some(Spot::Button(index)) && !self.finder.active();
            let node = area(rect.width, rect.height, parts)
                .style(style(fills.start_power))
                .hover(style(fills.start_power_hover));
            let node = if chosen {
                node.style(style(fills.start_power_hover).border(1.0, colors.start_power_text))
            } else {
                node
            };
            children.push(((rect.x, rect.y), node.on(button.msg)));
        }
        children
    }
}

fn row_style(ctx: &Ctx) -> Style {
    Style::fill(ctx.skin.fills.start_row_hover)
        .text(ctx.skin.colors.start_row_text_hover)
        .radius(ctx.skin.radius.control)
}

/// Lo elegido con el teclado se ve igual que con el puntero encima.
fn lit(node: Node<Msg>, style: Style, chosen: bool) -> Node<Msg> {
    let node = node.hover(style);
    if chosen { node.style(style) } else { node }
}

impl StartMenuLayout for Columns {
    fn traits(&self) -> Traits {
        Traits {
            margin: 0,
            resizable: false,
            tile_sizes: false,
        }
    }

    fn open(&mut self) {
        *self = Self::new(self.options);
    }

    fn search(&mut self) {
        self.open();
        self.finder.asked = true;
    }

    fn preload(&self, ctx: &mut Ctx) {
        let apps: Vec<&str> = ctx.catalog.shown().map(|(id, _)| id).collect();
        for app in apps {
            ctx.app_icon(Some(app), self.options.list.icon_size);
        }
        ctx.named_icon(FOLDER, self.options.list.icon_size);
        for app in main_apps(
            ctx,
            self.room(&self.shape((self.options.width, self.options.height))),
        )
        .0
        {
            ctx.app_icon(Some(app), self.options.left.icon_size);
        }
        if self.options.right.icon_size > 0 {
            for place in places(ctx, !self.options.search_field) {
                ctx.named_icon(&place.icon, self.options.right.icon_size);
            }
        }
    }

    fn selected(&self, size: (i32, i32), ctx: &Ctx) -> Option<Msg> {
        if self.finder.active() {
            return self.finder.selected();
        }
        self.msg(self.focus?, &self.shape(size), ctx)
    }

    fn size(&self, _: Option<(i32, i32)>, room: (i32, i32)) -> (i32, i32) {
        (self.options.width.min(room.0), self.options.height.min(room.1))
    }

    fn view(&mut self, size: (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let shape = self.shape(size);
        self.clamp(&shape, ctx);
        let (colors, fills) = (ctx.skin.colors, ctx.skin.fills);
        let boxed = |rect: Rect, style| {
            (
                (rect.x, rect.y),
                Node::space(rect.width, rect.height).style(style),
            )
        };
        let mut children = Vec::new();
        if self.options.header_height > 0 {
            let header = Rect::new(0.0, 0.0, shape.size.0, self.options.header_height as f32);
            children.push(boxed(header, fill(fills.start_header)));
        }
        if !self.options.search_field {
            let footer = Rect {
                x: 0.0,
                width: shape.size.0,
                ..shape.footer
            };
            children.push(boxed(footer, fill(fills.panel_footer)));
        }
        children.push(boxed(shape.left, fill(colors.panel_background)));
        if !fills.start_places.is_clear() {
            children.push(boxed(shape.right, fill(fills.start_places)));
        }
        children.extend(self.view_user(&shape, ctx));
        children.extend(self.view_left(&shape, ctx));
        children.push(self.line(&shape, shape.switch.y - LINE + 2.0, ctx));
        let switch = self.view_switch(&shape, ctx, fonts);
        children.push(((shape.switch.x + 2.0, shape.switch.y + 2.0), switch));
        children.extend(self.view_right(&shape, ctx));
        children.extend(self.view_footer(&shape, ctx, fonts));
        let style = Style::fill(fills.start_frame)
            .border(1.0, colors.panel_border)
            .radius(ctx.skin.radius.panel);
        area(shape.size.0, shape.size.1, children)
            .style(style)
            .on(Msg::Nothing)
    }

    fn handle(&mut self, msg: StartMsg, size: (i32, i32), ctx: &Ctx) {
        match msg {
            StartMsg::Search => self.finder.asked = true,
            // Los menús los abre la barra: acá queda marcada la fila.
            StartMsg::AllApps if self.cascades(ctx) => self.focus = Some(Spot::Switch),
            StartMsg::Category(category) => {
                toggle(&mut self.open, category);
                self.focus = category_row(&self.rows(ctx), category).map(Spot::Row);
                self.clamp(&self.shape(size), ctx);
            }
            StartMsg::Home | StartMsg::AllApps => {
                self.open();
                self.all = msg == StartMsg::AllApps;
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, size: (i32, i32), ctx: &Ctx) -> Outcome {
        if self.finder.active() {
            return self.finder.key(key, ctx);
        }
        let shape = self.shape(size);
        match key {
            Key::Escape if self.all => self.open(),
            Key::Escape => return Outcome::Close,
            Key::Enter => {
                let msg = self.focus.and_then(|spot| self.msg(spot, &shape, ctx));
                return msg.map_or(Outcome::Nothing, Outcome::Do);
            }
            Key::Backspace | Key::Delete => {}
            key => self.move_focus(key, &shape, ctx),
        }
        Outcome::Nothing
    }

    fn insert(&mut self, text: &str, ctx: &Ctx) {
        self.finder.insert(text, ctx);
    }

    fn scroll(&mut self, _: (f64, f64), amount: f64, size: (i32, i32), ctx: &Ctx) {
        if self.all && !self.finder.active() {
            self.offset += amount as f32;
            self.clamp(&self.shape(size), ctx);
        }
    }

    fn drag(&mut self, _: (f64, f64), _: (f64, f64), _: (i32, i32), _: &Ctx) -> bool {
        false
    }

    fn finish_drag(&mut self, _: (i32, i32), _: &Ctx) -> Outcome {
        Outcome::Nothing
    }
}

#[cfg(test)]
mod tests {
    use wlwm_config::ProgramList;
    use wlwm_theme::{Mode, Skin};
    use wlwm_ui::Scene;

    use super::*;
    use crate::{catalog::Catalog, i18n::Texts, images::Images, store::Store, system::System, view::User};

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
        /// Veintiséis programas: dos anclados y tres que se usaron.
        fn new(skin: &str, power: Vec<Power>) -> Self {
            let files: Vec<(String, String)> = ('a'..='z')
                .map(|c| (format!("{c}.desktop"), format!("Name={c}pp\nExec={c}")))
                .collect();
            let files: Vec<_> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let mut store = Store::default();
            store.pin_to_start("m.desktop");
            store.pin_to_start("k.desktop");
            for (app, count) in [("c", 1), ("m", 9), ("d", 5), ("b", 1)] {
                store.usage.insert(format!("{app}.desktop"), count);
            }
            Self {
                skin: Skin::load(skin, Mode::Light, &[]).unwrap(),
                texts: Texts::new("es", ""),
                catalog: crate::testing::catalog(&files),
                store,
                images: Images::default(),
                user: User {
                    name: "Ana".into(),
                    home: Some("/home/ana".into()),
                    documents: Some("/home/ana/Documentos".into()),
                    ..User::default()
                },
                system: System {
                    power,
                    ..System::default()
                },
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

        fn menu(&self) -> Columns {
            Columns::new(self.skin.start_menu.options.clone().try_into().unwrap())
        }
    }

    /// Aprieta `keys` y da lo que pasó con la última, siguiendo los cambios de página.
    fn press(menu: &mut Columns, keys: &[Key], fixture: &mut Fixture) -> Outcome {
        let size = menu.size(None, (1280, 760));
        let ctx = fixture.ctx();
        let outcomes = keys.iter().map(|key| {
            let outcome = menu.key(*key, size, &ctx);
            if let Outcome::Do(Msg::Start(msg)) = &outcome {
                menu.handle(*msg, size, &ctx);
            }
            outcome
        });
        outcomes.last().unwrap()
    }

    fn app(letter: char) -> Outcome {
        Outcome::Do(launch(&format!("{letter}.desktop")))
    }

    fn folder(path: &str) -> Outcome {
        Outcome::Do(Msg::OpenFolder(path.into()))
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        use Key::{Down, End, Enter, Escape, Home, Left, PageDown, Right, Tab, Up};
        for skin in ["win7", "winxp"] {
            let mut fixture = Fixture::new(skin, vec![Power::SignOut, Power::ShutDown]);
            let mut menu = fixture.menu();
            let mut press = |keys: &[Key]| press(&mut menu, keys, &mut fixture);
            assert_eq!(press(&[Enter]), Outcome::Nothing);
            // Los anclados en su orden, y después por uso.
            assert_eq!(press(&[Down, Enter]), app('m'));
            assert_eq!(press(&[Down, Enter]), app('k'));
            assert_eq!(press(&[Down, Enter]), app('d'));
            assert_eq!(press(&[End, Enter]), app('c'));
            assert_eq!(press(&[Home, Right, Enter]), folder("/home/ana"));
            assert_eq!(press(&[Down, Enter]), folder("/home/ana/Documentos"));
            assert_eq!(press(&[End, Enter]), Outcome::Do(Msg::RunDialog));
            assert_eq!(press(&[Tab, End, Enter]), Outcome::Do(Msg::PowerMenu));
            // Todos los programas.
            let all = Outcome::Do(Msg::Start(StartMsg::AllApps));
            assert_eq!(press(&[Tab, Tab, Enter]), all);
            assert_eq!(press(&[Down, Enter]), app('a'));
            assert_eq!(press(&[End, Enter]), app('z'));
            assert_eq!(press(&[Up, Enter]), app('y'));
            assert_eq!(press(&[PageDown, Home, Enter]), app('a'));
            // Lo que quedó a la altura del lugar elegido.
            assert!(matches!(
                press(&[Right, Left, Enter]),
                Outcome::Do(Msg::Launch { .. })
            ));
            let home = Outcome::Do(Msg::Start(StartMsg::Home));
            assert_eq!(press(&[End, Down, Enter]), home);
            assert_eq!(press(&[Escape]), Outcome::Close);
        }
    }

    /// `a` y `b` son de oficina, `b` también de multimedia, y `c` de nada.
    fn with_categories(skin: &str) -> Fixture {
        let mut fixture = Fixture::new(skin, vec![Power::SignOut]);
        fixture.programs = ProgramList::Categories;
        fixture.catalog = crate::testing::catalog(&[
            ("a.desktop", "Name=app\nExec=a\nCategories=Office;"),
            ("b.desktop", "Name=bpp\nExec=b\nCategories=Office;Audio;"),
            ("c.desktop", "Name=cpp\nExec=c"),
        ]);
        fixture
    }

    #[test]
    fn categories_open_in_place() {
        use Key::{Down, End, Enter, Escape, Home, Tab, Up};
        let mut fixture = with_categories("win7");
        let mut menu = fixture.menu();
        let mut press = |keys: &[Key]| press(&mut menu, keys, &mut fixture);
        let start = |msg| Outcome::Do(Msg::Start(msg));
        let category = |category| start(StartMsg::Category(category));
        assert_eq!(press(&[Down, Tab, Enter]), start(StartMsg::AllApps));
        // Multimedia, Oficina y Otros.
        assert_eq!(press(&[Down, Enter]), category(Category::Multimedia));
        assert_eq!(press(&[Down, Enter]), app('b'));
        assert_eq!(press(&[Down, Enter]), category(Category::Office));
        assert_eq!(press(&[Down, Enter]), app('a'));
        assert_eq!(press(&[Down, Enter]), app('b'));
        assert_eq!(press(&[Down, Enter]), category(Category::Other));
        assert_eq!(press(&[End, Enter]), app('c'));
        // Al plegar una de arriba, lo elegido es ella.
        assert_eq!(press(&[Home, Enter]), category(Category::Multimedia));
        assert_eq!(press(&[Down, Enter]), category(Category::Office));
        assert_eq!(press(&[Down, Down, Up, Enter]), category(Category::Other));
        assert_eq!(press(&[End, Down, Enter]), start(StartMsg::Home));
        assert_eq!(press(&[Escape]), Outcome::Close);
    }

    #[test]
    fn the_old_menu_opens_categories_beside_it() {
        let mut fixture = with_categories("winxp");
        let mut menu = fixture.menu();
        let size = menu.size(None, (1280, 760));
        assert_eq!(
            press(&mut menu, &[Key::Up, Key::Enter], &mut fixture),
            Outcome::Do(Msg::ProgramMenus)
        );
        menu.handle(StartMsg::AllApps, size, &fixture.ctx());
        assert!(!menu.all && menu.focus == Some(Spot::Switch));
        // Con todos juntos, la lista va adentro como siempre.
        fixture.programs = ProgramList::All;
        menu.handle(StartMsg::AllApps, size, &fixture.ctx());
        assert!(menu.all);
    }

    #[test]
    fn typing_searches() {
        let mut fixture = Fixture::new("winxp", vec![Power::SignOut]);
        let mut menu = fixture.menu();
        menu.insert("zp", &fixture.ctx());
        assert_eq!(press(&mut menu, &[Key::Enter], &mut fixture), app('z'));
        assert_eq!(press(&mut menu, &[Key::Escape], &mut fixture), Outcome::Nothing);
        assert!(!menu.finder.active());
    }

    #[test]
    fn only_what_the_machine_allows_is_offered() {
        for skin in ["win7", "winxp"] {
            let mut fixture = Fixture::new(skin, vec![Power::SignOut]);
            let mut menu = fixture.menu();
            let size = menu.size(None, (1280, 760));
            let mut fonts = Fonts::new(&fixture.skin.fonts);
            let node = menu.view(size, &mut fixture.ctx(), &mut fonts);
            let scene = Scene::new(node, (size.0 as f32, size.1 as f32), &mut fonts, None);
            let offers = |wanted: &Msg| scene.messages().any(|msg| msg == wanted);
            assert!(offers(&Msg::UserMenu));
            assert!(!offers(&Msg::PowerMenu) && !offers(&Msg::Power(Power::ShutDown)));
        }
    }

    #[test]
    fn a_low_screen_shows_less() {
        let mut fixture = Fixture::new("win7", vec![Power::SignOut]);
        let mut menu = fixture.menu();
        let size = menu.size(None, (1280, 200));
        assert_eq!(size.1, 200);
        let mut fonts = Fonts::new(&fixture.skin.fonts);
        menu.view(size, &mut fixture.ctx(), &mut fonts);
        let shape = menu.shape(size);
        assert!(main_apps(&fixture.ctx(), menu.room(&shape)).0.len() < 5);
        press(
            &mut menu,
            &[Key::Down, Key::Down, Key::Right, Key::Tab],
            &mut fixture,
        );
    }
}
