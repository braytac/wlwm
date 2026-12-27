//! Lo que aparece al dejar el puntero sobre un botón de la barra: las ventanas o un nombre.

use wlwm_ui::{Align, Fonts, Label, Node, Style};

use crate::{
    images::Symbol,
    tasks::Task,
    view::{Ctx, Msg, area, fill, text},
};

const TITLE: i32 = 32;
const ROW: i32 = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum Hover {
    Tip(String),
    Task(Task),
}

/// Lugar que el compositor llena con una ventana: su número y `x, y, ancho, alto`.
pub type Slot = (u32, [i32; 4]);

impl Hover {
    /// Con muchas ventanas no hay lugar para las miniaturas y queda una lista.
    fn is_list(&self, room: i32, ctx: &Ctx) -> bool {
        match self {
            Self::Tip(_) => false,
            Self::Task(task) => ctx.skin.taskbar.preview.width * task.windows.len() as i32 > room,
        }
    }

    pub fn size(&self, room: (i32, i32), ctx: &Ctx, fonts: &mut Fonts) -> (i32, i32) {
        let preview = ctx.skin.taskbar.preview;
        match self {
            Self::Tip(tip) => {
                let label = Label::new(tip.as_str(), ctx.skin.colors.menu_text);
                (fonts.measure(&label, 400.0).0.ceil() as i32 + 18, 26)
            }
            Self::Task(task) if self.is_list(room.0, ctx) => {
                let rows = (task.windows.len() as i32).min(room.1 / ROW).max(1);
                (preview.width.min(room.0), rows * ROW)
            }
            Self::Task(task) => {
                let height = TITLE + preview.height + preview.padding;
                (preview.width * task.windows.len().max(1) as i32, height)
            }
        }
    }

    pub fn slots(&self, room: i32, ctx: &Ctx) -> Vec<Slot> {
        let preview = ctx.skin.taskbar.preview;
        match self {
            Self::Task(task) if !self.is_list(room, ctx) => (0..)
                .zip(&task.windows)
                .map(|(index, window)| {
                    let x = preview.width * index + preview.padding;
                    let width = preview.width - 2 * preview.padding;
                    (window.id, [x, TITLE, width, preview.height])
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn view(&self, (width, height): (i32, i32), room: i32, ctx: &mut Ctx) -> Node<Msg> {
        let (colors, radius) = (ctx.skin.colors, ctx.skin.radius);
        let (full, tall) = (width as f32, height as f32);
        let task = match self {
            Self::Tip(tip) => {
                let label = Label::new(tip.as_str(), colors.menu_text).align(Align::Center);
                return area(full, tall, vec![((0.0, 0.0), text(label, full, tall))]).style(
                    Style::fill(colors.menu_background)
                        .border(1.0, colors.menu_border)
                        .radius(radius.control),
                );
            }
            Self::Task(task) => task,
        };
        let list = self.is_list(room, ctx);
        let preview = ctx.skin.taskbar.preview;
        let (cell_width, cell_height) = if list {
            (width, ROW)
        } else {
            (preview.width, height)
        };
        let (cell, line) = (cell_width as f32, if list { ROW } else { TITLE } as f32);
        let mut children = Vec::new();
        for (index, window) in (0..).zip(&task.windows) {
            let (x, y) = if list {
                (0, index * ROW)
            } else {
                (index * cell_width, 0)
            };
            if y + cell_height > height {
                break;
            }
            let icon = ctx.app_icon(task.known.then_some(&task.key), 16);
            let title = Label::new(window.title.as_str(), colors.taskbar_text);
            let close = ctx.symbol(Symbol::Close, 10, colors.taskbar_text);
            let close = area(line, line, vec![((11.0, 11.0), close)])
                .hover(fill(colors.close_button_hover).radius(radius.control))
                .on(Msg::Close(vec![window.id]));
            let parts = vec![
                ((8.0, 8.0), icon),
                ((30.0, 0.0), text(title, cell - 32.0 - line, line)),
                ((cell - line, 0.0), close),
            ];
            let mut card = area(cell, cell_height as f32, parts)
                .hover(fill(colors.taskbar_button_hover).radius(radius.panel))
                .on(Msg::Activate(window.id));
            if window.active {
                card = card.style(fill(colors.taskbar_button_active).radius(radius.panel));
            }
            children.push(((x as f32, y as f32), card));
        }
        area(full, tall, children)
            .style(fill(colors.taskbar_background).radius(radius.panel))
            .on(Msg::Nothing)
    }
}
