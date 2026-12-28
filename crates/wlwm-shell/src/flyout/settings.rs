//! Volumen, batería, centro de actividades y ajustes rápidos.

use wlwm_ui::{Align, Fonts, Label, Node, Style};

use super::{
    Children, Do, Flyout, Kind, Page, SIDE, Slider, control, grouped, icon_button, link, lists, slider,
};
use crate::{
    audio::Audio,
    bus::{
        battery::State,
        network::{Link, Network},
    },
    i18n::filled,
    images::Symbol,
    notices,
    tray::{self, Glyph, battery_tip, wifi_symbol},
    view::{CONTROL_PANEL, Ctx, Msg, area, fill, text},
};

pub fn volume(flyout: &Flyout, (width, height): (f32, f32), ctx: &mut Ctx) -> Children {
    let colors = ctx.skin.colors;
    let Some(audio) = &ctx.system.audio else {
        let message = &ctx.texts.tray.no_sound;
        return vec![((0.0, 0.0), super::empty(message, width, height, ctx))];
    };
    let open = flyout.page == Page::Outputs;
    let mut children = Vec::new();
    // Las salidas se abren arriba del control, que no se mueve.
    let mut y = height - 120.0;
    if open {
        for (index, row) in (0..).zip(lists::short_outputs(width - 2.0, ctx)) {
            children.push(((1.0, 1.0 + 36.0 * index as f32), row));
        }
    }
    y = y.max(0.0);
    let name = output_name(audio).unwrap_or(&ctx.texts.tray.volume);
    let label = Label::new(name, colors.panel_text).size(14);
    children.push(((SIDE, y + 8.0), text(label, width - 72.0, 40.0)));
    if audio.outputs.len() > 1 {
        let (symbol, page) = if open {
            (Symbol::ChevronDown, Page::Main)
        } else {
            (Symbol::ChevronUp, Page::Outputs)
        };
        let button = icon_button(symbol, 32.0, Msg::System(Do::Page(page)), ctx);
        children.push(((width - 44.0, y + 12.0), button));
    }
    let percent = Label::new(audio.percent.to_string(), colors.panel_text)
        .size(20)
        .align(Align::Center);
    children.push(((8.0, y + 64.0), lists::mute_button(ctx)));
    let control = slider(Slider::Volume, audio.percent, (width - 120.0, 40.0), ctx);
    children.push(((52.0, y + 60.0), control));
    children.push(((width - 60.0, y + 60.0), text(percent, 52.0, 40.0)));
    children
}

fn output_name(audio: &Audio) -> Option<&String> {
    let output = audio.outputs.iter().find(|output| output.in_use);
    output.map(|output| &output.name)
}

pub fn battery((width, height): (f32, f32), ctx: &mut Ctx) -> Children {
    let colors = ctx.skin.colors;
    let texts = &ctx.texts.tray;
    let Some(battery) = ctx.system.battery else {
        return Vec::new();
    };
    let icon = tray::glyph(Glyph::Battery(battery), 48, colors.panel_text, ctx);
    let percent = filled(&texts.percent, &[&battery.percent.to_string()]);
    let percent = Label::new(percent, colors.panel_text).size(28);
    let state = match (battery.minutes, battery.state) {
        (Some(minutes), State::Charging) => filled(&texts.time_to_full, &[&ctx.texts.duration(minutes)]),
        (Some(minutes), _) => filled(&texts.time_left, &[&ctx.texts.duration(minutes)]),
        (None, _) => battery_tip(ctx).unwrap_or_default(),
    };
    let state = Label::new(state, colors.panel_text_secondary);
    let top = height / 2.0 - 32.0;
    vec![
        ((SIDE, height / 2.0 - 24.0), icon),
        ((88.0, top), text(percent, width - 88.0 - SIDE, 40.0)),
        ((88.0, top + 40.0), text(state, width - 88.0 - SIDE, 20.0)),
    ]
}

