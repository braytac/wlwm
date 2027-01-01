//! Menú de clic derecho del escritorio.

use std::path::{Path, PathBuf};

use wlwm_ui::menu::{Menu, Row};

use crate::{folder::System, i18n::Texts};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Open(Vec<PathBuf>),
    Refresh,
    Sort,
    Cut(Vec<PathBuf>),
    Copy(Vec<PathBuf>),
    Paste(PathBuf),
    Rename(PathBuf),
    Trash(Vec<PathBuf>),
    NewFolder(PathBuf),
    Terminal(PathBuf),
    /// Un applet del panel de control.
    Control(&'static str),
    /// Cambia un acceso directo.
    Properties(PathBuf),
}

/// Menú para lo seleccionado, o para la carpeta si no hay nada bajo el puntero. `renamable` es el
/// único seleccionado cuyo nombre se puede cambiar, `shortcut`, el único si es un
/// acceso directo, `full` dice si la papelera tiene algo y
/// `control` si está instalado el panel de control.
pub fn build(
    selected: Option<Vec<PathBuf>>,
    renamable: Option<PathBuf>,
    shortcut: Option<PathBuf>,
    folder: &Path,
    full: bool,
    control: bool,
    texts: &Texts,
) -> (Menu, Vec<Action>) {
    let folder = folder.to_owned();
    let background = selected.is_none();
    // Sobre un ícono del sistema, o sobre el fondo, se ofrece elegir cuáles se ven.
    let mut system = background;
    let mut items = match selected {
        Some(paths) => {
            let files: Vec<_> = paths
                .iter()
                .filter(|path| System::of(path).is_none())
                .cloned()
                .collect();
            system = files.len() < paths.len();
            let mut items = vec![(&texts.open, false, Action::Open(paths.clone()))];
            if full && paths == [System::Trash.path()] {
                items.push((&texts.empty_trash, true, Action::Control("empty-trash")));
            }
            if !files.is_empty() {
                items.push((&texts.cut, true, Action::Cut(files.clone())));
                items.push((&texts.copy, false, Action::Copy(files.clone())));
                if let Some(path) = renamable {
                    items.push((&texts.rename, true, Action::Rename(path)));
                }
                items.push((&texts.trash, false, Action::Trash(files)));
                if let Some(path) = shortcut.filter(|_| control) {
                    items.push((&texts.properties, true, Action::Properties(path)));
                }
            }
            items
        }
        None => vec![
            (&texts.refresh, false, Action::Refresh),
            (&texts.sort, false, Action::Sort),
            (&texts.paste, true, Action::Paste(folder.clone())),
            (&texts.new_folder, false, Action::NewFolder(folder.clone())),
            (&texts.open_folder, true, Action::Open(vec![folder.clone()])),
            (&texts.terminal, false, Action::Terminal(folder)),
        ],
    };
    if control && background {
        let at = items
            .iter()
            .position(|(.., action)| matches!(action, Action::NewFolder(_)));
        let new = (&texts.new_shortcut, false, Action::Control("new-shortcut"));
        items.insert(at.map_or(items.len(), |at| at + 1), new);
    }
    // El cuadro de íconos y lo demás de la apariencia son del panel de control.
    if control && system {
        items.push((&texts.desktop_icons, true, Action::Control("desktop-icons")));
    }
    if control && background {
        items.push((&texts.display, false, Action::Control("display")));
        items.push((&texts.personalize, false, Action::Control("appearance")));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(selected: Option<Vec<PathBuf>>, full: bool) -> Vec<Action> {
        let texts = Texts::default();
        build(selected, None, None, Path::new("/e"), full, true, &texts).1
    }

    #[test]
    fn system_icons_are_not_files() {
        let trash = vec![System::Trash.path()];
        assert_eq!(
            actions(Some(trash.clone()), true),
            [
                Action::Open(trash.clone()),
                Action::Control("empty-trash"),
                Action::Control("desktop-icons"),
            ]
        );
        assert_eq!(actions(Some(trash), false).len(), 2);

        let mixed = vec![System::Home.path(), "/e/a".into()];
        let files = vec![PathBuf::from("/e/a")];
        assert!(actions(Some(mixed), true).contains(&Action::Trash(files)));
        assert!(actions(None, false).contains(&Action::Control("desktop-icons")));
        assert!(actions(None, false).contains(&Action::Control("new-shortcut")));
    }

    #[test]
    fn shortcuts_have_properties() {
        let texts = Texts::default();
        let path = PathBuf::from("/e/a.desktop");
        let last = |control| {
            let (selected, shortcut) = (Some(vec![path.clone()]), Some(path.clone()));
            let (_, mut actions) = build(selected, None, shortcut, Path::new("/e"), false, control, &texts);
            actions.pop().unwrap()
        };
        assert_eq!(last(true), Action::Properties(path.clone()));
        // Sin el panel de control no hay con qué.
        assert_eq!(last(false), Action::Trash(vec![path.clone()]));
    }
}
