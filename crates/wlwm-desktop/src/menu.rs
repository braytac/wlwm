//! Menú de clic derecho del escritorio.

use std::path::{Path, PathBuf};

use wlwm_ui::menu::{Menu, Row};

use crate::i18n::Texts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Open(Vec<PathBuf>),
    Refresh,
    NewFolder(PathBuf),
    Terminal(PathBuf),
}

/// Menú para lo seleccionado, o para la carpeta si no hay nada bajo el puntero.
pub fn build(selected: Option<Vec<PathBuf>>, folder: &Path, texts: &Texts) -> (Menu, Vec<Action>) {
    let folder = folder.to_owned();
    let items = match selected {
        Some(paths) => vec![(&texts.open, false, Action::Open(paths))],
        None => vec![
            (&texts.refresh, false, Action::Refresh),
            (&texts.new_folder, true, Action::NewFolder(folder.clone())),
            (&texts.open_folder, true, Action::Open(vec![folder.clone()])),
            (&texts.terminal, false, Action::Terminal(folder)),
        ],
    };
    let mut rows = Vec::new();
    let mut actions = Vec::new();
    for (label, separated, action) in items {
        rows.push(Row {
            separated,
            ..Row::new(label.as_str())
        });
        actions.push(action);
    }
    (Menu::new(rows), actions)
}
