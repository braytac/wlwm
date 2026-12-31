//! Lo que va en la barra junto al reloj: íconos de otros programas e indicadores del equipo.

use wlwm_theme::{ClockAlign, Color, TrayLayout};
use wlwm_ui::{Align, Label, Node, Style};
use wlwm_xdg::icons::is_windows_look;

use crate::{
    audio::Audio,
    bus::{
        battery::{Battery, State},
        network::{Link, Network, bars},
        tray::{Icon, Item},
    },
    flyout::{Do, Kind, Page},
    i18n::Texts,
    i18n::filled,
    images::Symbol,
    view::{Ctx, Msg, area, fill, text},
};

/// Entre un reloj alineado a la derecha y «Mostrar escritorio».
const CLOCK_MARGIN: f32 = 4.0;

/// Una parte de la bandeja, de izquierda a derecha.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub width: i32,
    pub msg: Msg,
    piece: Piece,
}

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Icon(Item),
    /// Uno o varios indicadores que se usan como un solo botón.
    Glyphs(Vec<Glyph>),
    Language(String),
    Clock,
    /// Vacío, para separar.
    Gap,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Glyph {
    Symbol(Symbol),
    Battery(Battery),
}

pub fn parts(ctx: &Ctx) -> Vec<Part> {
    let (metrics, system) = (ctx.skin.tray, ctx.system);
    let part = |width, msg, piece| Part { width, msg, piece };
    let symbol = |width, symbol, msg| part(width, msg, Piece::Glyphs(vec![Glyph::Symbol(symbol)]));
    let grouped = metrics.layout == TrayLayout::Grouped;
    let (visible, hidden) = system.split_tray(&ctx.store.tray_shown);

    let mut parts = Vec::new();
    if !hidden.is_empty() {
        let msg = Msg::Flyout(Kind::Hidden, Page::Main);
        parts.push(symbol(metrics.chevron_width, Symbol::ChevronUp, msg));
    }
    parts.extend(visible.into_iter().map(|item| {
        let msg = Msg::TrayIcon(item.key.clone());
        part(metrics.cell, msg, Piece::Icon(item.clone()))
    }));
    if system
        .bluetooth
        .as_ref()
        .is_some_and(|bluetooth| bluetooth.enabled)
    {
        let msg = if grouped {
            Msg::Flyout(Kind::Quick, Page::Bluetooth)
        } else {
            Msg::Flyout(Kind::Bluetooth, Page::Main)
        };
        parts.push(symbol(metrics.cell, Symbol::Bluetooth, msg));
    }
    let language = system.keyboard.layouts.get(system.keyboard.active);
    let language = language
        .filter(|_| system.keyboard.layouts.len() > 1)
        .map(|name| {
            let short = language_code(name);
            part(metrics.language_width, Msg::Layouts, Piece::Language(short))
        });

    let battery = system.battery.map(Glyph::Battery);
    let network = system
        .network
        .as_ref()
        .map(|network| Glyph::Symbol(network_symbol(network)));
    let volume = system
        .audio
        .as_ref()
        .map(|audio| Glyph::Symbol(volume_symbol(audio)));
    let unread = system.unread || ctx.store.do_not_disturb;
    if grouped {
        parts.extend(language);
        let glyphs: Vec<Glyph> = [network, volume, battery].into_iter().flatten().collect();
        // Sin nada que mostrar queda «No molestar», con su campana.
        let glyphs = if glyphs.is_empty() {
            vec![Glyph::Symbol(Symbol::Bell)]
        } else {
            glyphs
        };
        let width = metrics.cell * glyphs.len() as i32 + 2 * metrics.padding;
        let msg = Msg::Flyout(Kind::Quick, Page::Main);
        parts.push(part(width, msg, Piece::Glyphs(glyphs)));
        parts.push(part(metrics.gap, Msg::Nothing, Piece::Gap));
        let mark = if unread { metrics.notices_width } else { 0 };
        let msg = Msg::Flyout(Kind::Calendar, Page::Main);
        parts.push(part(ctx.skin.taskbar.clock_width + mark, msg, Piece::Clock));
    } else {
        let separate = [
            (battery, Kind::Battery),
            (network, Kind::Network),
            (volume, Kind::Volume),
        ];
        parts.extend(separate.into_iter().filter_map(|(glyph, kind)| {
            let msg = Msg::Flyout(kind, Page::Main);
            Some(part(metrics.cell, msg, Piece::Glyphs(vec![glyph?])))
        }));
        parts.extend(language);
        let msg = Msg::Flyout(Kind::Calendar, Page::Main);
        parts.push(part(ctx.skin.taskbar.clock_width, msg, Piece::Clock));
        let bell = match (ctx.store.do_not_disturb, system.unread) {
            (true, _) => Symbol::Moon,
            (false, true) => Symbol::NoticesNew,
            (false, false) => Symbol::Notices,
        };
        let msg = Msg::Flyout(Kind::Center, Page::Main);
        parts.push(symbol(metrics.notices_width, bell, msg));
    }
    parts
}

