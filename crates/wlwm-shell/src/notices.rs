//! Notificaciones: las que aparecen en la esquina y las guardadas.

use wlwm_ui::{Align, Fonts, Label, Length, Node, Style};

use crate::{
    bus::{
        notify::{Notice, OWN},
        tray::Icon,
    },
    flyout::{Do, button, empty, icon_button, push_button},
    images::Symbol,
    system::Saved,
    tray,
    view::{Ctx, Msg, area, fill, text},
};

/// Renglones del texto antes de cortarlo.
const LINES: usize = 4;
/// Lado de la imagen que acompaña al texto.
const PICTURE: i32 = 48;
/// Renglón con el nombre del programa sobre sus notificaciones guardadas.
const GROUP: f32 = 36.0;
/// Entre dos tarjetas.
const GAP: f32 = 4.0;
/// Renglón de arriba del panel de notificaciones.
const HEADER: f32 = 48.0;
/// Alto del panel sin ninguna.
const EMPTY: i32 = 120;

/// Nombre del programa: el de su `.desktop` si está instalado.
fn app_name<'a>(notice: &'a Notice, ctx: &Ctx<'a>) -> &'a str {
    let entry = notice.entry.as_ref();
    let entry = entry.and_then(|entry| ctx.catalog.apps.get(&format!("{entry}.desktop")));
    entry.map_or(&notice.app, |entry| &entry.name)
}

fn app_icon(notice: &Notice, ctx: &mut Ctx) -> Node<Msg> {
    let color = ctx.skin.colors.panel_text;
    if notice.id >= OWN {
        return ctx.symbol(Symbol::Warning, 16, color);
    }
    let entry = notice.entry.as_ref().map(|entry| format!("{entry}.desktop"));
    match entry.filter(|entry| ctx.catalog.apps.get(entry).is_some()) {
        Some(id) => ctx.app_icon(Some(&id), 16),
        None => tray::icon(&notice.icon, 16, color, ctx),
    }
}

/// Un elemento y su lugar en la tarjeta.
type Placed = ((f32, f32), Node<Msg>);

/// Título, texto, imagen y botones, desde `top`. Devuelve también dónde terminan.
fn content(notice: &Notice, top: f32, width: f32, ctx: &mut Ctx, fonts: &mut Fonts) -> (f32, Vec<Placed>) {
    let (metrics, colors) = (ctx.skin.notification, ctx.skin.colors);
    let side = metrics.side as f32;
    let mut children = Vec::new();
    let mut x = side;
    let mut y = top;
    if notice.picture != Icon::None {
        let picture = tray::icon(&notice.picture, PICTURE, colors.panel_text, ctx);
        children.push(((side, top), picture));
        x += PICTURE as f32 + 16.0;
    }
    let room = width - x - side;
    let mut paragraph = |content: &str, color, lines: usize, room: f32, y: &mut f32| {
        // Un solo renglón se centra en su lugar; así todos empiezan igual.
        let mut label = Label::new(content, color)
            .size(metrics.text_size)
            .lines(lines.max(2));
        label.bold = color == colors.panel_text;
        let line = metrics.line as f32;
        let used = ((fonts.measure(&label, room).1 / line).round() as usize).clamp(1, lines);
        label.lines = used;
        let height = line * used as f32;
        let node = Node::label(label)
            .width(Length::Fixed(room))
            .height(Length::Fixed(height));
        children.push(((x, *y), node));
        *y += height;
        used
    };
    if !notice.title.is_empty() {
        // Sin renglón del programa, el botón de cerrar está a la altura del título.
        let room = if top < metrics.content as f32 {
            room - 20.0
        } else {
            room
        };
        paragraph(&notice.title, colors.panel_text, 2, room, &mut y);
    }
    let mut left = LINES;
    for line in notice.body.lines().filter(|line| !line.trim().is_empty()) {
        if left == 0 {
            break;
        }
        left -= paragraph(line, colors.panel_text_secondary, left, room, &mut y);
    }
    if notice.picture != Icon::None {
        y = y.max(top + PICTURE as f32);
    }
    if !notice.actions.is_empty() {
        y += metrics.button_margin as f32;
        // De a tres por fila.
        let look = (
            colors.notification_button,
            colors.panel_text,
            colors.notification_button_border,
        );
        let (tall, gap) = (metrics.button_height as f32, metrics.button_gap as f32);
        for row in notice.actions.chunks(3) {
            let count = row.len() as f32;
            let wide = (width - 2.0 * side - gap * (count - 1.0)) / count;
            for (index, (key, label)) in row.iter().enumerate() {
                let msg = Msg::System(Do::Action(notice.id, key.clone()));
                let button = button(label, look, (wide, tall), msg, ctx);
                children.push(((side + (wide + gap) * index as f32, y), button));
            }
            y += tall + gap;
        }
        y -= gap;
    }
    (y + metrics.padding as f32, children)
}

