//! Paneles que se abren junto al reloj: sonido, red, calendario, notificaciones e íconos ocultos.

mod calendar;
mod lists;
mod settings;

use jiff::{Span, ZonedDateTime, civil::Date};
use wlwm_theme::{Color, TrayLayout};
use wlwm_ui::{Align, Fonts, Label, Length, Node, Style};

use crate::{
    bus::network::Security,
    field::Field,
    images::Symbol,
    notices, tray,
    view::{Ctx, Msg, area, fill, text},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Íconos ocultos.
    Hidden,
    Volume,
    Network,
    Bluetooth,
    Battery,
    /// Con los indicadores agrupados, trae las notificaciones arriba.
    Calendar,
    /// Notificaciones y botones, en toda la altura.
    Center,
    /// Ajustes rápidos.
    Quick,
    /// Notificaciones solas, arriba del calendario.
    Notices,
}

/// Lo que se ve de un panel que tiene varias partes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Main,
    Network,
    Bluetooth,
    /// Salidas de sonido.
    Outputs,
}

/// Lo que se puede hacer desde un panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Page(Page),
    Mute,
    /// Control deslizante. El valor sale de dónde se lo toca.
    Slide(Slider),
    Output(String),
    EnableWifi(bool),
    /// Abre o cierra el detalle de una red.
    ChooseNetwork(String),
    ConnectNetwork(String),
    DisconnectNetwork(String),
    /// Usa la contraseña escrita.
    AcceptPassword,
    CancelPassword,
    EnableBluetooth(bool),
    /// Conecta o desconecta un dispositivo.
    Device(String, bool),
    /// «No molestar».
    Quiet,
    /// Meses para adelante o para atrás. Cero: el actual.
    Month(i32),
    /// Tocar una notificación.
    OpenNotice(u32),
    Action(u32, String),
    Dismiss(Vec<u32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    Volume,
    Brightness,
    /// Volumen de un programa.
    Stream(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flyout {
    pub kind: Kind,
    pub page: Page,
    /// Red con el detalle abierto.
    pub network: Option<String>,
    pub password: Option<Field>,
    /// Red que rechazó la conexión.
    pub failed: Option<String>,
    /// Meses desde el actual.
    pub month: i32,
    /// Lo que se corrió la lista.
    pub scroll: f32,
}

type Children = Vec<((f32, f32), Node<Msg>)>;

impl Flyout {
    pub fn new(kind: Kind, page: Page) -> Self {
        Self {
            kind,
            page,
            network: None,
            password: None,
            failed: None,
            month: 0,
            scroll: 0.0,
        }
    }

    /// Tamaño, sin pasarse del lugar libre.
    pub fn size(&self, (width, height): (i32, i32), ctx: &Ctx, fonts: &mut Fonts) -> (i32, i32) {
        let skin = ctx.skin;
        let list = skin.network_flyout;
        let wanted = match self.kind {
            Kind::Hidden => {
                let count = ctx.system.split_tray(&ctx.store.tray_shown).1.len() as i32;
                let columns = count.clamp(1, skin.tray.hidden_columns);
                let rows = (count + skin.tray.hidden_columns - 1) / skin.tray.hidden_columns;
                (
                    columns * skin.tray.hidden_cell,
                    rows.max(1) * skin.tray.hidden_cell,
                )
            }
            Kind::Volume | Kind::Battery => {
                let size = skin
                    .volume_flyout
                    .map_or((list.width, 120), |size| (size.width, size.height));
                let extra = if self.page == Page::Outputs {
                    lists::outputs_height(ctx)
                } else {
                    0
                };
                (size.0, size.1 + extra)
            }
            Kind::Network => (list.width, list.height),
            Kind::Bluetooth => {
                let rows = lists::devices_height(ctx);
                (list.width, (HEADER as i32 + rows).min(list.height))
            }
            Kind::Calendar => (skin.calendar.width, skin.calendar.height),
            Kind::Center => (
                skin.action_center.map_or(list.width, |center| center.width),
                height,
            ),
            Kind::Quick if self.page == Page::Main => settings::quick_size(ctx),
            Kind::Quick => (list.width, list.height),
            Kind::Notices => {
                let wide = skin.notification_center.map_or(list.width, |center| center.width);
                (wide, notices::panel_height(wide, ctx, fonts))
            }
        };
        (wanted.0.min(width).max(1), wanted.1.min(height).max(1))
    }

    pub fn view(&self, size: (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        self.view_at(&ZonedDateTime::now(), size, ctx, fonts)
    }

    /// Como se ve en el momento `now`.
    pub fn view_at(
        &self,
        now: &ZonedDateTime,
        (width, height): (i32, i32),
        ctx: &mut Ctx,
        fonts: &mut Fonts,
    ) -> Node<Msg> {
        let size = (width as f32, height as f32);
        let children = match (self.kind, self.page) {
            (Kind::Hidden, _) => hidden(ctx),
            (Kind::Volume, _) => settings::volume(self, size, ctx),
            (Kind::Battery, _) => settings::battery(size, ctx),
            (Kind::Quick, Page::Main) => settings::quick(size, ctx),
            (Kind::Quick, Page::Outputs) => lists::outputs_page(self, size, ctx),
            (Kind::Network, _) | (Kind::Quick, Page::Network) => lists::networks(self, size, ctx, fonts),
            (Kind::Bluetooth, _) | (Kind::Quick, Page::Bluetooth) => lists::devices(self, size, ctx),
            (Kind::Calendar, _) => calendar::view(now, shown_month(now.date(), self.month), size, ctx, fonts),
            (Kind::Center, _) => settings::center(self, size, ctx, fonts),
            (Kind::Notices, _) => notices::panel(self.scroll, size, ctx, fonts),
        };
        let colors = ctx.skin.colors;
        let style = Style::fill(colors.panel_background)
            .border(1.0, colors.panel_border)
            .radius(ctx.skin.radius.panel);
        area(size.0, size.1, children).style(style).on(Msg::Nothing)
    }

    /// Red a la que se le está escribiendo la contraseña, si ya se puede usar.
    pub fn typed_password(&self) -> Option<(String, String)> {
        // WPA pide entre 8 y 64; WEP, desde 5.
        let password = self.password.as_ref()?.text();
        (password.chars().count() >= 5).then(|| Some((self.network.clone()?, password)))?
    }
}

/// Primer día del mes que está a `months` del actual.
fn shown_month(today: Date, months: i32) -> Date {
    let first = today.first_of_month();
    let span = Span::new().try_months(months);
    span.and_then(|span| first.checked_add(span)).unwrap_or(first)
}

/// Alto del renglón de arriba de una lista.
const HEADER: f32 = 48.0;
/// De lo que hay en un panel al borde.
const SIDE: f32 = 16.0;

fn hidden(ctx: &mut Ctx) -> Children {
    let system = ctx.system;
    let metrics = ctx.skin.tray;
    let color = ctx.skin.colors.panel_text;
    let cell = metrics.hidden_cell as f32;
    let middle = (cell - metrics.icon_size as f32) / 2.0;
    let mut children = Vec::new();
    let (_, items) = system.split_tray(&ctx.store.tray_shown);
    for (index, item) in (0..).zip(items) {
        let place = (index % metrics.hidden_columns, index / metrics.hidden_columns);
        let shown = tray::shown_icon(item, &ctx.skin.themes.icons);
        let icon = tray::icon(&shown, metrics.icon_size, color, ctx);
        let node = area(cell, cell, vec![((middle, middle), icon)])
            .hover(control(ctx).filled(ctx.skin.colors.row_hover))
            .on(Msg::TrayIcon(item.key.clone()));
        children.push(((place.0 as f32 * cell, place.1 as f32 * cell), node));
    }
    children
}

/// Fondo de lo que se toca, con las esquinas de la skin.
fn control(ctx: &Ctx) -> Style {
    Style::default().radius(ctx.skin.radius.control)
}

/// Botón con un símbolo en el medio.
pub fn icon_button(symbol: Symbol, size: f32, msg: Msg, ctx: &mut Ctx) -> Node<Msg> {
    let color = ctx.skin.colors.panel_text;
    let icon = ctx.symbol(symbol, 16, color);
    let middle = (size - 16.0) / 2.0;
    area(size, size, vec![((middle, middle), icon)])
        .hover(control(ctx).filled(ctx.skin.colors.row_hover))
        .on(msg)
}

/// Botón con texto. El principal va del color de acento.
pub fn push_button(label: &str, main: bool, size: (f32, f32), msg: Msg, ctx: &Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let look = if main {
        (colors.accent, colors.accent_text, colors.control_border)
    } else {
        (
            colors.control_background,
            colors.panel_text,
            colors.control_border,
        )
    };
    button(label, look, size, msg, ctx)
}

/// Botón con texto, con colores de fondo, letra y borde.
pub fn button(
    label: &str,
    (back, color, edge): (Color, Color, Color),
    (width, height): (f32, f32),
    msg: Msg,
    ctx: &Ctx,
) -> Node<Msg> {
    let label = Label::new(label, color).align(Align::Center);
    let border = control(ctx).border(1.0, edge);
    area(
        width,
        height,
        vec![((8.0, 0.0), text(label, width - 16.0, height))],
    )
    .style(border.filled(back))
    .hover(
        border
            .filled(back)
            .border(1.0, ctx.skin.colors.panel_text_secondary),
    )
    .on(msg)
}

/// Texto que se puede tocar, del ancho que ocupa.
fn link(label: &str, msg: Msg, ctx: &Ctx, fonts: &mut Fonts) -> (f32, Node<Msg>) {
    let label = Label::new(label, ctx.skin.colors.panel_link);
    let width = fonts.measure(&label, 300.0).0 + 1.0;
    (width, text(label, width, 24.0).on(msg))
}

/// Interruptor.
fn switch(on: bool, msg: Msg, ctx: &Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let pill = Style::default().radius(10);
    let (style, knob, x) = if on {
        (pill.filled(colors.accent), colors.accent_text, 24.0)
    } else {
        let border = pill.border(1.0, colors.panel_text_secondary);
        (border, colors.panel_text_secondary, 4.0)
    };
    let knob = Node::space(12.0, 12.0).style(fill(knob).radius(6));
    area(40.0, 20.0, vec![((x, 4.0), knob)]).style(style).on(msg)
}

/// Ancho de lo que se arrastra en un control deslizante.
fn knob_width(ctx: &Ctx) -> f32 {
    if ctx.skin.radius.control > 0 { 20.0 } else { 8.0 }
}

/// `value` va de 0 a 100; lo que pase no se dibuja.
fn slider(kind: Slider, value: u32, (width, height): (f32, f32), ctx: &Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let round = ctx.skin.radius.control > 0;
    let knob = knob_width(ctx);
    let at = (width - knob) * value.min(100) as f32 / 100.0;
    let thick = if round { 4.0 } else { 2.0 };
    let line = |width: f32, color| {
        let style = fill(color).radius(if round { 2 } else { 0 });
        Node::space(width.max(0.0), thick).style(style)
    };
    let top = (height - thick) / 2.0;
    let mut children = vec![
        ((0.0, top), line(width, colors.slider_track)),
        ((0.0, top), line(at + knob / 2.0, colors.accent)),
    ];
    if round {
        let back = Node::space(knob, knob).style(
            fill(colors.control_background)
                .border(1.0, colors.control_border)
                .radius(10),
        );
        let dot = Node::space(12.0, 12.0).style(fill(colors.accent).radius(6));
        children.push(((at, (height - knob) / 2.0), back));
        children.push(((at + 4.0, (height - 12.0) / 2.0), dot));
    } else {
        let bar = Node::space(knob, 24.0).style(fill(colors.accent).radius(4));
        children.push(((at, (height - 24.0) / 2.0), bar));
    }
    area(width, height, children).on(Msg::System(Do::Slide(kind)))
}

/// Valor de un control de `width` si se lo toca en `x`.
pub fn slider_value(x: f32, width: f32, ctx: &Ctx) -> u32 {
    let knob = knob_width(ctx);
    let part = (x - knob / 2.0) / (width - knob).max(1.0);
    (part.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Renglón de arriba: volver, título e interruptor.
fn header(title: &str, back: bool, enabled: Option<(bool, Do)>, width: f32, ctx: &mut Ctx) -> Children {
    let label = Label::new(title, ctx.skin.colors.panel_text).size(14).bold();
    let mut children = Vec::new();
    let mut x = SIDE;
    if back {
        let msg = Msg::System(Do::Page(Page::Main));
        children.push(((8.0, 8.0), icon_button(Symbol::Back, 32.0, msg, ctx)));
        x = 48.0;
    }
    children.push(((x, 0.0), text(label, width - x - 72.0, HEADER)));
    if let Some((on, change)) = enabled {
        let switch = switch(on, Msg::System(change), ctx);
        children.push(((width - SIDE - 40.0, 14.0), switch));
    }
    children
}

/// Lista que se corre con la rueda.
fn scrolled(rows: Vec<Node<Msg>>, scroll: f32, width: f32, height: f32) -> Node<Msg> {
    let list = Node::column(rows).width(Length::Fixed(width));
    Node::scroll(list, scroll)
        .width(Length::Fixed(width))
        .height(Length::Fixed(height.max(0.0)))
}

/// Texto secundario en el medio de un panel vacío.
pub fn empty(message: &str, width: f32, height: f32, ctx: &Ctx) -> Node<Msg> {
    let color = ctx.skin.colors.panel_text_secondary;
    let label = Label::new(message, color).align(Align::Center);
    let label = text(label, width - 2.0 * SIDE, height);
    area(width, height, vec![((SIDE, 0.0), label)])
}

/// Con paneles separados, los ajustes rápidos no existen.
fn grouped(ctx: &Ctx) -> bool {
    ctx.skin.tray.layout == TrayLayout::Grouped
}

/// Si para usar la red hay que escribir una contraseña.
fn is_secure(security: Security) -> bool {
    security != Security::Open
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn months_change_with_the_year() {
        let today = date(2026, 1, 31);
        assert_eq!(shown_month(today, 0), date(2026, 1, 1));
        assert_eq!(shown_month(today, -1), date(2025, 12, 1));
        assert_eq!(shown_month(today, 13), date(2027, 2, 1));
        assert_eq!(shown_month(today, i32::MAX), date(2026, 1, 1));
    }

    #[test]
    fn a_short_password_is_not_used() {
        let mut flyout = Flyout::new(Kind::Network, Page::Main);
        flyout.network = Some("/1".into());
        assert_eq!(flyout.typed_password(), None);
        let mut field = Field::default();
        field.insert("1234");
        flyout.password = Some(field.clone());
        assert_eq!(flyout.typed_password(), None);
        field.insert("5");
        flyout.password = Some(field);
        assert_eq!(flyout.typed_password(), Some(("/1".into(), "12345".into())));
    }
}