/// Tres letras, como en Windows. Las distribuciones se llaman en inglés.
fn language_code(name: &str) -> String {
    let own = [
        ("Spanish", "ESP"),
        ("German", "DEU"),
        ("Dutch", "NLD"),
        ("Swedish", "SVE"),
        ("Czech", "CES"),
        ("Greek", "ΕΛ"),
        ("Croatian", "HRV"),
    ];
    let own = own.iter().find(|(english, _)| name.starts_with(english));
    own.map_or_else(
        || name.chars().take(3).collect::<String>().to_uppercase(),
        |(_, code)| (*code).to_owned(),
    )
}

pub fn width(ctx: &Ctx) -> i32 {
    parts(ctx).iter().map(|part| part.width).sum()
}

/// `clock` es la hora y la fecha; `open`, lo que se está mostrando.
pub fn view(part: &Part, clock: &(String, String), open: Option<Kind>, ctx: &mut Ctx) -> Node<Msg> {
    let (width, height) = (part.width as f32, ctx.skin.taskbar.height as f32);
    let (metrics, colors) = (ctx.skin.tray, ctx.skin.colors);
    let color = colors.taskbar_text;
    let size = metrics.icon_size as f32;
    let middle = (height - size) / 2.0;
    let mut children = Vec::new();
    if part.piece != Piece::Gap {
        let inset = metrics.inset as f32;
        let back = Node::space(width, height - 2.0 * inset);
        let style = |color| fill(color).radius(ctx.skin.radius.control);
        let lit = matches!(&part.msg, Msg::Flyout(kind, Page::Main) if Some(*kind) == open);
        let back = if lit {
            back.style(style(colors.taskbar_button_open))
        } else {
            back.hover(style(colors.taskbar_button_hover))
        };
        children.push(((0.0, inset), back));
    }
    match &part.piece {
        Piece::Gap => {}
        Piece::Icon(item) => {
            let shown = shown_icon(item, &ctx.skin.themes.icons);
            let icon = icon(&shown, metrics.icon_size, color, ctx);
            children.push((((width - size) / 2.0, middle), icon));
        }
        Piece::Glyphs(glyphs) => {
            let cell = if glyphs.len() > 1 {
                metrics.cell as f32
            } else {
                width
            };
            let first = (width - cell * glyphs.len() as f32) / 2.0;
            for (index, item) in glyphs.iter().enumerate() {
                let x = first + cell * index as f32 + (cell - size) / 2.0;
                children.push(((x, middle), glyph(*item, metrics.icon_size, color, ctx)));
            }
        }
        Piece::Language(name) => {
            let label = Label::new(name.as_str(), color).align(Align::Center);
            children.push(((0.0, 0.0), text(label, width, height)));
        }
        Piece::Clock => {
            let taskbar = ctx.skin.taskbar;
            let mut wide = width;
            // La marca de avisos va a la derecha de la hora.
            if width > taskbar.clock_width as f32 {
                wide = taskbar.clock_width as f32;
                let (symbol, color) = if ctx.store.do_not_disturb {
                    (Symbol::Moon, color)
                } else {
                    (Symbol::Bell, colors.accent)
                };
                let mark = ctx.symbol(symbol, metrics.icon_size, color);
                children.push(((wide + (width - wide - size) / 2.0 - 2.0, middle), mark));
            }
            let (align, space) = match taskbar.clock_align {
                ClockAlign::Center => (Align::Center, 0.0),
                ClockAlign::Right => (Align::End, CLOCK_MARGIN),
            };
            let (first, second) = taskbar.clock_lines;
            // Una barra baja muestra solo la hora.
            let lines = [(&clock.0, first), (&clock.1, second)];
            for (content, center) in lines.into_iter().filter(|(_, center)| *center > 0) {
                let label = Label::new(content.as_str(), color).align(align);
                children.push(((0.0, center as f32 - 8.0), text(label, wide - space, 16.0)));
            }
        }
    }
    area(width, height, children).on(part.msg.clone())
}

