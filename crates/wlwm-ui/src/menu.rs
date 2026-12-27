//! Menú contextual: filas con ícono y texto, elegidas con el puntero o el teclado.

use wlwm_theme::Skin;

use crate::{Border, Fonts, Label, Length, Node, Style};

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

    pub fn size(&self, skin: &Skin, fonts: &mut Fonts) -> (i32, i32) {
        let metrics = &skin.context_menu;
        let color = skin.colors.menu_text;
        let widest = self
            .rows
            .iter()
            .map(|row| fonts.measure(&Label::new(row.label.as_str(), color), 400.0).0 as i32)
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
        skin: &Skin,
        message: impl Fn(usize) -> M,
        mut icon: impl FnMut(usize) -> Option<Node<M>>,
        nothing: M,
    ) -> Node<M> {
        let metrics = skin.context_menu;
        let colors = skin.colors;
        let fill = |color| Style {
            fill: Some(color),
            border: None,
        };
        let sized = |node: Node<M>, width: f32, height: f32| {
            node.width(Length::Fixed(width)).height(Length::Fixed(height))
        };
        let (tall, margin) = (metrics.row_height as f32, metrics.text_margin as f32);
        let inner = width as f32 - 2.0;
        let mut y = metrics.padding_y as f32;
        let mut children = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if row.separated {
                let gap = metrics.separator_height as f32;
                let line = Node::space(inner - margin, 1.0).style(fill(colors.menu_border));
                children.push(((margin, y + (gap / 2.0).floor()), line));
                y += gap;
            }
            let label = Node::label(Label::new(row.label.as_str(), colors.menu_text));
            let mut parts = vec![((margin - 1.0, 0.0), sized(label, inner - margin, tall))];
            if let Some(icon) = icon(index) {
                let place = (((margin - ICON) / 2.0).floor(), (tall - ICON) / 2.0);
                parts.push((place, icon));
            }
            let mut node = sized(Node::stack(parts), inner, tall)
                .hover(fill(colors.menu_row_hover))
                .on(message(index));
            if self.selected == Some(index) {
                node = node.style(fill(colors.menu_row_hover));
            }
            children.push(((1.0, y), node));
            y += tall;
        }
        sized(Node::stack(children), width as f32, height as f32)
            .style(Style {
                fill: Some(colors.menu_background),
                border: Some(Border {
                    width: 1.0,
                    color: colors.menu_border,
                }),
            })
            .on(nothing)
    }
}
