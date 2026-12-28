//! Menús de clic derecho.

use wlwm_ui::{
    Node,
    menu::{self, Glyph, Row},
};

use crate::{
    bus::{
        dbusmenu::{Entry, Mark},
        tray,
    },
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
    pub enabled: bool,
    /// Elementos del menú que abre.
    pub submenu: Option<Vec<Item>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Icon {
    #[default]
    None,
    Symbol(Symbol),
    /// Ícono de una aplicación instalada.
    App(String),
    /// Ícono del tema.
    Named(&'static str),
    /// Lo que manda otro programa.
    Other(tray::Icon),
}

impl Item {
    pub fn new(label: impl Into<String>, msg: Msg) -> Self {
        Self {
            label: label.into(),
            icon: Icon::None,
            msg,
            separated: false,
            enabled: true,
            submenu: None,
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

    /// Con una marca, si está elegido.
    pub fn checked(self, on: bool) -> Self {
        if on { self.symbol(Symbol::Check) } else { self }
    }

    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Menu {
    pub items: Vec<Item>,
    /// Fila que abrió el menú de adelante.
    pub opened: Option<usize>,
    pub list: menu::Menu,
}

impl Menu {
    pub fn new(items: Vec<Item>) -> Self {
        let rows = items
            .iter()
            .map(|item| Row {
                separated: item.separated,
                enabled: item.enabled,
                submenu: item.submenu.is_some(),
                ..Row::new(item.label.as_str())
            })
            .collect();
        Self {
            items,
            opened: None,
            list: menu::Menu::new(rows),
        }
    }

    /// `level` es cuántos menús hay abiertos detrás.
    pub fn view(&self, level: usize, size: (i32, i32), ctx: &mut Ctx) -> Node<Msg> {
        let skin = ctx.skin;
        let color = |item: &Item| {
            if item.enabled {
                skin.colors.menu_text
            } else {
                skin.colors.menu_text_disabled
            }
        };
        let glyph = |index: usize, glyph: Glyph| {
            let item = self.items.get(index)?;
            if glyph == Glyph::Submenu {
                return Some(ctx.symbol(Symbol::Next, 16, color(item)));
            }
            match &item.icon {
                Icon::None => None,
                Icon::Symbol(symbol) => Some(ctx.symbol(*symbol, 16, color(item))),
                Icon::App(id) => Some(ctx.app_icon(Some(id), 16)),
                Icon::Named(name) => Some(ctx.named_icon(name, 16)),
                Icon::Other(icon) => Some(crate::tray::icon(icon, 16, color(item), ctx)),
            }
        };
        let mut colors = skin.colors;
        colors.menu_border = colors.panel_border;
        self.list.view(
            size,
            &skin.panel_menu,
            (&colors, &skin.radius),
            |index| Msg::MenuItem(level, index),
            glyph,
            Msg::Nothing,
        )
    }
}

/// Pasa el menú de otro programa a uno propio. Las líneas van con el elemento que las sigue.
pub fn from_entries(entries: &[Entry]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut separated = false;
    for entry in entries {
        if entry.separator {
            separated = true;
            continue;
        }
        let icon = match (entry.mark, &entry.icon) {
            (Mark::Check, _) => Icon::Symbol(Symbol::Check),
            (Mark::Radio, _) => Icon::Symbol(Symbol::Radio),
            (Mark::None, tray::Icon::None) => Icon::None,
            (Mark::None, icon) => Icon::Other(icon.clone()),
        };
        items.push(Item {
            label: entry.label.clone(),
            icon,
            msg: Msg::TrayMenu(entry.id),
            separated: std::mem::take(&mut separated),
            enabled: entry.enabled,
            submenu: entry.submenu.as_deref().map(from_entries),
        });
    }
    items
}
