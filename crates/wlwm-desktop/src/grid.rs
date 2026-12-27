//! Lugar de cada ícono. Se acomodan de arriba hacia abajo y después hacia la derecha.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    cell: (f32, f32),
    rows: usize,
    columns: usize,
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
        let fit = |size: u32, cell: i32| (size as usize / cell.max(1) as usize).max(1);
        Self {
            cell: (cell.0 as f32, cell.1 as f32),
            rows: fit(size.1, cell.1),
            columns: fit(size.0, cell.0),
        }
    }

    pub fn capacity(self) -> usize {
        self.rows * self.columns
    }

    pub fn position(self, index: usize) -> (f32, f32) {
        let (column, row) = (index / self.rows, index % self.rows);
        (column as f32 * self.cell.0, row as f32 * self.cell.1)
    }

    /// Ícono al que se llega con una flecha desde `index`, si hay `count`.
    pub fn step(self, index: usize, direction: Direction, count: usize) -> usize {
        let last = count.saturating_sub(1);
        let (column, row) = (index / self.rows, index % self.rows);
        match direction {
            Direction::Up if row > 0 => index - 1,
            Direction::Down if row + 1 < self.rows && index < last => index + 1,
            Direction::Left if column > 0 => index - self.rows,
            // En la última columna puede no haber nada a la misma altura.
            Direction::Right if column < last / self.rows => (index + self.rows).min(last),
            _ => index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_first() {
        let grid = Grid::new((300, 250), (100, 100));
        assert_eq!(grid.capacity(), 6);
        assert_eq!(grid.position(1), (0.0, 100.0));
        assert_eq!(grid.position(2), (100.0, 0.0));
        // Más chico que una celda: queda una.
        assert_eq!(Grid::new((10, 10), (100, 100)).capacity(), 1);
        assert_eq!(Grid::new((0, 0), (0, 0)).capacity(), 1);
    }

    #[test]
    fn arrows() {
        use Direction::{Down, Left, Right, Up};
        // 0 3 6
        // 1 4
        // 2 5
        let grid = Grid::new((300, 300), (100, 100));
        let step = |index, direction| grid.step(index, direction, 7);
        assert_eq!(step(0, Down), 1);
        assert_eq!(step(2, Down), 2);
        assert_eq!(step(3, Up), 3);
        assert_eq!(step(4, Left), 1);
        assert_eq!(step(0, Left), 0);
        assert_eq!(step(1, Right), 4);
        assert_eq!(step(5, Right), 6);
        assert_eq!(step(6, Right), 6);
        assert_eq!(step(6, Down), 6);
        assert_eq!(grid.step(0, Down, 0), 0);
    }
}
