//! Barra de tareas.

use wlwm_config::Taskbar as Config;
use wlwm_theme::Alignment;
use wlwm_ui::{Align, Label, Node};

use crate::{
    images::Symbol,
    tasks::Task,
    view::{Ctx, Msg, area, fill, text},
};

/// Un botón no se achica más que esto a cada lado de su ícono.
const LEAST_MARGIN: i32 = 4;

pub struct State<'a> {
    pub tasks: &'a [Task],
    /// Hora y fecha.
    pub clock: &'a (String, String),
    pub start_open: bool,
    pub config: &'a Config,
    /// Botón que se está arrastrando y cuánto se corrió.
    pub dragged: Option<(&'a str, f32)>,
}

/// Lugar de los botones de programas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Places {
    /// Dónde empieza el primero.
    pub first: f32,
    pub width: f32,
    /// Del comienzo de uno al del siguiente.
    pub step: f32,
}

/// Reparte `count` botones de programas en una barra de `width`.
pub fn places(width: i32, count: usize, ctx: &Ctx, config: &Config) -> Places {
    let metrics = &ctx.skin.taskbar;
    let fixed = 1 + i32::from(config.search) + i32::from(config.task_view);
    let before = fixed * metrics.button_width + metrics.task_margin;
    let after = metrics.clock_width + metrics.show_desktop_width;
    let room = (width - before - after).max(0);
    let least = metrics.icon_size + 2 * LEAST_MARGIN;
    let button = match i32::try_from(count) {
        Ok(count) if count > 0 => {
            (room / count - metrics.task_gap).clamp(least, metrics.button_width.max(least))
        }
        _ => metrics.button_width,
    };
    let used = before + (button + metrics.task_gap) * count as i32;
    let left = match metrics.alignment {
        Alignment::Left => 0,
        Alignment::Center => ((width - used) / 2).clamp(0, (width - after - used).max(0)),
    };
    Places {
        first: (left + before) as f32,
        width: button as f32,
        step: (button + metrics.task_gap) as f32,
    }
}

pub fn view(width: i32, state: &State, ctx: &mut Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let colors = ctx.skin.colors;
    let (height, side) = (metrics.height as f32, metrics.button_width as f32);
    let places = places(width, state.tasks.len(), ctx, state.config);
    let limit = (width - metrics.clock_width - metrics.show_desktop_width) as f32;
    let mut children = Vec::new();

    let mut system = vec![(Symbol::Start, Msg::ToggleStart, state.start_open)];
    if state.config.search {
        system.push((Symbol::Search, Msg::Search, false));
    }
    if state.config.task_view {
        system.push((Symbol::TaskView, Msg::TaskView, false));
    }
    let mut x = places.first - metrics.task_margin as f32 - side * system.len() as f32;
    for (symbol, msg, open) in system {
        let icon = ctx.symbol(symbol, 16, colors.taskbar_text);
        let mut node = area(
            side,
            height,
            vec![(((side - 16.0) / 2.0, (height - 16.0) / 2.0), icon)],
        )
        .hover(fill(colors.taskbar_button_hover))
        .on(msg);
        if open {
            let style = fill(colors.taskbar_button_open);
            node = node.style(style).hover(style);
        }
        children.push(((x, 0.0), node));
        x += side;
    }

    let mut dragged = None;
    for (index, task) in state.tasks.iter().enumerate() {
        let x = places.first + places.step * index as f32;
        if x + places.width > limit {
            break;
        }
        // Con el menú abierto, ninguna ventana se muestra en uso.
        let active = task.active() && !state.start_open;
        let node = task_button(task, active, places.width, ctx);
        match state.dragged {
            Some((key, shift)) if key == task.key => dragged = Some(((x + shift, 0.0), node)),
            _ => children.push(((x, 0.0), node)),
        }
    }
    // El que se arrastra pasa por encima de los demás.
    children.extend(dragged);

    let (time, date) = state.clock;
    let clock_width = metrics.clock_width as f32;
    let line = |content: &str| {
        let label = Label::new(content, colors.taskbar_text).align(Align::Center);
        text(label, clock_width, 16.0)
    };
    let top = (height - 36.0) / 2.0;
    let clock = area(
        clock_width,
        height,
        vec![((0.0, top + 1.0), line(time)), ((0.0, top + 21.0), line(date))],
    );
    children.push(((limit, 0.0), clock));

    let corner = metrics.show_desktop_width as f32;
    let edge = Node::space(1.0, height).style(fill(colors.taskbar_separator));
    let desktop = area(corner, height, vec![((0.0, 0.0), edge)])
        .hover(fill(colors.taskbar_button_hover))
        .on(Msg::ShowDesktop);
    children.push(((width as f32 - corner, 0.0), desktop));

    area(width as f32, height, children).style(fill(colors.taskbar_background))
}

fn task_button(task: &Task, active: bool, width: f32, ctx: &mut Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let colors = ctx.skin.colors;
    let (height, size) = (metrics.height as f32, metrics.icon_size as f32);
    let icon = ctx.app_icon(task.known.then_some(&task.key), metrics.icon_size);
    let mut children = vec![(((width - size) / 2.0, (height - size) / 2.0), icon)];

    if !task.windows.is_empty() {
        let mark = metrics.indicator;
        let length = if active {
            mark.active_width
        } else {
            mark.open_width
        };
        // Con el botón achicado, la marca también se achica.
        let length = (length as f32 - (metrics.button_width as f32 - width)).max(0.0);
        let (left, thick) = ((width - length) / 2.0, mark.height as f32);
        let mut piece = |x: f32, length: f32| {
            let node = Node::space(length.max(0.0), thick).style(fill(colors.taskbar_indicator));
            children.push(((x, height - thick), node));
        };
        if task.windows.len() > 1 && length > 16.0 {
            // Un corte cerca del final distingue a un grupo.
            piece(left, length - 6.0);
            piece(left + length - 5.0, 5.0);
        } else {
            piece(left, length);
        }
    }
    let mut node = area(width, height, children)
        .hover(fill(colors.taskbar_button_hover))
        .on(Msg::Task(task.key.clone()));
    if active {
        let style = fill(colors.taskbar_button_active);
        node = node.style(style).hover(style);
    }
    node
}
