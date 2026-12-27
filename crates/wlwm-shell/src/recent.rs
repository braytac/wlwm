//! Archivos recientes, listos para mostrar.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    /// Nombre de su ícono en el tema.
    pub icon: String,
    /// Segundos desde 1970.
    pub used: i64,
}
