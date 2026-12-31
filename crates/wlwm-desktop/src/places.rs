//! Dónde va cada ícono. Los que se movieron a mano recuerdan su celda; los demás llenan los huecos,
//! de arriba hacia abajo y después hacia la derecha.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Columna y fila.
pub type Cell = (u32, u32);

/// Celdas guardadas, por nombre de archivo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
    #[serde(default)]
    cells: BTreeMap<String, Cell>,
}

/// Los nombres que no son texto válido no se recuerdan.
fn key(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

impl Places {
    /// La celda de cada uno, en el mismo orden, con `rows` filas por columna.
    pub fn arrange<'a>(&self, paths: impl Iterator<Item = &'a Path> + Clone, rows: u32) -> Vec<Cell> {
        let rows = rows.max(1);
        let mut taken = HashSet::new();
        let kept: Vec<Option<Cell>> = paths
            .clone()
            .map(|path| {
                let cell = *self.cells.get(key(path)?)?;
                (cell.1 < rows && taken.insert(cell)).then_some(cell)
            })
            .collect();
        let mut next = 0u32;
        kept.into_iter()
            .map(|cell| {
                cell.unwrap_or_else(|| {
                    loop {
                        let cell = (next / rows, next % rows);
                        next += 1;
                        if taken.insert(cell) {
                            break cell;
                        }
                    }
                })
            })
            .collect()
    }

    /// Fija todos donde están.
    pub fn set<'a>(&mut self, placed: impl Iterator<Item = (&'a Path, Cell)>) {
        self.cells = placed
            .filter_map(|(path, cell)| Some((key(path)?.to_owned(), cell)))
            .collect();
    }

    /// El archivo cambió de nombre y sigue en su lugar.
    pub fn rename(&mut self, from: &Path, to: &Path) {
        if let (Some(cell), Some(to)) = (key(from).and_then(|from| self.cells.remove(from)), key(to)) {
            self.cells.insert(to.to_owned(), cell);
        }
    }

    pub fn clear(&mut self) {
        self.cells.clear();
    }
}

/// `$XDG_STATE_HOME/wlwm/desktop.toml`.
pub fn default_path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?;
    Some(base.join("wlwm/desktop.toml"))
}

/// Sin el archivo, o si no se entiende, no hay nada fijado.
pub fn load(path: &Path) -> Places {
    let text = fs::read_to_string(path).unwrap_or_default();
    toml::from_str(&text).unwrap_or_default()
}

/// Escribe en un temporal y lo renombra: un corte de luz no deja un archivo a medias.
pub fn save(path: &Path, places: &Places) -> io::Result<()> {
    let text = toml::to_string(places).map_err(io::Error::other)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("nuevo");
    fs::write(&temporary, text)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrange(places: &Places, names: &[&str], rows: u32) -> Vec<Cell> {
        places.arrange(names.iter().map(Path::new), rows)
    }

    #[test]
    fn fixed_ones_stay_and_the_rest_fill_the_gaps() {
        let mut places = Places::default();
        assert_eq!(arrange(&places, &["a", "b", "c"], 2), [(0, 0), (0, 1), (1, 0)]);
        places.set([(Path::new("c"), (0, 0)), (Path::new("a"), (5, 1))].into_iter());
        assert_eq!(arrange(&places, &["a", "b", "c"], 2), [(5, 1), (0, 1), (0, 0)]);
        // Con menos filas, el que no entra va a un hueco.
        assert_eq!(arrange(&places, &["a", "b", "c"], 1), [(1, 0), (2, 0), (0, 0)]);
        places.rename(Path::new("a"), Path::new("z"));
        assert_eq!(arrange(&places, &["z"], 2), [(5, 1)]);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x/desktop.toml");
        assert_eq!(load(&file), Places::default());
        save(&file, &places).unwrap();
        assert_eq!(load(&file), places);
    }
}
