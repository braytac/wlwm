//! Íconos de otros programas: clics, menús y dónde van.

use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use wlwm_ipc::{Relay, TrayIcon};

use super::{
    App,
    panels::{Content, Popup},
    system::Waiting,
};
use crate::{
    bus::{
        self,
        dbusmenu::Entry,
        tray::{Item, Request},
    },
    flyout::{Kind, Page},
    menu::{Item as MenuItem, Menu, from_entries},
    tray,
    view::Msg,
};

/// Menú de otro programa: el pedido, y dónde mostrarlo cuando llegue.
pub struct TrayMenu {
    key: String,
    output: WlOutput,
    at: (i32, i32),
    /// Lo último que mandó.
    items: Vec<MenuItem>,
}

/// Elemento de cada menú abierto que abrió al siguiente.
fn submenu<'a>(items: &'a [MenuItem], path: &[usize]) -> Option<&'a [MenuItem]> {
    path.iter().try_fold(items, |items, index| {
        items.get(*index).and_then(|item| item.submenu.as_deref())
    })
}

impl App {
    fn ask_tray(&self, request: Request) {
        self.bus.ask(bus::Request::Tray(request));
    }

    pub fn tray_changed(&mut self, items: Vec<Item>) {
        self.model.system.tray = items;
        if let Some(menu) = &self.tray_menu
            && !self.model.system.tray.iter().any(|item| item.key == menu.key)
        {
            self.close_menu();
        }
        self.redraw_bars();
        // Si no queda ninguno oculto, el panel no tiene nada.
        let (_, hidden) = self.model.system.split_tray(&self.model.store.tray_shown);
        let empty = hidden.is_empty() && self.input.dragged_icon().is_none();
        self.popups.retain_mut(|popup| match &popup.content {
            Content::Flyout(flyout) if flyout.kind == Kind::Hidden => {
                popup.panel.dirty = true;
                !empty
            }
            _ => true,
        });
    }

    /// Dónde está un ícono: monitor y punto en la pantalla.
    fn icon_place(&self, key: &str) -> Option<(WlOutput, (i32, i32))> {
        let msg = Msg::TrayIcon(key.to_owned());
        let popup = self.popups.iter().find_map(|popup| {
            let rect = popup.panel.surface.scene().place_of(&msg)?;
            Some((popup.output.clone(), popup.origin, rect))
        });
        // Está en la barra de todos los monitores: vale la que se está usando.
        let (output, origin, rect) = popup.or_else(|| {
            let output = self.current_output()?;
            let bar = self.bars.iter().find(|bar| bar.output == output)?;
            let rect = bar.panel.surface.scene().place_of(&msg)?;
            let top = self.room(&output).1;
            Some((output, (0, top), rect))
        })?;
        Some((output, (origin.0 + rect.x as i32, origin.1 + rect.y as i32)))
    }

    /// Clic izquierdo, o central si no es `main`.
    pub fn click_tray(&mut self, key: &str, main: bool) {
        let item = self.model.system.tray.iter().find(|item| item.key == key);
        if main && item.is_some_and(|item| item.is_menu && item.menu.is_some()) {
            return self.open_tray_menu(key);
        }
        let Some((_, at)) = self.icon_place(key) else {
            return;
        };
        self.with_permission(Waiting::Tray(key.to_owned(), main, at));
        self.close_popups();
    }

    pub fn open_tray_menu(&mut self, key: &str) {
        let Some((output, at)) = self.icon_place(key) else {
            return;
        };
        self.close_menu();
        self.tray_menu = Some(TrayMenu {
            key: key.to_owned(),
            output,
            at,
            items: Vec::new(),
        });
        let key = key.to_owned();
        self.ask_tray(Request::OpenMenu { key, at });
    }

