//! Búsqueda dentro del menú inicio: lo escrito, los resultados y el detalle del elegido.

use wlwm_ui::{Align, Label, Node};

use super::{Key, Outcome, common::launch};
use crate::{
    field::Field,
    images::Symbol,
    search::search,
    view::{Ctx, Msg, area, fill, text},
};

const MAX_RESULTS: usize = 12;

#[derive(Debug, Default)]
pub struct Finder {
    pub field: Field,
    /// Se pidió buscar sin haber escrito nada.
    pub asked: bool,
    results: Vec<String>,
    selected: usize,
}

impl Finder {
    pub fn active(&self) -> bool {
        self.asked || !self.field.is_empty()
    }

    pub fn selected(&self) -> Option<Msg> {
        self.results.get(self.selected).map(|id| launch(id))
    }

    /// Los resultados y cuál está elegido.
    pub fn results(&self) -> (&[String], usize) {
        (&self.results, self.selected)
    }

    pub fn insert(&mut self, text: &str, ctx: &Ctx) {
        // Un espacio solo no busca nada.
        if self.active() || !text.trim().is_empty() {
            self.field.insert(text);
            self.update(ctx);
        }
    }

    /// Con la búsqueda activa, todas las teclas son para ella.
    pub fn key(&mut self, key: Key, ctx: &Ctx) -> Outcome {
        let last = self.results.len().saturating_sub(1);
        match key {
            Key::Down => self.selected = (self.selected + 1).min(last),
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Enter => return self.selected().map_or(Outcome::Nothing, Outcome::Do),
            Key::Escape if self.asked => return Outcome::Close,
            Key::Escape => *self = Self::default(),
            key => {
                if let Some(edit) = key.edit() {
                    self.field.edit(edit);
                    if matches!(key, Key::Backspace | Key::Delete) {
                        self.update(ctx);
                    }
                }
            }
        }
        Outcome::Nothing
    }

    fn update(&mut self, ctx: &Ctx) {
        self.results = search(&self.field.text(), ctx.catalog, &ctx.store.usage);
        self.results.truncate(MAX_RESULTS);
        self.selected = 0;
    }

    /// Los resultados y, a la derecha, el detalle del elegido.
    pub fn view(&self, (width, height): (f32, f32), ctx: &mut Ctx) -> Node<Msg> {
        let (colors, radius) = (ctx.skin.colors, ctx.skin.radius.control);
        let texts = &ctx.texts.start;
        // El ancho de Windows, o su proporción si el menú es más angosto.
        let list = (width * 0.44).round().min(343.0);
        let mut children = Vec::new();
        let header = |content: &str| Label::new(content, colors.panel_text).bold();
        let mut y = 8.0;
        for (index, id) in self.results.iter().enumerate() {
            match index {
                0 => {
                    children.push(((11.0, y), text(header(&texts.best), list, 24.0)));
                    y += 24.0;
                }
                1 => {
                    children.push(((11.0, y), text(header(&texts.apps), list, 32.0)));
                    y += 32.0;
                }
                _ => {}
            }
            let (row, size) = if index == 0 { (64.0, 32) } else { (36.0, 16) };
            if y + row > height {
                break;
            }
            let name = ctx.catalog.apps.get(id).map_or("", |entry| entry.name.as_str());
            let label = |content: &str, color, size| Label::new(content, color).size(size);
            let mut parts = vec![((11.0, (row - size as f32) / 2.0), ctx.app_icon(Some(id), size))];
            let left = 22.0 + size as f32;
            if index == 0 {
                let kind = label(&texts.app, colors.panel_text_secondary, 12);
                parts.push((
                    (left, 12.0),
                    text(label(name, colors.panel_text, 14), list - left, 20.0),
                ));
                parts.push(((left, 34.0), text(kind, list - left, 16.0)));
            } else {
                parts.push((
                    (left, 0.0),
                    text(label(name, colors.panel_text, 14), list - left, row),
                ));
            }
            let mut node = area(list, row, parts)
                .hover(fill(colors.row_hover).radius(radius))
                .on(launch(id));
            if index == self.selected {
                node = node.style(fill(colors.row_selected).radius(radius));
            }
            children.push(((0.0, y), node));
            y += row;
        }
        if self.results.is_empty() {
            let message = if self.field.is_empty() {
                &texts.hint
            } else {
                &texts.nothing
            };
            let label = Label::new(message.as_str(), colors.panel_text).size(14);
            children.push(((11.0, 12.0), text(label, list, 24.0)));
        }
        if let Some(id) = self.results.get(self.selected) {
            let card = self.view_card(id, (width - list - 24.0, height - 24.0), ctx);
            children.push(((list + 12.0, 12.0), card));
        }
        area(width, height, children)
    }

    /// Detalle del resultado elegido, con sus acciones.
    fn view_card(&self, id: &str, (width, height): (f32, f32), ctx: &mut Ctx) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let Some(entry) = ctx.catalog.apps.get(id) else {
            return Node::space(width, height);
        };
        let texts = ctx.texts;
        let centered =
            |content: &str, color, size| Label::new(content, color).size(size).align(Align::Center);
        let kind = centered(&texts.start.app, colors.panel_text_secondary, 12);
        let mut children = vec![
            (((width - 64.0) / 2.0, 20.0), ctx.app_icon(Some(id), 64)),
            (
                (8.0, 96.0),
                text(centered(&entry.name, colors.panel_text, 18), width - 16.0, 28.0),
            ),
            ((8.0, 126.0), text(kind, width - 16.0, 20.0)),
            (
                (0.0, 172.0),
                Node::space(width, 1.0).style(fill(colors.panel_border)),
            ),
        ];
        let pinned = ctx.store.taskbar.iter().any(|pin| pin == id);
        let (start_symbol, start_label, start_msg) = if ctx.store.is_pinned_to_start(id) {
            (
                Symbol::Unpin,
                &texts.menu.unpin_start,
                Msg::UnpinFromStart(id.into()),
            )
        } else {
            (Symbol::Pin, &texts.menu.pin_start, Msg::PinToStart(id.into()))
        };
        let (bar_symbol, bar_label) = if pinned {
            (Symbol::Unpin, &texts.menu.unpin_taskbar)
        } else {
            (Symbol::Pin, &texts.menu.pin_taskbar)
        };
        let mut rows = vec![
            (Symbol::Open, texts.menu.open.clone(), launch(id)),
            (start_symbol, start_label.clone(), start_msg),
            (bar_symbol, bar_label.clone(), Msg::ToggleTaskbarPin(id.into())),
        ];
        rows.extend(entry.actions.iter().map(|action| {
            let msg = Msg::Launch {
                app: id.to_owned(),
                action: Some(action.id.clone()),
            };
            (Symbol::App, action.name.clone(), msg)
        }));
        let mut y = 180.0;
        for (symbol, label, msg) in rows {
            if y + 32.0 > height {
                break;
            }
            let icon = ctx.symbol(symbol, 16, colors.panel_text);
            let label = Label::new(label, colors.panel_text);
            let row = area(
                width,
                32.0,
                vec![
                    ((24.0, 8.0), icon),
                    ((52.0, 0.0), text(label, width - 60.0, 32.0)),
                ],
            )
            .hover(fill(colors.row_hover).radius(ctx.skin.radius.control))
            .on(msg);
            children.push(((0.0, y), row));
            y += 32.0;
        }
        area(width, height, children).style(fill(colors.search_card).radius(ctx.skin.radius.panel))
    }
}
