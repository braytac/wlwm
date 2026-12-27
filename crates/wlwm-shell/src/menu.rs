//! Menús de clic derecho.

use wlwm_ui::{Border, Fonts, Label, Node, Style};

use crate::{
    images::Symbol,
    view::{Ctx, Msg, area, fill, text},
};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    pub icon: Icon,
    pub msg: Msg,
    /// Lleva una línea antes.
    pub separated: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Icon {
    #[default]
    None,
    Symbol(Symbol),
    /// Ícono de una aplicación instalada.
    App(String),
}

impl Item {
    pub fn new(label: impl Into<String>, msg: Msg) -> Self {
        Self {
            label: label.into(),
            icon: Icon::None,
            msg,
            separated: false,
        }
    }

    pub fn symbol(mut self, symbol: Symbol) -> Self {
        self.icon = Icon::Symbol(symbol);
        self
    }

    pub fn app(mut self, id: &str) -> Self {
        self.icon = Icon::App(id.to_owned());
        self
    }

    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Menu {
    pub items: Vec<Item>,
    /// Elegido con el teclado o con el puntero.
    pub selected: Option<usize>,
}

impl Menu {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items,
            selected: None,
        }
    }

    pub fn step(&mut self, forward: bool) {
        let count = self.items.len();
        if count > 0 {
            self.selected = Some(match self.selected {
                Some(index) => (index + if forward { 1 } else { count - 1 }) % count,
                None if forward => 0,
                None => count - 1,
            });
        }
    }

    pub fn size(&self, ctx: &Ctx, fonts: &mut Fonts) -> (i32, i32) {
        let metrics = &ctx.skin.context_menu;
        let color = ctx.skin.colors.menu_text;
        let widest = self
            .items
            .iter()
            .map(|item| fonts.measure(&Label::new(item.label.as_str(), color), 400.0).0 as i32)
            .max()
            .unwrap_or(0);
        let separators = self.items.iter().filter(|item| item.separated).count() as i32;
        let rows = metrics.row_height * self.items.len() as i32 + metrics.separator_height * separators;
        let width = (metrics.text_margin + widest + 24).max(metrics.width);
        (width, rows + 2 * metrics.padding_y)
    }

    pub fn view(&self, (width, height): (i32, i32), ctx: &mut Ctx) -> Node<Msg> {
        let metrics = ctx.skin.context_menu;
        let colors = ctx.skin.colors;
        let (row, margin) = (metrics.row_height as f32, metrics.text_margin as f32);
        let inner = width as f32 - 2.0;
        let mut y = metrics.padding_y as f32;
        let mut children = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if item.separated {
                let gap = metrics.separator_height as f32;
                let line = Node::space(inner - margin, 1.0).style(fill(colors.menu_border));
                children.push(((margin, y + (gap / 2.0).floor()), line));
                y += gap;
            }
            let label = Label::new(item.label.as_str(), colors.menu_text);
            let mut parts = vec![((margin - 1.0, 0.0), text(label, inner - margin, row))];
            let icon = match &item.icon {
                Icon::None => None,
                Icon::Symbol(symbol) => Some(ctx.symbol(*symbol, 16, colors.menu_text)),
                Icon::App(id) => Some(ctx.app_icon(Some(id), 16)),
            };
            if let Some(icon) = icon {
                let place = (((margin - 16.0) / 2.0).floor(), (row - 16.0) / 2.0);
                parts.push((place, icon));
            }
            let mut node = area(inner, row, parts)
                .hover(fill(colors.menu_row_hover))
                .on(Msg::MenuItem(index));
            if self.selected == Some(index) {
                node = node.style(fill(colors.menu_row_hover));
            }
            children.push(((1.0, y), node));
            y += row;
        }
        area(width as f32, height as f32, children)
            .style(Style {
                fill: Some(colors.menu_background),
                border: Some(Border {
                    width: 1.0,
                    color: colors.menu_border,
                }),
            })
            .on(Msg::Nothing)
    }
}