/// Lo que se dibuja para `item`. Con los íconos de las apariencias de Windows, CopyQ se muestra con el
/// de pegar del tema y no con sus tijeras, que manda ya dibujadas.
pub fn shown_icon(item: &Item, icon_themes: &[String]) -> Icon {
    if item.id.starts_with("CopyQ") && is_windows_look(icon_themes) {
        Icon::Name {
            name: "edit-paste".into(),
            folder: None,
        }
    } else {
        item.icon.clone()
    }
}

/// Ícono de otro programa, o uno genérico si no manda ninguno.
pub fn icon(icon: &Icon, size: i32, color: Color, ctx: &mut Ctx) -> Node<Msg> {
    match icon {
        Icon::None => ctx.symbol(Symbol::App, size, color),
        Icon::Name { name, folder } => {
            let image = ctx.images.icon_in(name, folder.as_deref(), size, Some(color));
            crate::view::image(image, size)
        }
        Icon::Pixels(image) => crate::view::image(Some(image.clone()), size),
    }
}

pub fn glyph(glyph: Glyph, size: i32, color: Color, ctx: &mut Ctx) -> Node<Msg> {
    let battery = match glyph {
        Glyph::Symbol(symbol) => return ctx.symbol(symbol, size, color),
        Glyph::Battery(battery) => battery,
    };
    // Medidas del dibujo, que es de 16.
    let unit = size as f32 / 16.0;
    let full = (10.0 * f32::from(battery.percent) / 100.0).max(1.0);
    let charging = battery.state == State::Charging;
    // El rayo se tiene que ver sobre la parte llena.
    let level = if charging {
        Color {
            a: color.a / 3,
            ..color
        }
    } else {
        color
    };
    let mut parts = vec![
        ((0.0, 0.0), ctx.symbol(Symbol::Battery, size, color)),
        (
            (2.0 * unit, 5.5 * unit),
            Node::space(full * unit, 5.0 * unit).style(Style::fill(level)),
        ),
    ];
    if charging {
        parts.push(((-unit, 0.0), ctx.symbol(Symbol::Charging, size, color)));
    }
    area(size as f32, size as f32, parts)
}

pub fn volume_symbol(audio: &Audio) -> Symbol {
    match audio.percent {
        _ if audio.muted => Symbol::VolumeMute,
        0 => Symbol::Volume0,
        1..34 => Symbol::Volume1,
        34..67 => Symbol::Volume2,
        _ => Symbol::Volume3,
    }
}

pub fn wifi_symbol(strength: u8) -> Symbol {
    match bars(strength) {
        1 => Symbol::Wifi1,
        2 => Symbol::Wifi2,
        3 => Symbol::Wifi3,
        _ => Symbol::Wifi4,
    }
}

fn network_symbol(network: &Network) -> Symbol {
    if network.wired == Some(Link::Up) {
        Symbol::Ethernet
    } else if let Some(point) = network.point() {
        wifi_symbol(point.strength)
    } else {
        Symbol::Offline
    }
}

