//! Calendario del reloj.

use jiff::{ToSpan, ZonedDateTime, civil::Date};
use wlwm_ui::{Align, Fonts, Label, Node};

use super::{Children, Do, control};
use crate::{
    images::Symbol,
    view::{Ctx, Msg, fill, text},
};

/// Siempre seis semanas, así el panel no cambia de alto.
const DAYS: i32 = 42;

pub fn view(
    now: &ZonedDateTime,
    month: Date,
    (width, _): (f32, f32),
    ctx: &mut Ctx,
    fonts: &mut Fonts,
) -> Children {
    let (metrics, colors) = (ctx.skin.calendar, ctx.skin.colors);
    let texts = ctx.texts;
    let today = now.date();
    let left = metrics.left as f32 - 9.0;
    let line = |center: i32, height: f32| center as f32 - height / 2.0;
    let mut children = Vec::new();

    if metrics.time_size > 0 {
        let (time, half) = texts.long_time(now);
        let label = Label::new(time, colors.panel_text).size(metrics.time_size);
        let (wide, _) = fonts.measure(&label, width);
        children.push(((left, 8.0), text(label, wide, 64.0)));
        let half = Label::new(half, colors.panel_text_secondary).size(20);
        children.push(((left + wide + 8.0, 28.0), text(half, 60.0, 32.0)));
        let date = Label::new(texts.long_date(today, true), colors.panel_link).size(14);
        let date = text(date, width - 2.0 * left, 24.0).on(Msg::System(Do::Month(0)));
        children.push(((left, 73.0), date));
    } else {
        let date = Label::new(texts.long_date(today, false), colors.panel_text).size(14);
        let height = metrics.header as f32;
        let date = text(date, width - 2.0 * left, height).on(Msg::System(Do::Month(0)));
        children.push(((left, 0.0), date));
    }
    let separator = Node::space(width - 2.0, 1.0).style(fill(colors.panel_line));
    children.push(((1.0, metrics.header as f32), separator));

    let name = Label::new(texts.month(month), colors.panel_text).size(14);
    children.push((
        (left, line(metrics.month, 24.0)),
        text(name, metrics.arrows.0 as f32 - 20.0 - left, 24.0),
    ));
    let arrows = if metrics.filled_arrows {
        [Symbol::TriangleUp, Symbol::TriangleDown]
    } else {
        [Symbol::ChevronUp, Symbol::ChevronDown]
    };
    for ((symbol, x), step) in arrows
        .into_iter()
        .zip([metrics.arrows.0, metrics.arrows.1])
        .zip([-1, 1])
    {
        let button = super::icon_button(symbol, 32.0, Msg::System(Do::Month(step)), ctx);
        children.push(((x as f32 - 16.0, line(metrics.month, 32.0)), button));
    }

    let column = |index: i32| metrics.left as f32 + metrics.column * index as f32;
    for (index, day) in (0..).zip(texts.weekdays()) {
        let label = Label::new(day, colors.panel_text).align(Align::Center);
        let place = (column(index) - 20.0, line(metrics.weekdays, 20.0));
        children.push((place, text(label, 40.0, 20.0)));
    }
    let before = month.weekday().since(texts.first_weekday());
    let Ok(first) = month.checked_sub(i32::from(before).days()) else {
        return children;
    };
    let (wide, tall) = (metrics.today.0 as f32, metrics.today.1 as f32);
    for index in 0..DAYS {
        let Ok(date) = first.checked_add(index.days()) else {
            break;
        };
        let is_today = date == today;
        let color = if is_today {
            colors.accent_text
        } else if date.month() == month.month() {
            colors.panel_text
        } else {
            colors.panel_text_secondary
        };
        let place = (
            column(index % 7) - wide / 2.0,
            line(metrics.first_week + metrics.row * (index / 7), tall),
        );
        if is_today {
            let round = if ctx.skin.radius.control > 0 {
                metrics.today.0 / 2
            } else {
                0
            };
            let mark = Node::space(wide, tall).style(control(ctx).filled(colors.accent).radius(round));
            children.push((place, mark));
        }
        let label = Label::new(date.day().to_string(), color)
            .align(Align::Center)
            .size(14);
        children.push((place, text(label, wide, tall)));
    }
    children
}