/// Botón del centro de actividades o de los ajustes rápidos.
struct Tile {
    symbol: Symbol,
    label: String,
    on: bool,
    msg: Msg,
    /// Lleva a una lista.
    page: Option<Page>,
}

fn tiles(ctx: &Ctx) -> Vec<Tile> {
    let (texts, system) = (&ctx.texts.tray, ctx.system);
    let mut tiles = Vec::new();
    if let Some(network) = &system.network {
        let (symbol, label, on) = network_state(network, ctx);
        let msg = match &network.wifi {
            Some(wifi) if grouped(ctx) => Msg::System(Do::EnableWifi(!wifi.enabled)),
            None if grouped(ctx) => Msg::System(Do::Page(Page::Network)),
            _ => Msg::Flyout(Kind::Network, Page::Main),
        };
        let page = Some(Page::Network);
        tiles.push(Tile {
            symbol,
            label,
            on,
            msg,
            page,
        });
    }
    if let Some(bluetooth) = &system.bluetooth {
        let device = bluetooth.devices.iter().find(|device| device.connected);
        let name = device.map_or(&texts.bluetooth, |device| &device.name);
        tiles.push(Tile {
            symbol: Symbol::Bluetooth,
            label: name.clone(),
            on: bluetooth.enabled,
            msg: Msg::System(Do::EnableBluetooth(!bluetooth.enabled)),
            page: Some(Page::Bluetooth),
        });
    }
    tiles.push(Tile {
        symbol: Symbol::Moon,
        label: ctx.texts.notices.do_not_disturb.clone(),
        on: ctx.store.do_not_disturb,
        msg: Msg::System(Do::Quiet),
        page: None,
    });
    // Agrupados, la configuración va al pie del panel.
    if let Some(msg) = all_settings(ctx).filter(|_| !grouped(ctx)) {
        tiles.push(Tile {
            symbol: Symbol::Gear,
            label: ctx.texts.tray.all_settings.clone(),
            on: false,
            msg,
            page: None,
        });
    }
    tiles
}

/// Abre el panel de control, si está instalado.
fn all_settings(ctx: &Ctx) -> Option<Msg> {
    ctx.catalog.apps.get(CONTROL_PANEL)?;
    Some(Msg::Launch {
        app: CONTROL_PANEL.into(),
        action: None,
    })
}

/// Verdadero si los ajustes rápidos llevan pie.
fn has_footer(ctx: &Ctx) -> bool {
    ctx.system.battery.is_some() || all_settings(ctx).is_some()
}

/// Símbolo, nombre y si está encendida.
fn network_state(network: &Network, ctx: &Ctx) -> (Symbol, String, bool) {
    let texts = &ctx.texts.tray;
    if let Some(point) = network.point() {
        (wifi_symbol(point.strength), point.name.clone(), true)
    } else if let Some(wifi) = &network.wifi {
        (Symbol::Wifi4, texts.wifi.clone(), wifi.enabled)
    } else {
        let on = network.wired == Some(Link::Up);
        (Symbol::Ethernet, texts.wired.clone(), on)
    }
}

/// Controles deslizantes: tipo, valor y símbolo. El del volumen silencia al tocarlo.
fn sliders(ctx: &Ctx) -> Vec<(Slider, u32)> {
    let brightness = ctx
        .system
        .brightness
        .map(|value| (Slider::Brightness, value.into()));
    let volume = ctx
        .system
        .audio
        .as_ref()
        .map(|audio| (Slider::Volume, audio.percent));
    [brightness, volume].into_iter().flatten().collect()
}