/// Lo que dice al dejar el puntero encima.
pub fn tip(msg: &Msg, ctx: &Ctx, date: impl FnOnce(&Texts) -> String) -> Option<String> {
    let (texts, system) = (&ctx.texts.tray, ctx.system);
    let kind = match msg {
        Msg::TrayIcon(key) => {
            let item = system.tray.iter().find(|item| item.key == *key)?;
            return Some(item.tip.clone());
        }
        Msg::Layouts => {
            let name = system.keyboard.layouts.get(system.keyboard.active)?;
            return Some(filled(&texts.keyboard, &[name]));
        }
        Msg::Flyout(_, Page::Bluetooth) => return Some(texts.bluetooth.clone()),
        Msg::Flyout(kind, _) => kind,
        _ => return None,
    };
    let lines = |tips: [Option<String>; 3]| {
        let tips: Vec<String> = tips.into_iter().flatten().collect();
        (!tips.is_empty()).then(|| tips.join(" · "))
    };
    match kind {
        Kind::Hidden => Some(texts.hidden.clone()),
        Kind::Volume => volume_tip(ctx),
        Kind::Network => network_tip(ctx),
        Kind::Battery => battery_tip(ctx),
        Kind::Quick => lines([network_tip(ctx), volume_tip(ctx), battery_tip(ctx)])
            .or_else(|| Some(ctx.texts.notices.do_not_disturb.clone())),
        Kind::Bluetooth => Some(texts.bluetooth.clone()),
        Kind::Calendar | Kind::Notices => Some(date(ctx.texts)),
        Kind::Center => Some(ctx.texts.notices.center.clone()),
    }
}

fn volume_tip(ctx: &Ctx) -> Option<String> {
    let texts = &ctx.texts.tray;
    let audio = ctx.system.audio.as_ref()?;
    let level = if audio.muted {
        texts.muted.clone()
    } else {
        filled(&texts.percent, &[&audio.percent.to_string()])
    };
    let output = audio.outputs.iter().find(|output| output.in_use);
    let name = output.map_or(&texts.volume, |output| &output.name);
    Some(filled(&texts.speakers, &[name, &level]))
}

fn network_tip(ctx: &Ctx) -> Option<String> {
    let texts = &ctx.texts.tray;
    let network = ctx.system.network.as_ref()?;
    let name = if network.wired == Some(Link::Up) {
        &texts.wired
    } else if let Some(point) = network.point() {
        &point.name
    } else {
        return Some(texts.disconnected.clone());
    };
    Some(if network.limited {
        filled(&texts.limited, &[name])
    } else {
        name.clone()
    })
}

pub fn battery_tip(ctx: &Ctx) -> Option<String> {
    let texts = &ctx.texts.tray;
    let battery = ctx.system.battery?;
    let percent = battery.percent.to_string();
    Some(match battery.state {
        State::Charging => filled(&texts.charging, &[&percent]),
        State::Discharging => filled(&texts.battery_left, &[&percent]),
        State::Full if battery.percent > 99 => texts.full.clone(),
        State::Full => filled(&texts.percent, &[&percent]),
    })
}

/// Lo que se cambia con la rueda sobre un indicador.
pub fn wheel(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::Flyout(Kind::Volume | Kind::Quick, _) | Msg::System(Do::Slide(_) | Do::Mute)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::tray::Status;

    #[test]
    fn copyq_shows_the_paste_icon_with_windows_icons() {
        let item = |id: &str| Item {
            key: String::new(),
            id: id.into(),
            title: String::new(),
            status: Status::Active,
            icon: Icon::None,
            tip: String::new(),
            is_menu: false,
            menu: None,
        };
        let themes = |name: &str| vec![name.to_owned()];
        let paste = Icon::Name {
            name: "edit-paste".into(),
            folder: None,
        };
        assert_eq!(shown_icon(&item("CopyQ_copyq"), &themes("Windows-7")), paste);
        assert_eq!(shown_icon(&item("CopyQ_copyq"), &themes("Papirus")), Icon::None);
        assert_eq!(shown_icon(&item("otro"), &themes("Windows-7")), Icon::None);
    }
}
