//! Barra de tareas.

use wlwm_config::Taskbar as Config;
use wlwm_theme::{Alignment, Fill};
use wlwm_ui::{Align, Image, Label, Node, Style};

use crate::{
    flyout::Kind,
    images::{LOGO, Symbol},
    tasks::Task,
    tray,
    view::{Ctx, Msg, area, fill, image, text},
};

/// Un botón no se achica más que esto a cada lado de su ícono.
const LEAST_MARGIN: i32 = 4;

pub struct State<'a> {
    pub tasks: &'a [Task],
    /// Hora y fecha.
    pub clock: &'a (String, String),
    pub start_open: bool,
    /// Panel abierto de los que están junto al reloj.
    pub open: Option<Kind>,
    pub config: &'a Config,
    /// Botón que se está arrastrando y cuánto se corrió.
    pub dragged: Option<(&'a str, f32)>,
}

/// Entre el borde de un botón con título, su ícono y su texto.
const LABEL_MARGIN: f32 = 7.0;

/// Lugar de los botones de programas.
#[derive(Debug, Clone, PartialEq)]
pub struct Places {
    /// Dónde empieza el botón inicio.
    pub start: f32,
    /// Dónde empieza el primero.
    pub first: f32,
    /// Ancho de cada uno. Los que llevan título son más anchos que un anclado cerrado.
    pub widths: Vec<f32>,
    pub gap: f32,
}

impl Places {
    /// Dónde empieza cada botón.
    pub fn lefts(&self) -> impl Iterator<Item = f32> {
        self.widths.iter().scan(self.first, |next, width| {
            let left = *next;
            *next += width + self.gap;
            Some(left)
        })
    }

    /// Cuántos lugares se corre el botón `from` si se lo arrastra `shift`.
    pub fn steps(&self, from: usize, shift: f32) -> isize {
        let Some(left) = self.lefts().nth(from) else {
            return 0;
        };
        let own = self.widths[from];
        let center = left + shift + own / 2.0;
        // Pasa a otro cuando su centro cruza el del vecino.
        let others = self.lefts().zip(&self.widths).enumerate();
        let before = others.filter(|(index, (left, width))| *index != from && left + *width / 2.0 < center);
        before.count() as isize - from as isize
    }
}

/// Botones del sistema que muestra la skin, además del de inicio.
fn extra_buttons(config: &Config, ctx: &Ctx) -> impl Iterator<Item = (Symbol, Msg)> {
    let shown = ctx.skin.taskbar.extra_buttons;
    [
        (config.search, Symbol::Search, Msg::Search),
        (config.task_view, Symbol::TaskView, Msg::TaskView),
    ]
    .into_iter()
    .filter_map(move |(wanted, symbol, msg)| (wanted && shown).then_some((symbol, msg)))
}

/// Reparte los botones de `tasks` en una barra de `width`.
pub fn places(width: i32, tasks: &[Task], ctx: &Ctx, config: &Config) -> Places {
    let metrics = &ctx.skin.taskbar;
    let start = metrics.start.map_or(metrics.button_width, |start| start.width);
    let extra = extra_buttons(config, ctx).count() as i32;
    let buttons = start + extra * metrics.button_width + metrics.task_margin;
    let before = metrics.margin + buttons;
    let after = tray::width(ctx) + metrics.show_desktop_width;
    let room = (width - before - after).max(0);
    let least = metrics.icon_size + 2 * LEAST_MARGIN;
    let wide = |task: &Task| metrics.label_width > 0 && !task.windows.is_empty();
    // Primero se achican los que llevan título.
    let count = tasks.len() as i32;
    let wides = tasks.iter().filter(|task| wide(task)).count() as i32;
    let fit = |room: i32, count: i32, most: i32| match count {
        0 => most,
        count => (room / count - metrics.task_gap).clamp(least, most.max(least)),
    };
    let small = fit(room, count, metrics.button_width);
    let narrow = (count - wides) * (small + metrics.task_gap);
    let large = fit(
        room - narrow,
        wides,
        metrics.label_width.max(metrics.button_width),
    )
    .max(small);
    let widths: Vec<i32> = tasks
        .iter()
        .map(|task| if wide(task) { large } else { small })
        .collect();
    let used = buttons + widths.iter().map(|width| width + metrics.task_gap).sum::<i32>();
    let left = match metrics.alignment {
        Alignment::Left => metrics.margin,
        Alignment::Center => ((width - used) / 2).clamp(0, (width - after - used).max(0)),
    };
    Places {
        start: left as f32,
        first: (left + buttons) as f32,
        widths: widths.into_iter().map(|width| width as f32).collect(),
        gap: metrics.task_gap as f32,
    }
}