/// Fila con el símbolo, el control y, si hace falta, un botón al final.
fn slider_row(
    (kind, value): (Slider, u32),
    end: Option<Node<Msg>>,
    width: f32,
    height: f32,
    ctx: &mut Ctx,
) -> Children {
    let middle = (height - 32.0) / 2.0;
    let icon = match kind {
        Slider::Brightness => {
            let icon = ctx.symbol(Symbol::Brightness, 16, ctx.skin.colors.panel_text);
            area(32.0, 32.0, vec![((8.0, 8.0), icon)])
        }
        _ => lists::mute_button(ctx),
    };
    let mut children = vec![
        ((0.0, middle), icon),
        ((40.0, middle), slider(kind, value, (width - 80.0, 32.0), ctx)),
    ];
    if let Some(end) = end {
        children.push(((width - 32.0, middle), end));
    }
    children
}

/// Botones por fila en los ajustes rápidos.
const QUICK_COLUMNS: i32 = 3;

pub fn quick_size(ctx: &Ctx) -> (i32, i32) {
    let Some(metrics) = ctx.skin.quick_settings else {
        return (1, 1);
    };
    let rows = (tiles(ctx).len() as i32 + QUICK_COLUMNS - 1) / QUICK_COLUMNS;
    let sliders = sliders(ctx).len() as i32;
    let mut height = metrics.side + rows * metrics.button.pitch_y;
    height += sliders * metrics.slider_height + metrics.slider_margin;
    if has_footer(ctx) {
        height += metrics.footer;
    }
    (metrics.width, height)
}

pub fn quick((width, height): (f32, f32), ctx: &mut Ctx) -> Children {
    let Some(metrics) = ctx.skin.quick_settings else {
        return Vec::new();
    };
    let colors = ctx.skin.colors;
    let button = metrics.button;
    let (wide, tall) = (button.width as f32, button.height as f32);
    let mut children = Vec::new();
    let tiles = tiles(ctx);
    let rows = (tiles.len() as i32 + QUICK_COLUMNS - 1) / QUICK_COLUMNS;
    for (index, tile) in (0..).zip(tiles) {
        let x = metrics.side + index % QUICK_COLUMNS * button.pitch_x;
        let y = metrics.side + index / QUICK_COLUMNS * button.pitch_y;
        let (x, y) = (x as f32, y as f32);
        let color = if tile.on {
            colors.accent_text
        } else {
            colors.panel_text
        };
        let back = control(ctx)
            .filled(if tile.on { colors.accent } else { colors.quick_tile })
            .border(1.0, colors.control_border);
        let hover = back.border(1.0, colors.panel_text_secondary);
        let icon = ctx.symbol(tile.symbol, 16, color);
        // Con lista, la mitad derecha la abre.
        let first = if tile.page.is_some() { wide / 2.0 } else { wide };
        let center = |width: f32| ((width - 16.0) / 2.0, (tall - 16.0) / 2.0);
        let mut parts = vec![(
            (0.0, 0.0),
            area(first, tall, vec![(center(first), icon)]).on(tile.msg),
        )];
        if let Some(page) = tile.page {
            let arrow = ctx.symbol(Symbol::Next, 16, color);
            let more = area(first, tall, vec![(center(first), arrow)]);
            parts.push(((first, 0.0), more.on(Msg::System(Do::Page(page)))));
            let line = Node::space(1.0, tall).style(fill(colors.control_border));
            parts.push(((first, 0.0), line));
        }
        children.push(((x, y), area(wide, tall, parts).style(back).hover(hover)));
        let label = Label::new(tile.label, colors.panel_text).align(Align::Center);
        let place = (x - 4.0, y + tall + 7.0);
        children.push((place, text(label, wide + 8.0, 20.0)));
    }

    let side = metrics.side as f32 - 8.0;
    let row = metrics.slider_height as f32;
    let mut y = (metrics.side + rows * button.pitch_y) as f32;
    for item in sliders(ctx) {
        let end = (item.0 == Slider::Volume)
            .then(|| icon_button(Symbol::Next, 32.0, Msg::System(Do::Page(Page::Outputs)), ctx));
        let inner = width - 2.0 * side;
        let parts = slider_row(item, end, inner, row, ctx);
        children.push(((side, y), area(inner, row, parts)));
        y += row;
    }
    if has_footer(ctx) {
        let footer = metrics.footer as f32;
        let top = height - footer;
        let mut parts = Vec::new();
        if let Some(battery) = ctx.system.battery {
            let icon = tray::glyph(Glyph::Battery(battery), 16, colors.panel_text, ctx);
            let label = Label::new(battery_tip(ctx).unwrap_or_default(), colors.panel_text);
            parts.push(((15.0, (footer - 16.0) / 2.0), icon));
            parts.push(((40.0, 0.0), text(label, width - 96.0, footer)));
        }
        if let Some(msg) = all_settings(ctx) {
            let button = icon_button(Symbol::Gear, 32.0, msg, ctx);
            parts.push(((width - 44.0, (footer - 32.0) / 2.0), button));
        }
        // El borde del panel va por encima.
        let style = Style::fill(ctx.skin.fills.panel_footer);
        let line = Node::space(width, 1.0).style(fill(colors.panel_line));
        children.push(((0.0, top), area(width, footer, parts).style(style)));
        children.push(((0.0, top), line));
    }
    children
}