    pub fn show_tray_menu(&mut self, key: &str, entries: &[Entry]) {
        if entries.is_empty() {
            // El programa no aceptó el clic: solo tiene menú.
            return self.open_tray_menu(key);
        }
        let items = from_entries(entries);
        let Some(menu) = self.tray_menu.as_mut().filter(|menu| menu.key == key) else {
            return;
        };
        menu.items = items.clone();
        let (output, at) = (menu.output.clone(), menu.at);
        if self.menus().next().is_none() {
            return self.show_menu(Menu::new(items), &output, at, true);
        }
        // Ya estaba abierto y cambió algo: los menús que siguen existiendo quedan donde están.
        let path = self.menu_path();
        let metrics = self.model.skin.panel_menu;
        let mut level = 0;
        let fonts = &mut self.fonts;
        self.popups.retain_mut(|popup| {
            let Content::Menu(menu) = &mut popup.content else {
                return true;
            };
            let shown = submenu(&items, path.get(..level).unwrap_or_default());
            level += 1;
            let Some(items) = shown.filter(|items| !items.is_empty()) else {
                return false;
            };
            let selected = menu.list.selected.filter(|index| *index < items.len());
            let (opened, room) = (menu.opened, menu.list.room);
            *menu = Menu::new(items.to_vec());
            menu.list.room = room;
            menu.list.selected = selected;
            menu.opened = opened;
            let size = menu.list.size(&metrics, fonts);
            // Crece hacia arriba, como cuando se abrió.
            let origin = (popup.origin.0, popup.origin.1 + popup.size.1 - size.1);
            popup.place(origin, size);
            popup.panel.dirty = true;
            true
        });
    }

    /// Filas que abrieron cada menú, desde el primero.
    fn menu_path(&self) -> Vec<usize> {
        self.menus().map_while(|menu| menu.opened).collect()
    }

    /// Abre el menú de una fila del menú `level`, en lugar de los que tenía adelante.
    pub fn open_submenu(&mut self, level: usize, index: usize, keyboard: bool) {
        let mut found = None;
        let mut seen = 0;
        self.popups.retain_mut(|popup| {
            let Content::Menu(menu) = &mut popup.content else {
                return true;
            };
            seen += 1;
            if seen == level + 1 {
                menu.opened = Some(index);
                let item = menu.items.get(index);
                let top = menu.list.top_of(index, &self.model.skin.panel_menu);
                found = item.map(|item| {
                    let items = item.submenu.clone().unwrap_or_default();
                    (
                        item.msg.clone(),
                        items,
                        popup.output.clone(),
                        popup.origin,
                        popup.size,
                        top,
                    )
                });
            }
            seen <= level + 1
        });
        let Some((msg, items, output, origin, size, top)) = found else {
            return;
        };
        if let (Msg::TrayMenu(id), Some(menu)) = (msg, &self.tray_menu) {
            let key = menu.key.clone();
            self.ask_tray(Request::OpenSubmenu { key, id });
        }
        if items.is_empty() {
            return;
        }
        let mut menu = Menu::new(items);
        if keyboard {
            menu.list.step(true);
        }
        menu.list.room = self.room(&output).1;
        let metrics = &self.model.skin.panel_menu;
        let wide = menu.list.size(metrics, &mut self.fonts).0;
        let right = origin.0 + size.0 - 4;
        // Sin lugar a la derecha, va a la izquierda.
        let x = if right + wide > self.room(&output).0 {
            origin.0 - wide + 4
        } else {
            right
        };
        let y = origin.1 + top - metrics.padding_y;
        self.show_menu(menu, &output, (x, y), false);
    }

    /// Cierra los menús que salieron del menú `level`.
    pub fn close_submenus(&mut self, level: usize) {
        let mut seen = 0;
        self.popups.retain_mut(|popup| {
            let Content::Menu(menu) = &mut popup.content else {
                return true;
            };
            seen += 1;
            if seen == level + 1 {
                menu.opened = None;
            }
            seen <= level + 1
        });
    }

    pub fn click_tray_menu(&mut self, id: i32) {
        if let Some(menu) = &self.tray_menu {
            let key = menu.key.clone();
            self.ask_tray(Request::ClickMenu { key, id, time: 0 });
        }
    }

