//! Listas de redes, dispositivos Bluetooth y salidas de sonido.

use wlwm_ui::{Fonts, Label, Length, Node, Style};

use super::{
    Children, Do, Flyout, HEADER, Kind, SIDE, Slider, empty, header, icon_button, is_secure, push_button,
    scrolled, slider, switch,
};
use crate::{
    bus::network::{Link, Point, Security},
    i18n::filled,
    images::Symbol,
    tray::{volume_symbol, wifi_symbol},
    view::{Ctx, Msg, area, editable, fill, text},
};

/// Alto de una fila de salida de sonido en el panel de volumen.
const OUTPUT: i32 = 36;
/// Donde empieza el texto de una fila.
const TEXT: f32 = 52.0;
/// Interruptor debajo de la lista, cuando no hay renglón de arriba.
const FOOTER: f32 = 48.0;

struct Row<'a> {
    symbol: Symbol,
    title: &'a str,
    detail: Option<String>,
    /// Está en uso.
    marked: bool,
    height: f32,
}

/// Fila con su ícono, un título y un detalle más chico.
fn row(row: Row, width: f32, ctx: &mut Ctx) -> Children {
    let colors = ctx.skin.colors;
    let color = if row.marked {
        colors.panel_link
    } else {
        colors.panel_text
    };
    let icon = ctx.symbol(row.symbol, 20, color);
    let title = Label::new(row.title, colors.panel_text);
    let room = width - TEXT - SIDE;
    let mut children = vec![((SIDE, (row.height - 20.0) / 2.0), icon)];
    match row.detail {
        Some(detail) => {
            let detail = Label::new(detail, colors.panel_text_secondary);
            let top = row.height / 2.0 - 18.0;
            children.push(((TEXT, top), text(title, room, 18.0)));
            children.push(((TEXT, top + 18.0), text(detail, room, 18.0)));
        }
        None => children.push(((TEXT, 0.0), text(title, room, row.height))),
    }
    children
}

fn hover(ctx: &Ctx) -> Style {
    fill(ctx.skin.colors.row_hover)
}

fn detail(link: Link, security: Security, ctx: &Ctx) -> Option<String> {
    let texts = &ctx.texts.tray;
    match link {
        Link::Down => None,
        Link::Connecting => Some(texts.connecting.clone()),
        Link::Up if is_secure(security) => Some(texts.connected_secure.clone()),
        Link::Up => Some(texts.connected_open.clone()),
    }
}

pub fn networks(flyout: &Flyout, (width, height): (f32, f32), ctx: &mut Ctx, fonts: &mut Fonts) -> Children {
    let texts = &ctx.texts.tray;
    let Some(network) = &ctx.system.network else {
        return vec![((0.0, 0.0), empty(&texts.no_networks, width, height, ctx))];
    };
    let grouped = flyout.kind == Kind::Quick;
    let enabled = network.wifi.as_ref().map(|wifi| wifi.enabled);
    let change = enabled.map(|enabled| (enabled, Do::EnableWifi(!enabled)));
    let (mut children, top, bottom) = if grouped {
        let title = if enabled.is_some() {
            &texts.wifi
        } else {
            &texts.network
        };
        (header(title, true, change, width, ctx), HEADER, 0.0)
    } else if let Some((enabled, change)) = change {
        // Windows 10 lo pone abajo.
        let line = Node::space(width - 2.0, 1.0).style(fill(ctx.skin.colors.panel_line));
        let label = Label::new(texts.wifi.as_str(), ctx.skin.colors.panel_text);
        let y = height - FOOTER;
        let children = vec![
            ((1.0, y), line),
            ((SIDE, y), text(label, 200.0, FOOTER)),
            (
                (width - SIDE - 40.0, y + 14.0),
                switch(enabled, Msg::System(change), ctx),
            ),
        ];
        (children, 1.0, FOOTER)
    } else {
        (Vec::new(), 1.0, 0.0)
    };

    let base = ctx.skin.network_flyout.row_height as f32;
    let inner = width - 2.0;
    let mut rows = Vec::new();
    // Con wifi, un cable desenchufado no dice nada.
    let wired = network.wired;
    if let Some(link) = wired.filter(|link| *link != Link::Down || network.wifi.is_none()) {
        let state = match link {
            Link::Up => &texts.connected,
            Link::Connecting => &texts.connecting,
            Link::Down => &texts.disconnected,
        };
        let height = base + 16.0;
        let content = Row {
            symbol: Symbol::Ethernet,
            title: &texts.wired,
            detail: Some(state.clone()),
            marked: link == Link::Up,
            height,
        };
        rows.push(area(inner, height, row(content, inner, ctx)));
    }
    match &network.wifi {
        Some(wifi) if !wifi.enabled => rows.push(empty(&texts.wifi_off, inner, 64.0, ctx)),
        Some(wifi) if wifi.points.is_empty() => rows.push(empty(&texts.no_networks, inner, 64.0, ctx)),
        Some(wifi) => rows.extend(
            wifi.points
                .iter()
                .map(|item| point(item, flyout, base, inner, ctx, fonts)),
        ),
        None => {}
    }
    let list = scrolled(rows, flyout.scroll, inner, height - top - bottom - 1.0);
    children.push(((1.0, top), list));
    children
}

