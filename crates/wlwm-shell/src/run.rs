//! Cuadro Ejecutar.

use wlwm_theme::Color;
use wlwm_ui::{Align, Fonts, Label, Node, Style};

use crate::{
    field::Field,
    images::Symbol,
    view::{Ctx, Msg, area, editable, fill, text},
};

pub const SIZE: (i32, i32) = (399, 186);

#[derive(Debug, Default)]
pub struct Run {
    pub field: Field,
    /// Lo último que no se pudo abrir.
    pub failed: Option<String>,
}

impl Run {
    pub fn view(&self, ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg> {
        let colors = ctx.skin.colors;
        let texts = &ctx.texts.run;
        let width = SIZE.0 as f32;
        let label = |content: &str| Label::new(content, colors.panel_text);
        let help = match &self.failed {
            Some(command) => texts.failed.replace("{}", command),
            None => texts.help.clone(),
        };
        let input = area(
            308.0,
            24.0,
            vec![(
                (6.0, 0.0),
                editable(&self.field, colors.panel_text, 12, 296.0, 24.0, fonts),
            )],
        )
        .style(border(ctx, colors.accent));
        let icon = ctx.symbol(Symbol::Open, 32, colors.accent);
        let accept = button(ctx, &texts.ok, 80.0, colors.accent, Msg::RunAccept);
        let cancel = button(ctx, &texts.cancel, 80.0, colors.panel_border, Msg::CloseRun);
        let children = vec![
            ((14.0, 48.0), icon),
            ((60.0, 48.0), text(label(&help).lines(2), width - 76.0, 32.0)),
            ((14.0, 96.0), text(label(&texts.label), 58.0, 24.0)),
            ((76.0, 96.0), input),
            ((width - 188.0, 144.0), accept),
            ((width - 98.0, 144.0), cancel),
        ];
        window(ctx, &texts.title, SIZE, Msg::CloseRun, children)
    }
}

fn border(ctx: &Ctx, color: Color) -> Style {
    Style::fill(ctx.skin.colors.panel_background)
        .border(1.0, color)
        .radius(ctx.skin.radius.control)
}

/// Botón de un cuadro.
pub fn button(ctx: &Ctx, content: &str, width: f32, color: Color, msg: Msg) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let label = Label::new(content, colors.panel_text).align(Align::Center);
    area(width, 26.0, vec![((0.0, 0.0), text(label, width, 26.0))])
        .style(border(ctx, color))
        .hover(border(ctx, colors.accent).filled(colors.row_hover))
        .on(msg)
}

/// Cuadro con barra de título. `close` es lo que hace su cruz.
pub fn window(
    ctx: &mut Ctx,
    title: &str,
    size: (i32, i32),
    close: Msg,
    children: Vec<((f32, f32), Node<Msg>)>,
) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let (width, height) = (size.0 as f32, size.1 as f32);
    let title = Label::new(title, colors.window_title_text);
    let title = vec![((10.0, 0.0), text(title, width - 60.0, 30.0))];
    let bar = area(width - 2.0, 30.0, title).style(fill(colors.window_title_background));
    let cross = ctx.symbol(Symbol::Close, 10, colors.window_title_text);
    let cross = area(46.0, 30.0, vec![((18.0, 10.0), cross)])
        .hover(fill(colors.caption_button_hover))
        .on(close);
    let mut all = vec![((1.0, 1.0), bar), ((width - 47.0, 1.0), cross)];
    all.extend(children);
    area(width, height, all)
        .style(border(ctx, colors.panel_border).radius(ctx.skin.radius.panel))
        .on(Msg::Nothing)
}