    pub fn forget_tray_menu(&mut self) {
        if self.tray_menu.take().is_some() {
            self.ask_tray(Request::CloseMenu);
        }
    }

    pub fn scroll_tray(&self, key: String, steps: i32) {
        let vertical = true;
        self.ask_tray(Request::Scroll { key, steps, vertical });
    }

    /// Empieza a llevar un ícono de un lado a otro.
    pub fn start_icon_drag(&mut self, key: &str, output: &WlOutput) {
        let item = self.model.system.tray.iter().find(|item| item.key == key);
        let Some(icon) = item.map(|item| tray::shown_icon(item, &self.model.skin.themes.icons)) else {
            return;
        };
        self.stop_hovering();
        if self.flyout().is_none_or(|flyout| flyout.kind != Kind::Hidden) {
            self.open_flyout(Kind::Hidden, Page::Main, output);
        }
        self.show_drag(icon, output);
    }

    /// Pedidos del panel de control.
    pub fn relayed(&mut self, relay: Relay) {
        match relay {
            Relay::AskTray => {}
            Relay::ShowTray { id, shown } => self.edit_store(|store| {
                store.tray_shown.retain(|other| *other != id);
                if shown {
                    store.tray_shown.push(id);
                }
            }),
            // Es lo que contesta la barra.
            Relay::Tray(_) => return,
        }
        let shown = &self.model.store.tray_shown;
        let mut icons: Vec<TrayIcon> = Vec::new();
        for item in &self.model.system.tray {
            if icons.iter().all(|icon| icon.id != item.id) {
                icons.push(TrayIcon {
                    id: item.id.clone(),
                    title: item.title.clone(),
                    shown: shown.contains(&item.id),
                });
            }
        }
        self.tell(&wlwm_ipc::Request::Relay(Relay::Tray(icons)));
        self.redraw_bars();
    }

    /// Suelta un ícono en `at`, en la pantalla de `output`.
    pub fn drop_icon(&mut self, key: &str, output: &WlOutput, at: (i32, i32)) {
        self.floating
            .retain(|popup| !matches!(popup.content, Content::Drag(_)));
        let item = self.model.system.tray.iter().find(|item| item.key == key);
        let Some(id) = item.map(|item| item.id.clone()) else {
            return;
        };
        let inside = |popup: &Popup| {
            let (x, y) = (at.0 - popup.origin.0, at.1 - popup.origin.1);
            (0..popup.size.0).contains(&x) && (0..popup.size.1).contains(&y)
        };
        let hidden = self.popups.iter().any(|popup| {
            let hidden = matches!(&popup.content, Content::Flyout(flyout) if flyout.kind == Kind::Hidden);
            hidden && inside(popup)
        });
        if hidden {
            self.edit_store(|store| store.tray_shown.retain(|other| *other != id));
        } else if at.1 >= self.room(output).1 {
            let before = self.icon_before(output, at.0);
            self.edit_store(|store| {
                store.tray_shown.retain(|other| *other != id);
                let place = before.and_then(|next| store.tray_shown.iter().position(|other| *other == next));
                store
                    .tray_shown
                    .insert(place.unwrap_or(store.tray_shown.len()), id);
            });
        }
        self.close_popups();
    }

    /// Ícono a la vista que queda a la derecha de `x` en la barra.
    fn icon_before(&mut self, output: &WlOutput, x: i32) -> Option<String> {
        let width = self.room(output).0;
        let ctx = self.model.ctx();
        let mut left = width - ctx.skin.taskbar.show_desktop_width - tray::width(&ctx);
        for part in tray::parts(&ctx) {
            if let Msg::TrayIcon(key) = &part.msg
                && x < left + part.width / 2
            {
                let item = ctx.system.tray.iter().find(|item| item.key == *key)?;
                return Some(item.id.clone());
            }
            left += part.width;
        }
        None
    }
}
