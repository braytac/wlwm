//! La cuadrícula de íconos.

use crate::places::Cell;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    cell: (f32, f32),
    rows: u32,
    columns: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Grid {
    /// `size` es el lugar disponible.
    pub fn new(size: (u32, u32), cell: (i32, i32)) -> Self {
        let fit = |size: u32, cell: i32| (size / cell.max(1) as u32).max(1);
        Self {
            cell: (cell.0 as f32, cell.1 as f32),
            rows: fit(size.1, cell.1),
            columns: fit(size.0, cell.0),
        }
    }

    pub fn rows(self) -> u32 {
        self.rows
    }

    /// Columnas que se ven a la vez.
    pub fn columns(self) -> u32 {
        self.columns
    }

    /// Dónde va una celda cuando `scroll` columnas quedaron a la izquierda.
    pub fn position(self, cell: Cell, scroll: u32) -> (f32, f32) {
        (
            (cell.0 as f32 - scroll as f32) * self.cell.0,
            cell.1 as f32 * self.cell.1,
        )
    }

    /// La celda que está en `point`.
    pub fn at(self, point: (f64, f64), scroll: u32) -> Cell {
        let cell = |at: f64, side: f32| (at.max(0.0) / f64::from(side.max(1.0))) as u32;
        (cell(point.0, self.cell.0) + scroll, cell(point.1, self.cell.1))
    }

    /// Cuántas celdas se corre algo arrastrado desde `from` hasta `to`.
    pub fn offset(self, from: (f64, f64), to: (f64, f64)) -> (i64, i64) {
        let cells = |from: f64, to: f64, cell: f32| ((to - from) / f64::from(cell.max(1.0))).round() as i64;
        (cells(from.0, to.0, self.cell.0), cells(from.1, to.1, self.cell.1))
    }
}

/// Ícono al que se llega con una flecha desde `from`.
pub fn step(cells: &[Cell], from: usize, direction: Direction) -> usize {
    let (column, row) = cells[from];
    let found = cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| match direction {
            Direction::Up => cell.0 == column && cell.1 < row,
            Direction::Down => cell.0 == column && cell.1 > row,
            Direction::Left => cell.0 < column,
            Direction::Right => cell.0 > column,
        })
        .min_by_key(|(_, cell)| (cell.0.abs_diff(column), cell.1.abs_diff(row)));
    found.map_or(from, |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells() {
        let grid = Grid::new((300, 250), (100, 100));
        assert_eq!((grid.columns(), grid.rows()), (3, 2));
        assert_eq!(grid.position((1, 1), 0), (100.0, 100.0));
        assert_eq!(grid.position((1, 0), 2), (-100.0, 0.0));
        assert_eq!(grid.offset((10.0, 10.0), (160.0, 55.0)), (2, 0));
        // Más chico que una celda: queda una.
        assert_eq!(Grid::new((0, 0), (0, 0)).rows(), 1);
    }

    #[test]
    fn arrows() {
        use Direction::{Down, Left, Right, Up};
        // 0 3 6
        // 1 4
        // 2 5
        let cells = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (2, 0)];
        let step = |index, direction| step(&cells, index, direction);
        assert_eq!(step(0, Down), 1);
        assert_eq!(step(2, Down), 2);
        assert_eq!(step(3, Up), 3);
        assert_eq!(step(4, Left), 1);
        assert_eq!(step(0, Left), 0);
        assert_eq!(step(1, Right), 4);
        assert_eq!(step(5, Right), 6);
        assert_eq!(step(6, Right), 6);
    }
}