pub fn view(width: i32, state: &State, ctx: &mut Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let colors = ctx.skin.colors;
    let (height, side) = (metrics.height as f32, metrics.button_width as f32);
    let places = places(width, state.tasks, ctx, state.config);
    let parts = tray::parts(ctx);
    let used: i32 = parts.iter().map(|part| part.width).sum();
    let limit = (width - used - metrics.show_desktop_width) as f32;
    let mut children = Vec::new();

    if colors.taskbar_border.a > 0 {
        let line = Node::space(width as f32, 1.0).style(fill(colors.taskbar_border));
        children.push(((0.0, 0.0), line));
    }
    let mut x = places.start;
    children.push(((x, 0.0), start_button(state.start_open, ctx)));
    x += metrics.start.map_or(side, |start| start.width as f32);
    let extra: Vec<_> = extra_buttons(state.config, ctx).collect();
    for (symbol, msg) in extra {
        let parts = vec![centered(symbol, side, ctx)];
        children.push(((x, 0.0), button(parts, side, Lit::No, ctx).on(msg)));
        x += side;
    }

    let mut dragged = None;
    for ((task, x), width) in state.tasks.iter().zip(places.lefts()).zip(&places.widths) {
        if x + width > limit {
            break;
        }
        // Con el menú abierto, ninguna ventana se muestra en uso.
        let active = task.active() && !state.start_open;
        let node = task_button(task, active, *width, ctx);
        match state.dragged {
            Some((key, shift)) if key == task.id => dragged = Some(((x + shift, 0.0), node)),
            _ => children.push(((x, 0.0), node)),
        }
    }
    // El que se arrastra pasa por encima de los demás.
    children.extend(dragged);

    let mut x = limit;
    let fills = ctx.skin.fills;
    if !fills.tray_background.is_clear() {
        let back = Node::space(width as f32 - x, height).style(fill(fills.tray_background));
        children.push(((x, 0.0), back));
        let line = Node::space(1.0, height).style(fill(colors.tray_border));
        children.push(((x, 0.0), line));
    }
    for part in &parts {
        children.push(((x, 0.0), tray::view(part, state.clock, state.open, ctx)));
        x += part.width as f32;
    }

    let corner = metrics.show_desktop_width as f32;
    let edge = Node::space(1.0, height).style(fill(colors.taskbar_separator));
    let desktop = area(corner, height, vec![((0.0, 0.0), edge)])
        .hover(fill(colors.taskbar_button_hover))
        .on(Msg::ShowDesktop);
    if corner > 0.0 {
        children.push(((width as f32 - corner, 0.0), desktop));
    }

    area(width as f32, height, children).style(fill(fills.taskbar_background))
}

fn centered(symbol: Symbol, side: f32, ctx: &mut Ctx) -> ((f32, f32), Node<Msg>) {
    let (metrics, colors) = (ctx.skin.taskbar, ctx.skin.colors);
    let color = match symbol {
        Symbol::Start => colors.taskbar_start,
        _ => colors.taskbar_text,
    };
    let size = metrics.symbol_size as f32;
    let place = ((side - size) / 2.0, (metrics.height as f32 - size) / 2.0);
    let image = match symbol {
        Symbol::Start => start_logo(ctx),
        _ => ctx.symbol(symbol, metrics.symbol_size, color),
    };
    (place, image)
}

/// El logotipo de la skin, o el del tema de íconos si trae y ya llegó.
fn logo(size: i32, ctx: &mut Ctx) -> Option<Image> {
    match ctx.skin.taskbar.start_logo {
        Some(logo) => ctx.images.logo(logo, size),
        None => ctx.images.icon(LOGO, size),
    }
}

/// El logotipo, o el símbolo de wlwm.
fn start_logo(ctx: &mut Ctx) -> Node<Msg> {
    let size = ctx.skin.taskbar.symbol_size;
    match logo(size, ctx) {
        Some(logo) => image(Some(logo), size),
        None => ctx.symbol(Symbol::Start, size, ctx.skin.colors.taskbar_start),
    }
}