/// Una red, con sus botones si es la elegida.
fn point(
    item: &Point,
    flyout: &Flyout,
    base: f32,
    width: f32,
    ctx: &mut Ctx,
    fonts: &mut Fonts,
) -> Node<Msg> {
    let texts = &ctx.texts.tray;
    let colors = ctx.skin.colors;
    let detail = detail(item.link, item.security, ctx);
    let mut height = if detail.is_some() { base + 16.0 } else { base };
    let content = Row {
        symbol: wifi_symbol(item.strength),
        title: &item.name,
        detail,
        marked: item.link == Link::Up,
        height,
    };
    let mut children = row(content, width, ctx);
    if is_secure(item.security) {
        let lock = ctx.symbol(Symbol::Lock, 12, colors.panel_text_secondary);
        children.push(((width - SIDE - 12.0, (height - 12.0) / 2.0), lock));
    }
    let chosen = flyout.network.as_ref() == Some(&item.id);
    let msg = Msg::System(Do::ChooseNetwork(item.id.clone()));
    if !chosen {
        return area(width, height, children).hover(hover(ctx)).on(msg);
    }

    let room = width - TEXT - SIDE;
    let half = (room - 8.0) / 2.0;
    let button = (half, 32.0);
    let mut note = |children: &mut Children, height: &mut f32, content: &str| {
        let label = Label::new(content, colors.panel_text).lines(3);
        let tall = fonts.measure(&label, room).1;
        let node = Node::label(label)
            .width(Length::Fixed(room))
            .height(Length::Fixed(tall));
        children.push(((TEXT, *height), node));
        *height += tall + 8.0;
    };
    if flyout.failed.as_ref() == Some(&item.id) {
        note(&mut children, &mut height, &texts.rejected);
    }
    if let Some(field) = &flyout.password {
        note(&mut children, &mut height, &texts.password);
        // Se escribe a la vista de quien está al lado: solo se muestran puntos.
        let hidden = field.masked();
        let input = editable(&hidden, colors.panel_text, 14, room - 16.0, 32.0, fonts);
        let style = Style::fill(colors.field_background)
            .border(1.0, colors.accent)
            .radius(ctx.skin.radius.control);
        let input = area(room, 32.0, vec![((8.0, 0.0), input)]).style(style);
        children.push(((TEXT, height), input));
        height += 40.0;
        let next = push_button(&texts.next, true, button, Msg::System(Do::AcceptPassword), ctx);
        let cancel = push_button(&texts.cancel, false, button, Msg::System(Do::CancelPassword), ctx);
        children.push(((TEXT, height), next));
        children.push(((TEXT + half + 8.0, height), cancel));
        height += 40.0;
    } else if item.link != Link::Down {
        let msg = Msg::System(Do::DisconnectNetwork(item.id.clone()));
        let node = push_button(&texts.disconnect, false, button, msg, ctx);
        children.push(((TEXT + half + 8.0, height), node));
        height += 40.0;
    } else if item.security == Security::Enterprise {
        note(&mut children, &mut height, &texts.enterprise);
    }
    if flyout.password.is_none() && item.link == Link::Down {
        // Una red de empresa ya configurada en NetworkManager también se puede usar.
        let msg = Msg::System(Do::ConnectNetwork(item.id.clone()));
        let node = push_button(&texts.connect, true, button, msg, ctx);
        children.push(((TEXT + half + 8.0, height), node));
        height += 40.0;
    }
    area(width, height, children)
        .style(fill(colors.row_selected))
        .on(msg)
}

/// Alto de la lista de dispositivos, sin el renglón de arriba.
pub fn devices_height(ctx: &Ctx) -> i32 {
    let row = ctx.skin.network_flyout.row_height + 16;
    match &ctx.system.bluetooth {
        Some(bluetooth) if bluetooth.enabled && !bluetooth.devices.is_empty() => {
            row * bluetooth.devices.len() as i32 + 8
        }
        _ => 72,
    }
}

