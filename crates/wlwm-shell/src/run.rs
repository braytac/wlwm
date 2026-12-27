//! Cuadro Ejecutar.

use wlwm_ui::{Align, Border, Fonts, Label, Node, Style};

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
        let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
        let label = |content: &str| Label::new(content, colors.panel_text);
        let title = Label::new(texts.title.as_str(), colors.window_title_text);
        let bar = area(
            width - 2.0,
            30.0,
            vec![((10.0, 0.0), text(title, width - 60.0, 30.0))],
        )
        .style(fill(colors.window_title_background));

        let help = match &self.failed {
            Some(command) => texts.failed.replace("{}", command),
            None => texts.help.clone(),
        };
        let border = |color| Style {
            fill: Some(colors.panel_background),
            border: Some(Border { width: 1.0, color }),
        };
        let input = area(
            308.0,
            24.0,
            vec![(
                (6.0, 0.0),
                editable(&self.field, colors.panel_text, 12, 296.0, 24.0, fonts),
            )],
        )
        .style(border(colors.accent));
        let button = |content: &str, color, msg| {
            area(
                80.0,
                26.0,
                vec![((0.0, 0.0), text(label(content).align(Align::Center), 80.0, 26.0))],
            )
            .style(border(color))
            .hover(Style {
                fill: Some(colors.row_hover),
                border: Some(Border {
                    width: 1.0,
                    color: colors.accent,
                }),
            })
            .on(msg)
        };
        let icon = ctx.symbol(Symbol::Open, 32, colors.accent);
        let close = ctx.symbol(Symbol::Close, 10, colors.window_title_text);
        let close = area(46.0, 30.0, vec![((18.0, 10.0), close)])
            .hover(fill(colors.caption_button_hover))
            .on(Msg::CloseRun);
        let accept = button(&texts.ok, colors.accent, Msg::RunAccept);
        let cancel = button(&texts.cancel, colors.panel_border, Msg::CloseRun);
        let children = vec![
            ((1.0, 1.0), bar),
            ((width - 47.0, 1.0), close),
            ((14.0, 48.0), icon),
            ((60.0, 48.0), text(label(&help).lines(2), width - 76.0, 32.0)),
            ((14.0, 96.0), text(label(&texts.label), 58.0, 24.0)),
            ((76.0, 96.0), input),
            ((width - 188.0, 144.0), accept),
            ((width - 98.0, 144.0), cancel),
        ];
        area(width, height, children)
            .style(border(colors.panel_border))
            .on(Msg::Nothing)
    }
}