fn start_button(open: bool, ctx: &mut Ctx) -> Node<Msg> {
    let (metrics, colors, fills) = (ctx.skin.taskbar, ctx.skin.colors, ctx.skin.fills);
    let Some(own) = metrics.start else {
        let width = metrics.button_width as f32;
        let parts = vec![centered(Symbol::Start, width, ctx)];
        let lit = if open {
            Lit::Fill(colors.taskbar_button_open.into())
        } else {
            Lit::No
        };
        return button(parts, width, lit, ctx).on(Msg::ToggleStart);
    };
    let (width, height) = (own.width as f32, metrics.height as f32);
    let [left, top, wide, tall] = own.shape.map(|value| value as f32);
    let style = |fill| Style::fill(fill).radius(own.radius);
    let back = Node::space(wide, tall);
    // Un botón que es solo un dibujo, como el de Windows 7, cede su lugar entero al del tema.
    let side = own.shape[2].min(own.shape[3]);
    let whole = (own.text_size == 0).then(|| logo(side, ctx)).flatten();
    let back = match (open, &whole) {
        (true, _) => back.style(style(fills.start_button_open)),
        (false, None) => back
            .style(style(fills.start_button))
            .hover(style(fills.start_button_hover)),
        (false, Some(_)) => back.hover(style(fills.start_button_hover)),
    };
    if whole.is_some() {
        let parts = vec![((left, top), back), ((left, top), image(whole, side))];
        return area(width, height, parts).on(Msg::ToggleStart);
    }
    let size = metrics.symbol_size as f32;
    let icon = start_logo(ctx);
    let middle = top + (tall - size) / 2.0;
    let mut parts = vec![((left, top), back), ((own.icon_left as f32, middle), icon)];
    if own.text_size > 0 {
        let label = Label::new(ctx.texts.start.button.as_str(), colors.taskbar_start)
            .size(own.text_size)
            .bold()
            .italic()
            .shadow(colors.window_title_shadow);
        let left = own.text_left as f32;
        parts.push(((left, 0.0), text(label, width - left, height)));
    }
    area(width, height, parts).on(Msg::ToggleStart)
}

/// Título de la ventana, o cuántas hay y de qué programa.
fn task_label(task: &Task, ctx: &Ctx) -> String {
    match task.windows.as_slice() {
        [only] => only.title.clone(),
        many => {
            let entry = ctx.catalog.apps.get(&task.key);
            let name = entry.map_or(task.key.as_str(), |entry| entry.name.as_str());
            format!("{} {name}", many.len())
        }
    }
}

fn task_button(task: &Task, active: bool, width: f32, ctx: &mut Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let colors = ctx.skin.colors;
    let (height, size) = (metrics.height as f32, metrics.icon_size as f32);
    let icon = ctx.app_icon(task.known.then_some(&task.key), metrics.icon_size);
    let middle = (height - size) / 2.0;
    let labeled = metrics.label_width > 0 && !task.windows.is_empty() && width > size + 5.0 * LABEL_MARGIN;
    let mut children = Vec::new();
    if labeled {
        let left = 2.0 * LABEL_MARGIN + size;
        children.push(((LABEL_MARGIN, middle), icon));
        let label = Label::new(task_label(task, ctx), colors.taskbar_text).align(Align::Start);
        children.push(((left, 0.0), text(label, width - left - LABEL_MARGIN, height)));
    } else {
        children.push((((width - size) / 2.0, middle), icon));
    }

    if !task.windows.is_empty() && metrics.indicator.height > 0 {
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
    let fills = ctx.skin.fills;
    let lit = if active {
        Lit::Fill(fills.taskbar_button_active)
    } else if task.windows.is_empty() {
        Lit::No
    } else {
        Lit::Open(fills.taskbar_button)
    };
    button(children, width, lit, ctx).on(Msg::Task(task.id.clone()))
}

/// Fondo de un botón.
enum Lit {
    /// Solo con el puntero encima.
    No,
    /// Siempre, y otro con el puntero encima.
    Open(Fill),
    /// Siempre el mismo.
    Fill(Fill),
}

/// Botón de todo el alto de la barra, con el fondo del tamaño que pide la skin.
fn button(parts: Vec<((f32, f32), Node<Msg>)>, width: f32, lit: Lit, ctx: &Ctx) -> Node<Msg> {
    let metrics = ctx.skin.taskbar;
    let height = metrics.height as f32;
    let (x, y) = (metrics.button_inset.0 as f32, metrics.button_inset.1 as f32);
    let back = Node::space((width - 2.0 * x).max(0.0), (height - 2.0 * y).max(0.0));
    let edge = ctx.skin.colors.taskbar_button_border;
    let style = |fill: Fill| {
        let style = Style::fill(fill).radius(ctx.skin.radius.control);
        if edge.a > 0 {
            style.border(1.0, edge)
        } else {
            style
        }
    };
    let hover = style(ctx.skin.fills.taskbar_button_hover);
    let back = match lit {
        Lit::Fill(fill) => back.style(style(fill)),
        Lit::Open(fill) if fill.is_clear() && edge.a == 0 => back.hover(hover),
        Lit::Open(fill) => back.style(style(fill)).hover(hover),
        Lit::No => back.hover(hover),
    };
    let children = std::iter::once(((x, y), back)).chain(parts).collect();
    area(width, height, children)
}