/// Botones por fila en el centro de actividades.
const CENTER_COLUMNS: i32 = 4;

pub fn center(flyout: &Flyout, (width, height): (f32, f32), ctx: &mut Ctx, fonts: &mut Fonts) -> Children {
    let Some(metrics) = ctx.skin.action_center else {
        return Vec::new();
    };
    let colors = ctx.skin.colors;
    let tile = metrics.tile;
    let (wide, tall, gap) = (tile.width as f32, tile.height as f32, tile.gap as f32);
    let side = metrics.side as f32;
    let tiles = tiles(ctx);
    let rows = (tiles.len() as i32 + CENTER_COLUMNS - 1) / CENTER_COLUMNS;
    let mut children = Vec::new();

    // El volumen tiene su panel: acá va solo el brillo.
    let brightness = ctx
        .system
        .brightness
        .map(|value| (Slider::Brightness, value.into()));
    let sliders = if brightness.is_some() { 48.0 } else { 0.0 };
    let bottom = height - metrics.bottom as f32 - sliders;
    if let Some(item) = brightness {
        let inner = width - 2.0 * side;
        let parts = slider_row(item, None, inner, 48.0, ctx);
        children.push(((side, bottom), area(inner, 48.0, parts)));
    }
    let top = bottom - rows as f32 * (tall + gap) + gap;
    for (index, item) in (0..).zip(tiles) {
        let x = side + (index % CENTER_COLUMNS) as f32 * (wide + gap);
        let y = top + (index / CENTER_COLUMNS) as f32 * (tall + gap);
        let (back, color) = if item.on {
            (colors.accent, colors.accent_text)
        } else {
            (colors.quick_tile, colors.panel_text)
        };
        let icon = ctx.symbol(item.symbol, 16, color);
        let label = Label::new(item.label, color);
        let parts = vec![
            ((8.0, 9.0), icon),
            ((8.0, tall - 25.0), text(label, wide - 12.0, 18.0)),
        ];
        let style = fill(back);
        let node = area(wide, tall, parts)
            .style(style)
            .hover(style.border(2.0, colors.panel_text_secondary))
            .on(item.msg);
        children.push(((x, y), node));
    }

    let list = top - 48.0;
    let notices = &ctx.system.notices;
    if notices.is_empty() {
        children.push((
            (0.0, 0.0),
            super::empty(&ctx.texts.notices.none, width, list, ctx),
        ));
    } else {
        let all = notices.iter().map(|saved| saved.notice.id).collect();
        let clear = Msg::System(Do::Dismiss(all));
        let (length, node) = link(&ctx.texts.notices.clear_long, clear, ctx, fonts);
        children.push(((width - side - length, top - 38.0), node));
        let inner = width - 2.0 * side;
        let rows = notices::list(inner, ctx, fonts);
        let list = super::scrolled(rows, flyout.scroll, inner, list - side);
        children.push(((side, side), list));
    }
    children
}