/// Aviso de la esquina, con su alto.
pub fn toast(notice: &Notice, ctx: &mut Ctx, fonts: &mut Fonts) -> (i32, Node<Msg>) {
    let (metrics, colors) = (ctx.skin.notification, ctx.skin.colors);
    let (width, side) = (metrics.width as f32, metrics.side as f32);
    let center = metrics.header as f32;
    let (height, mut children) = content(notice, metrics.content as f32, width, ctx, fonts);
    children.push(((side, center - 8.0), app_icon(notice, ctx)));
    let name = Label::new(app_name(notice, ctx), colors.panel_text_secondary);
    let room = width - 2.0 * side - 24.0 - 32.0;
    children.push(((side + 24.0, center - 10.0), text(name, room, 20.0)));
    let close = Msg::System(Do::Dismiss(vec![notice.id]));
    let close = icon_button(Symbol::Close, 32.0, close, ctx);
    children.push(((width - 42.0, center - 16.0), close));
    let style = Style::fill(colors.panel_background)
        .border(1.0, colors.panel_border)
        .radius(ctx.skin.radius.panel);
    let msg = Msg::System(Do::OpenNotice(notice.id));
    let node = area(width, height, children).style(style).on(msg);
    (height.ceil() as i32, node)
}

/// Las guardadas, agrupadas por programa: primero el que avisó último.
fn groups<'a>(notices: &'a [Saved], ctx: &Ctx<'a>) -> Vec<(&'a str, Vec<&'a Saved>)> {
    let mut groups: Vec<(&str, Vec<&Saved>)> = Vec::new();
    for saved in notices {
        let name = app_name(&saved.notice, ctx);
        match groups.iter_mut().find(|(other, _)| *other == name) {
            Some((_, group)) => group.push(saved),
            None => groups.push((name, vec![saved])),
        }
    }
    groups
}

/// Filas de la lista de guardadas.
pub fn list(width: f32, ctx: &mut Ctx, fonts: &mut Fonts) -> Vec<Node<Msg>> {
    let colors = ctx.skin.colors;
    let system = ctx.system;
    let mut rows = Vec::new();
    for (name, group) in groups(&system.notices, ctx) {
        let ids = group.iter().map(|saved| saved.notice.id).collect();
        let icon = group.first().map(|first| app_icon(&first.notice, ctx));
        let label = Label::new(name, colors.panel_text);
        let clear = icon_button(Symbol::Close, 28.0, Msg::System(Do::Dismiss(ids)), ctx);
        let mut heading = vec![
            ((32.0, 0.0), text(label, width - 72.0, GROUP)),
            ((width - 32.0, 4.0), clear),
        ];
        heading.extend(icon.map(|icon| ((8.0, 10.0), icon)));
        rows.push(area(width, GROUP, heading));
        for saved in group {
            let notice = &saved.notice;
            let (mut height, mut children) = content(notice, 14.0, width, ctx, fonts);
            if !notice.actions.is_empty() {
                // La hora no entra al lado de los botones.
                height += 14.0;
            }
            let ago = ctx.texts.ago(saved.time, ctx.now);
            let ago = Label::new(ago, colors.panel_text_secondary).align(Align::End);
            let close = Msg::System(Do::Dismiss(vec![notice.id]));
            let close = icon_button(Symbol::Close, 24.0, close, ctx);
            children.push(((width - 28.0, 4.0), close));
            children.push(((width - 116.0, height - 22.0), text(ago, 104.0, 16.0)));
            let style = fill(colors.notification_card)
                .border(1.0, colors.control_border)
                .radius(ctx.skin.radius.control);
            let height = height + 8.0;
            let msg = Msg::System(Do::OpenNotice(notice.id));
            rows.push(area(width, height, children).style(style).on(msg));
            rows.push(Node::space(width, GAP));
        }
    }
    rows
}

