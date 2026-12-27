//! Barra de tareas.

use wlwm_config::Taskbar as Config;
use wlwm_theme::{Alignment, ClockAlign, Color};
use wlwm_ui::{Align, Label, Node};

use crate::{
    images::Symbol,
    tasks::Task,
    view::{Ctx, Msg, area, fill, text},
};

/// Un botón no se achica más que esto a cada lado de su ícono.
const LEAST_MARGIN: i32 = 4;
/// Entre un reloj alineado a la derecha y «Mostrar escritorio».
const CLOCK_MARGIN: f32 = 4.0;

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
    let buttons = fixed * metrics.button_width + metrics.task_margin;
    let before = metrics.margin + buttons;
    let after = metrics.clock_width + metrics.show_desktop_width;
    let room = (width - before - after).max(0);
    let least = metrics.icon_size + 2 * LEAST_MARGIN;
    let button = match i32::try_from(count) {
        Ok(count) if count > 0 => {
            (room / count - metrics.task_gap).clamp(least, metrics.button_width.max(least))
        }
        _ => metrics.button_width,
    };
    let used = buttons + (button + metrics.task_gap) * count as i32;
    let left = match metrics.alignment {
        Alignment::Left => metrics.margin,
        Alignment::Center => ((width - used) / 2).clamp(0, (width - after - used).max(0)),
    };
    Places {
        first: (left + buttons) as f32,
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

    if colors.taskbar_border.a > 0 {
        let line = Node::space(width as f32, 1.0).style(fill(colors.taskbar_border));
        children.push(((0.0, 0.0), line));
    }
    let mut system = vec![(Symbol::Start, Msg::ToggleStart, state.start_open)];
    if state.config.search {
        system.push((Symbol::Search, Msg::Search, false));
    }
    if state.config.task_view {
        system.push((Symbol::TaskView, Msg::TaskView, false));
    }
    let mut x = places.first - metrics.task_margin as f32 - side * system.len() as f32;
    for (symbol, msg, open) in system {
        let color = match symbol {
            Symbol::Start => colors.taskbar_start,
            _ => colors.taskbar_text,
        };
        let icon = ctx.symbol(symbol, metrics.symbol_size, color);
        let size = metrics.symbol_size as f32;
        let parts = vec![(((side - size) / 2.0, (height - size) / 2.0), icon)];
        let lit = open.then_some(colors.taskbar_button_open);
        children.push(((x, 0.0), button(parts, side, lit, ctx).on(msg)));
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
    let (align, space) = match metrics.clock_align {
        ClockAlign::Center => (Align::Center, 0.0),
        ClockAlign::Right => (Align::End, CLOCK_MARGIN),
    };
    let line = |content: &str| {
        let label = Label::new(content, colors.taskbar_text).align(align);
        text(label, clock_width - space, 16.0)
    };
    let (first, second) = metrics.clock_lines;
    let (first, second) = (first as f32 - 8.0, second as f32 - 8.0);
    let clock = area(
        clock_width,
        height,
        vec![((0.0, first), line(time)), ((0.0, second), line(date))],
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
        let color = if active {
            colors.taskbar_indicator
        } else {
            colors.taskbar_indicator_open
        };
        let mut style = fill(color);
        if mark.rounded {
            style.radius = thick / 2.0;
        }
        let mut piece = |x: f32, length: f32| {
            let node = Node::space(length.max(0.0), thick).style(style);
            children.push(((x, height - thick - mark.bottom as f32), node));
        };
        if mark.split && task.windows.len() > 1 && length > 16.0 {
            // Un corte cerca del final distingue a un grupo.
            piece(left, length - 6.0);
            piece(left + length - 5.0, 5.0);
        } else {
            piece(left, length);
        }
    }
    let lit = active.then_some(colors.taskbar_button_active);
    button(children, width, lit, ctx).on(Msg::Task(task.key.clone()))
}

/// Botón de todo el alto de la barra, con el fondo del tamaño que pide la skin. `lit` es el
/// color del que está en uso.
fn button(parts: Vec<((f32, f32), Node<Msg>)>, width: f32, lit: Option<Color>, ctx: &Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let height = metrics.height as f32;
    let (x, y) = (metrics.button_inset.0 as f32, metrics.button_inset.1 as f32);
    let back = Node::space((width - 2.0 * x).max(0.0), (height - 2.0 * y).max(0.0));
    let style = |color| fill(color).radius(ctx.skin.radius.control);
    let back = match lit {
        Some(color) => back.style(style(color)),
        None => back.hover(style(ctx.skin.colors.taskbar_button_hover)),
    };
    let children = std::iter::once(((x, y), back)).chain(parts).collect();
    area(width, height, children)
}
