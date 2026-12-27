//! Menú contextual: filas con ícono y texto, elegidas con el puntero o el teclado.

use wlwm_theme::{Color, Colors, ContextMenu, Radius};

use crate::{Fonts, Label, Length, Node, Style};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    /// Lleva una línea antes.
    pub separated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Menu {
    pub rows: Vec<Row>,
    /// Elegida con el teclado.
    pub selected: Option<usize>,
}

/// Lado del ícono de una fila.
pub const ICON: f32 = 16.0;

impl Menu {
    pub fn new(rows: Vec<Row>) -> Self {
        Self { rows, selected: None }
    }

    pub fn step(&mut self, forward: bool) {
        let count = self.rows.len();
        if count > 0 {
            self.selected = Some(match self.selected {
                Some(index) => (index + if forward { 1 } else { count - 1 }) % count,
                None if forward => 0,
                None => count - 1,
            });
        }
    }

    pub fn size(&self, metrics: &ContextMenu, fonts: &mut Fonts) -> (i32, i32) {
        let widest = self
            .rows
            .iter()
            .map(|row| {
                fonts
                    .measure(
                        &Label::new(row.label.as_str(), Color::rgb(0, 0, 0)).size(metrics.text_size),
                        400.0,
                    )
                    .0 as i32
            })
            .max()
            .unwrap_or(0);
        let separators = self.rows.iter().filter(|row| row.separated).count() as i32;
        let rows = metrics.row_height * self.rows.len() as i32 + metrics.separator_height * separators;
        let width = (metrics.text_margin + widest + 24).max(metrics.width);
        (width, rows + 2 * metrics.padding_y)
    }

    /// `message` da lo que manda cada fila, `icon` su dibujo de [`ICON`] y `nothing` lo que
    /// responde el resto del menú.
    pub fn view<M>(
        &self,
        (width, height): (i32, i32),
        metrics: &ContextMenu,
        colors: &Colors,
        radius: &Radius,
        message: impl Fn(usize) -> M,
        mut icon: impl FnMut(usize) -> Option<Node<M>>,
        nothing: M,
    ) -> Node<M> {
        let row_fill = |color| Style::fill(color).radius(radius.control);
        let sized = |node: Node<M>, width: f32, height: f32| {
            node.width(Length::Fixed(width)).height(Length::Fixed(height))
        };
        let (tall, margin) = (metrics.row_height as f32, metrics.text_margin as f32);
        let inset = (metrics.inset.0 as f32, metrics.inset.1 as f32);
        let inner = (width as f32 - 2.0 * inset.0, tall - 2.0 * inset.1);
        let mut y = metrics.padding_y as f32;
        let mut children = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if row.separated {
                let gap = metrics.separator_height as f32;
                let start = if metrics.full_separator { 1.0 } else { margin };
                let line =
                    Node::space(width as f32 - start - 1.0, 1.0).style(Style::fill(colors.menu_border));
                children.push(((start, y + (gap / 2.0).floor()), line));
                y += gap;
            }
            let label = Node::label(Label::new(row.label.as_str(), colors.menu_text).size(metrics.text_size));
            let mut parts = vec![(
                (margin - inset.0, 0.0),
                sized(label, inner.0 + inset.0 - margin, inner.1),
            )];
            if let Some(icon) = icon(index) {
                let place = (metrics.icon_margin as f32 - inset.0, (inner.1 - ICON) / 2.0);
                parts.push((place, icon));
            }
            let mut node = sized(Node::stack(parts), inner.0, inner.1)
                .hover(row_fill(colors.menu_row_hover))
                .on(message(index));
            if self.selected == Some(index) {
                node = node.style(row_fill(colors.menu_row_hover));
            }
            children.push(((inset.0, y + inset.1), node));
            y += tall;
        }
        sized(Node::stack(children), width as f32, height as f32)
            .style(
                Style::fill(colors.menu_background)
                    .border(1.0, colors.menu_border)
                    .radius(radius.menu),
            )
            .on(nothing)
    }
}