/// Alto que necesita el panel de notificaciones con todas a la vista.
pub fn panel_height(width: i32, ctx: &Ctx, fonts: &mut Fonts) -> i32 {
    if ctx.system.notices.is_empty() {
        return EMPTY;
    }
    // Solo se mide: no hace falta pedir los íconos.
    let mut images = crate::images::Images::default();
    let mut ctx = Ctx {
        images: &mut images,
        ..*ctx
    };
    let rows = list(width as f32 - 10.0, &mut ctx, fonts);
    let list = Node::column(rows);
    (HEADER + list.size(fonts, width as f32).1 + 6.0).ceil() as i32
}

/// Panel con las guardadas, arriba del calendario.
pub fn panel(
    scroll: f32,
    (width, height): (f32, f32),
    ctx: &mut Ctx,
    fonts: &mut Fonts,
) -> Vec<((f32, f32), Node<Msg>)> {
    let colors = ctx.skin.colors;
    let texts = &ctx.texts.notices;
    let title = Label::new(texts.title.as_str(), colors.panel_text)
        .size(14)
        .bold();
    let mut children = vec![((16.0, 0.0), text(title, 150.0, HEADER))];
    let mut x = width - 12.0;
    let notices = &ctx.system.notices;
    if notices.is_empty() {
        children.push((
            (0.0, HEADER),
            empty(&texts.none, width, height - HEADER - 16.0, ctx),
        ));
    } else {
        let label = Label::new(texts.clear.as_str(), colors.panel_text);
        let wide = fonts.measure(&label, 200.0).0 + 20.0;
        x -= wide;
        let all = notices.iter().map(|saved| saved.notice.id).collect();
        let clear = push_button(
            &texts.clear,
            false,
            (wide, 28.0),
            Msg::System(Do::Dismiss(all)),
            ctx,
        );
        children.push(((x, 10.0), clear));
        x -= 4.0;
        let inner = width - 10.0;
        let rows = list(inner, ctx, fonts);
        let list = Node::scroll(Node::column(rows).width(Length::Fixed(inner)), scroll)
            .width(Length::Fixed(inner))
            .height(Length::Fixed((height - HEADER - 5.0).max(0.0)));
        children.push(((5.0, HEADER), list));
    }
    let symbol = if ctx.store.do_not_disturb {
        Symbol::Moon
    } else {
        Symbol::Bell
    };
    let quiet = icon_button(symbol, 28.0, Msg::System(Do::Quiet), ctx);
    children.push(((x - 28.0, 10.0), quiet));
    children
}

/// Lo que se ve al cambiar el volumen o el brillo con el teclado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub symbol: Symbol,
    pub percent: u32,
}

impl Display {
    pub fn view(self, ctx: &mut Ctx) -> Node<Msg> {
        let (metrics, colors) = (ctx.skin.on_screen_display, ctx.skin.colors);
        let (width, height) = (metrics.width as f32, metrics.height as f32);
        let value = self.percent.min(100) as f32 / 100.0;
        let number = Label::new(self.percent.to_string(), colors.panel_text).align(Align::Center);
        let icon = ctx.symbol(self.symbol, 16, colors.panel_text);
        let line = |width, height, color| {
            let radius = ctx.skin.radius.control.min(2);
            Node::space(width, height).style(fill(color).radius(radius))
        };
        let children = if metrics.vertical {
            let long = height - 72.0;
            let x = (width - 8.0) / 2.0;
            let level = long * value;
            vec![
                ((x, 12.0), line(8.0, long, colors.slider_track)),
                ((x, 12.0 + long - level), line(8.0, level, colors.accent)),
                (((width - 16.0) / 2.0, height - 52.0), icon),
                ((0.0, height - 30.0), text(number, width, 20.0)),
            ]
        } else {
            let long = width - 92.0;
            let y = (height - 4.0) / 2.0;
            vec![
                ((16.0, (height - 16.0) / 2.0), icon),
                ((44.0, y), line(long, 4.0, colors.slider_track)),
                ((44.0, y), line(long * value, 4.0, colors.accent)),
                ((width - 46.0, 0.0), text(number, 40.0, height)),
            ]
        };
        let style = Style::fill(colors.panel_background)
            .border(1.0, colors.panel_border)
            .radius(ctx.skin.radius.panel);
        area(width, height, children).style(style)
    }
}