pub fn devices(flyout: &Flyout, (width, height): (f32, f32), ctx: &mut Ctx) -> Children {
    let texts = &ctx.texts.tray;
    let Some(bluetooth) = &ctx.system.bluetooth else {
        return vec![((0.0, 0.0), empty(&texts.no_devices, width, height, ctx))];
    };
    let change = Some((bluetooth.enabled, Do::EnableBluetooth(!bluetooth.enabled)));
    let back = flyout.kind == Kind::Quick;
    let mut children = header(&texts.bluetooth, back, change, width, ctx);
    let inner = width - 2.0;
    let mut rows = Vec::new();
    if !bluetooth.enabled {
        rows.push(empty(&texts.bluetooth_off, inner, 64.0, ctx));
    } else if bluetooth.devices.is_empty() {
        rows.push(empty(&texts.no_devices, inner, 64.0, ctx));
    } else {
        let tall = ctx.skin.network_flyout.row_height as f32 + 16.0;
        for device in &bluetooth.devices {
            let detail = match (device.connected, device.battery) {
                (true, Some(percent)) => filled(&texts.device_battery, &[&percent.to_string()]),
                (true, None) => texts.device_on.clone(),
                (false, _) => texts.device_off.clone(),
            };
            let content = Row {
                symbol: Symbol::Bluetooth,
                title: &device.name,
                detail: Some(detail),
                marked: device.connected,
                height: tall,
            };
            let msg = Msg::System(Do::Device(device.id.clone(), !device.connected));
            let node = area(inner, tall, row(content, inner, ctx));
            rows.push(node.hover(hover(ctx)).on(msg));
        }
    }
    let list = scrolled(rows, flyout.scroll, inner, height - HEADER - 1.0);
    children.push(((1.0, HEADER), list));
    children
}

/// Lo que crece el panel de volumen al elegir una salida.
pub fn outputs_height(ctx: &Ctx) -> i32 {
    let count = ctx.system.audio.as_ref().map_or(0, |audio| audio.outputs.len());
    OUTPUT * count as i32
}

pub fn outputs(tall: f32, width: f32, ctx: &mut Ctx) -> Vec<Node<Msg>> {
    let Some(audio) = &ctx.system.audio else {
        return Vec::new();
    };
    let rows = audio.outputs.iter().map(|output| {
        let content = Row {
            symbol: Symbol::Volume3,
            title: &output.name,
            detail: None,
            marked: output.in_use,
            height: tall,
        };
        let msg = Msg::System(Do::Output(output.id.clone()));
        let mut node = area(width, tall, row(content, width, ctx))
            .hover(hover(ctx))
            .on(msg);
        if output.in_use {
            node = node.style(fill(ctx.skin.colors.row_selected));
        }
        node
    });
    rows.collect()
}

/// Como [`outputs`], para el panel de volumen.
pub fn short_outputs(width: f32, ctx: &mut Ctx) -> Vec<Node<Msg>> {
    outputs(OUTPUT as f32, width, ctx)
}

/// Salidas y, debajo, el volumen de cada programa que suena.
pub fn outputs_page(flyout: &Flyout, (width, height): (f32, f32), ctx: &mut Ctx) -> Children {
    let texts = &ctx.texts.tray;
    let inner = width - 2.0;
    let tall = ctx.skin.network_flyout.row_height as f32;
    let mut children = header(&texts.outputs, true, None, width, ctx);
    let mut rows = outputs(tall, inner, ctx);
    let streams = ctx
        .system
        .audio
        .as_ref()
        .map(|audio| &audio.streams[..])
        .unwrap_or_default();
    if !streams.is_empty() {
        let title = Label::new(texts.mixer.as_str(), ctx.skin.colors.panel_text)
            .size(14)
            .bold();
        rows.push(area(
            inner,
            HEADER,
            vec![((SIDE, 0.0), text(title, inner - 2.0 * SIDE, HEADER))],
        ));
    }
    for stream in streams {
        let icon = match &stream.icon {
            Some(name) => ctx.named_icon(name, 20),
            None => ctx.symbol(Symbol::App, 20, ctx.skin.colors.panel_text),
        };
        let name = Label::new(stream.name.as_str(), ctx.skin.colors.panel_text);
        let room = inner - TEXT - SIDE;
        let control = slider(Slider::Stream(stream.id), stream.percent, (room, 32.0), ctx);
        let parts = vec![
            ((SIDE, 26.0), icon),
            ((TEXT, 2.0), text(name, room, 18.0)),
            ((TEXT, 20.0), control),
        ];
        rows.push(area(inner, 56.0, parts));
    }
    let list = scrolled(rows, flyout.scroll, inner, height - HEADER - 1.0);
    children.push(((1.0, HEADER), list));
    children
}

/// Botón de silencio con el símbolo del volumen actual.
pub fn mute_button(ctx: &mut Ctx) -> Node<Msg> {
    let symbol = ctx
        .system
        .audio
        .as_ref()
        .map_or(Symbol::VolumeMute, volume_symbol);
    icon_button(symbol, 32.0, Msg::System(Do::Mute), ctx)
}
