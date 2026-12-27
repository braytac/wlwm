//! Menús de clic derecho.

use wlwm_ui::{
    Node,
    menu::{self, Row},
};

use crate::{
    images::Symbol,
    view::{Ctx, Msg},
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
    pub list: menu::Menu,
}

impl Menu {
    pub fn new(items: Vec<Item>) -> Self {
        let rows = items
            .iter()
            .map(|item| Row {
                label: item.label.clone(),
                separated: item.separated,
            })
            .collect();
        Self {
            items,
            list: menu::Menu::new(rows),
        }
    }

    pub fn view(&self, size: (i32, i32), ctx: &mut Ctx) -> Node<Msg> {
        let skin = ctx.skin;
        let icon = |index: usize| match &self.items.get(index)?.icon {
            Icon::None => None,
            Icon::Symbol(symbol) => Some(ctx.symbol(*symbol, 16, skin.colors.menu_text)),
            Icon::App(id) => Some(ctx.app_icon(Some(id), 16)),
        };
        let mut colors = skin.colors;
        colors.menu_border = colors.panel_border;
        self.list.view(
            size,
            &skin.panel_menu,
            &colors,
            &skin.radius,
            Msg::MenuItem,
            icon,
            Msg::Nothing,
        )
    }
}
