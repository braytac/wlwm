//! Menú contextual: filas con ícono y texto, elegidas con el puntero o el teclado.

use wlwm_theme::{Color, Colors, ContextMenu, Radius};

use crate::{Fonts, Label, Length, Node, Style};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    /// Lleva una línea antes.
    pub separated: bool,
    /// Si no, se ve apagada y no responde.
    pub enabled: bool,
    /// Abre otro menú.
    pub submenu: bool,
}

impl Row {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            separated: false,
            enabled: true,
            submenu: false,
        }
    }
}

/// Dibujo de una fila, de [`ICON`] de lado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Icon,
    /// Flecha de las filas que abren otro menú.
    Submenu,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Menu {
    pub rows: Vec<Row>,
    /// Elegida con el teclado.
    pub selected: Option<usize>,
    /// Alto disponible: las filas que no entran siguen en otra columna. Cero: sin límite.
    pub room: i32,
}

/// Lado del ícono de una fila.
pub const ICON: f32 = 16.0;

impl Menu {
    pub fn new(rows: Vec<Row>) -> Self {
        Self {
            rows,
            selected: None,
            room: 0,
        }
    }

    pub fn step(&mut self, forward: bool) {
        let count = self.rows.len();
        let mut next = self.selected;
        for _ in 0..count {
            let index = match next {
                Some(index) => (index + if forward { 1 } else { count - 1 }) % count,
                None if forward => 0,
                None => count - 1,
            };
            next = Some(index);
            if self.rows[index].enabled {
                self.selected = next;
                return;
            }
        }
    }

    /// Columna de cada fila y altura a la que empieza, sin contar su línea.
    fn places(&self, metrics: &ContextMenu) -> Vec<(usize, i32)> {
        let (mut column, mut y) = (0, metrics.padding_y);
        self.rows
            .iter()
            .map(|row| {
                let line = if row.separated {
                    metrics.separator_height
                } else {
                    0
                };
                let bottom = y + line + metrics.row_height + metrics.padding_y;
                if self.room > 0 && bottom > self.room && y > metrics.padding_y {
                    (column, y) = (column + 1, metrics.padding_y);
                }
                let top = y + line;
                y = top + metrics.row_height;
                (column, top)
            })
            .collect()
    }

    /// Altura a la que empieza una fila.
    pub fn top_of(&self, index: usize, metrics: &ContextMenu) -> i32 {
        let places = self.places(metrics);
        places.get(index).map_or(metrics.padding_y, |(_, top)| *top)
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
        let width = (metrics.text_margin + widest + 24).max(metrics.width);
        let places = self.places(metrics);
        let columns = places.last().map_or(1, |(column, _)| column + 1);
        let bottom = places.iter().map(|(_, top)| top + metrics.row_height).max();
        let height = bottom.unwrap_or(metrics.padding_y) + metrics.padding_y;
        (width * columns as i32, height)
    }

    /// `message` da lo que manda cada fila, `glyph` sus dibujos y `nothing` lo que responde el
    /// resto del menú.
    pub fn view<M>(
        &self,
        (width, height): (i32, i32),
        metrics: &ContextMenu,
        (colors, radius): (&Colors, &Radius),
        message: impl Fn(usize) -> M,
        mut glyph: impl FnMut(usize, Glyph) -> Option<Node<M>>,
        nothing: M,
    ) -> Node<M> {
        let lit = Style::fill(colors.menu_row_hover)
            .radius(radius.control)
            .text(colors.menu_text_hover);
        let sized = |node: Node<M>, width: f32, height: f32| {
            node.width(Length::Fixed(width)).height(Length::Fixed(height))
        };
        let (tall, margin) = (metrics.row_height as f32, metrics.text_margin as f32);
        let inset = (metrics.inset.0 as f32, metrics.inset.1 as f32);
        let places = self.places(metrics);
        let columns = places.last().map_or(1, |(column, _)| column + 1);
        let wide = width as f32 / columns as f32;
        let inner = (wide - 2.0 * inset.0, tall - 2.0 * inset.1);
        let mut children = Vec::new();
        for (index, (row, (column, top))) in self.rows.iter().zip(places).enumerate() {
            let (left, y) = (column as f32 * wide, top as f32);
            if row.separated {
                let gap = metrics.separator_height as f32;
                let start = if metrics.full_separator { 1.0 } else { margin };
                let line = Node::space(wide - start - 1.0, 1.0).style(Style::fill(colors.menu_border));
                children.push(((left + start, y - gap + (gap / 2.0).floor()), line));
            }
            let color = if row.enabled {
                colors.menu_text
            } else {
                colors.menu_text_disabled
            };
            let label = Node::label(Label::new(row.label.as_str(), color).size(metrics.text_size));
            let mut parts = vec![(
                (margin - inset.0, 0.0),
                sized(label, inner.0 + inset.0 - margin, inner.1),
            )];
            let middle = (inner.1 - ICON) / 2.0;
            if let Some(icon) = glyph(index, Glyph::Icon) {
                parts.push(((metrics.icon_margin as f32 - inset.0, middle), icon));
            }
            if row.submenu
                && let Some(arrow) = glyph(index, Glyph::Submenu)
            {
                parts.push(((inner.0 - ICON - 4.0, middle), arrow));
            }
            let mut node = sized(Node::stack(parts), inner.0, inner.1);
            if row.enabled {
                node = node.hover(lit).on(message(index));
            }
            if self.selected == Some(index) {
                node = node.style(lit);
            }
            children.push(((left + inset.0, y + inset.1), node));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_that_do_not_fit_go_in_another_column() {
        let metrics = wlwm_theme::Skin::builtin(wlwm_theme::Mode::Light).context_menu;
        let mut rows = vec![Row::new("a"); 7];
        rows[1].separated = true;
        let mut menu = Menu::new(rows);
        let (row, pad, line) = (metrics.row_height, metrics.padding_y, metrics.separator_height);
        assert_eq!(menu.top_of(1, &metrics), pad + row + line);
        menu.room = 3 * row + line + 2 * pad;
        let columns: Vec<_> = menu.places(&metrics).iter().map(|(column, _)| *column).collect();
        assert_eq!(columns, [0, 0, 0, 1, 1, 1, 2]);
        assert_eq!(menu.top_of(3, &metrics), pad);
        // Sin lugar para ninguna, va una por columna.
        menu.room = 1;
        assert_eq!(menu.places(&metrics).last(), Some(&(6, pad)));
    }

    #[test]
    fn the_keyboard_skips_what_is_disabled() {
        let off = |label: &str| Row {
            enabled: false,
            ..Row::new(label)
        };
        let mut menu = Menu::new(vec![off("a"), Row::new("b"), off("c"), Row::new("d")]);
        let mut step = |forward| {
            menu.step(forward);
            menu.selected
        };
        assert_eq!([step(true), step(true), step(true)], [Some(1), Some(3), Some(1)]);
        assert_eq!(step(false), Some(3));
        let mut nothing = Menu::new(vec![off("a")]);
        nothing.step(true);
        assert_eq!(nothing.selected, None);
    }
}
