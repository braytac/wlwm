//! Crea un acceso directo en el escritorio, a un programa instalado o a lo que se escriba, y cambia
//! los que ya están.

use std::{
    env,
    path::{Path, PathBuf},
};

use wlwm_ui::Rect;
use wlwm_xdg::shortcut::{Problem, Shortcut};

use crate::{
    applets::programs::shown,
    control::{Id, List, Row, Ui, Value},
    data::{Found, Need, Program},
    dialogs::{Chooser, Message},
    i18n::Texts,
    view::{Action, Answer, Cx, View},
    worker::{Listing, Request, ShortcutChange},
};

#[derive(Default)]
pub struct ShortcutDialog {
    /// Se escribe a qué lleva, en lugar de elegir un programa.
    custom: bool,
    find: String,
    /// El programa elegido, por su id.
    selected: Option<String>,
    shortcut: Shortcut,
    /// El nombre lo escribió la persona: ya no sigue al destino.
    named: bool,
    /// Para qué campo se está buscando un archivo.
    browsing: &'static str,
    waiting: bool,
    /// Ya se puso el cursor donde se empieza a escribir.
    focused: bool,
    editing: Option<Editing>,
}

/// El que se está cambiando.
struct Editing {
    path: PathBuf,
    /// Cómo era, cuando se termina de leer.
    original: Option<Shortcut>,
}

/// Si lo escrito es una dirección, que no lleva argumentos.
fn is_web(target: &str) -> bool {
    let target = target.trim();
    target.starts_with("www.") || (target.contains("://") && !target.starts_with("file://"))
}

/// Nombre para un destino: el del archivo sin la extensión, o el sitio.
fn name_for(target: &str) -> String {
    let target = target.trim();
    if is_web(target) {
        let site = target.split_once("://").map_or(target, |(_, rest)| rest);
        return site.split('/').next().unwrap_or(site).to_owned();
    }
    Path::new(target)
        .file_stem()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Dónde se empieza a buscar: en lo que ya está escrito, si es una ruta. Si no es una carpeta, el
/// hilo que lee archivos usa la que la contiene.
fn start_folder(text: &str) -> PathBuf {
    let path = Path::new(text.trim());
    if path.is_absolute() {
        return path.to_owned();
    }
    env::home_dir().unwrap_or_else(|| "/".into())
}

impl ShortcutDialog {
    /// Cambia el acceso directo de `path`.
    pub fn edit(path: PathBuf) -> Self {
        Self {
            custom: true,
            named: true,
            editing: Some(Editing { path, original: None }),
            ..Self::default()
        }
    }

    /// Recibe lo que dice el archivo, una sola vez.
    fn read(&mut self, cx: &mut Cx) {
        let Some(Editing { original, .. }) = &mut self.editing else {
            return;
        };
        if original.is_some() {
            return;
        }
        match &cx.data.read_shortcut {
            Some(Ok(shortcut)) => {
                self.shortcut = shortcut.clone();
                *original = Some(shortcut.clone());
                cx.act(Action::Focus("target".into()));
            }
            Some(Err(problem)) => {
                let text = explain(problem, cx);
                cx.act(Action::Show(Message::notice(cx.t("dialog.error"), &text)));
                cx.act(Action::Close);
            }
            None => {}
        }
    }

    /// Los programas que tienen lo que se busca.
    fn found<'a>(&self, cx: &'a Cx) -> Vec<&'a Program> {
        let find = self.find.trim().to_lowercase();
        let mut programs = shown(cx);
        programs.retain(|program| program.name.to_lowercase().contains(&find));
        programs
    }

    fn is_ready(&self) -> bool {
        let Shortcut { name, target, .. } = &self.shortcut;
        if let Some(editing) = &self.editing {
            // Uno que se abre por D-Bus no tiene destino.
            return editing.original.as_ref().is_some_and(|original| {
                !self.waiting
                    && !name.trim().is_empty()
                    && (!target.trim().is_empty() || original.target.is_empty())
            });
        }
        !self.waiting
            && if self.custom {
                !name.trim().is_empty() && !target.trim().is_empty()
            } else {
                self.selected.is_some()
            }
    }

    fn create(&mut self, cx: &mut Cx) {
        if !self.is_ready() {
            return;
        }
        let new = if self.custom {
            let mut shortcut = self.shortcut.clone();
            if is_web(&shortcut.target) {
                // Están deshabilitados: lo que quedó escrito no cuenta.
                shortcut.arguments.clear();
                shortcut.folder.clear();
                shortcut.terminal = false;
            }
            match &self.editing {
                Some(Editing {
                    path,
                    original: Some(original),
                }) => ShortcutChange::Edit(path.clone(), Box::new((original.clone(), shortcut))),
                _ => ShortcutChange::Create(shortcut),
            }
        } else {
            let Some(id) = self.selected.clone() else { return };
            ShortcutChange::Add(id)
        };
        self.waiting = true;
        cx.act(Action::Ask(Request::Shortcut(new)));
    }

    fn set_target(&mut self, target: String) {
        if !self.named {
            self.shortcut.name = name_for(&target);
        }
        self.shortcut.target = target;
    }

    fn browse(&mut self, field: &'static str, cx: &mut Cx) {
        self.browsing = field;
        let (wanted, folder) = match field {
            "target" => (Listing::Everything, start_folder(&self.shortcut.target)),
            "folder" => (Listing::Folders, start_folder(&self.shortcut.folder)),
            _ => (Listing::Pictures, cx.data.pictures.clone()),
        };
        let chooser = Chooser::listing(wanted, folder, cx);
        cx.act(Action::Show(chooser));
    }

    fn apps(&self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        ui.text(16.0, 89.0, 90.0, cx.t("shortcut.find"));
        ui.field("find", 110.0, 86.0, width - 126.0, &self.find, false);
        let programs = self.found(cx);
        let rows = programs.iter().map(|program| Row {
            icon: ui.icons.find(&[&program.icon], None, 16, ui.scale),
            ..Row::new(&program.name)
        });
        let list = List {
            rows: rows.collect(),
            selected: programs
                .iter()
                .position(|program| Some(&program.id) == self.selected.as_ref()),
            ..List::default()
        };
        let area = Rect::new(16.0, 116.0, width - 32.0, height - 162.0);
        ui.list("programs", area, list);
        if matches!(cx.data.programs, Found::Unasked | Found::Waiting) {
            ui.text(area.x + 8.0, area.y + 6.0, 300.0, cx.t("shortcut.reading"));
        }
    }

    fn form(&self, ui: &mut Ui, top: f32, width: f32, cx: &Cx) {
        let wide = width - 126.0;
        let short = wide - 92.0;
        let Shortcut {
            name,
            target,
            arguments,
            folder,
            icon,
            terminal,
        } = &self.shortcut;
        let web = is_web(target);
        let rows = [
            ("target", "shortcut.target", target, 0.0, true, true),
            ("name", "shortcut.name", name, 62.0, false, true),
            ("arguments", "shortcut.arguments", arguments, 92.0, false, !web),
            ("folder", "shortcut.folder", folder, 122.0, true, !web),
            ("icon", "shortcut.icon", icon, 152.0, true, true),
        ];
        let read = self
            .editing
            .as_ref()
            .is_none_or(|editing| editing.original.is_some());
        for (index, (id, text, value, y, browse, enabled)) in rows.into_iter().enumerate() {
            let y = top + y;
            ui.enable(read && enabled);
            ui.text(16.0, y + 3.0, 92.0, cx.t(text));
            ui.field(id, 110.0, y, if browse { short } else { wide }, value, false);
            if browse {
                let id = Id("browse", index as u32);
                ui.button(id, width - 102.0, y - 1.0, 86.0, cx.t("shortcut.browse"));
            }
        }
        ui.enable(read && !web);
        ui.check(
            "terminal",
            110.0,
            top + 184.0,
            cx.t("shortcut.terminal"),
            *terminal,
        );
        ui.enable(true);
        ui.paragraph(110.0, top + 26.0, wide, 2, cx.t("shortcut.target_note"));
    }
}

/// El motivo, en palabras.
fn explain(problem: &Problem, cx: &Cx) -> String {
    match problem {
        Problem::NotFound(what) => cx.texts.with("shortcut.not_found", what),
        Problem::NoFolder(folder) => cx.texts.with("shortcut.no_folder", folder),
        Problem::Quotes => cx.t("shortcut.quotes").to_owned(),
        Problem::NotAProgram(what) => cx.texts.with("shortcut.not_a_program", what),
        Problem::Failed(error) => error.clone(),
    }
}

impl View for ShortcutDialog {
    fn title(&self, texts: &Texts) -> String {
        match &self.editing {
            Some(Editing {
                original: Some(original),
                ..
            }) => texts.with("dialog.properties", &original.name),
            Some(_) => texts.get("shortcut.properties").to_owned(),
            None => texts.get("shortcut.title").to_owned(),
        }
    }

    fn size(&self) -> (u32, u32) {
        (460, if self.editing.is_some() { 300 } else { 346 })
    }

    fn needs(&self) -> &'static [Need] {
        // Editar uno no muestra los programas.
        if self.editing.is_some() {
            &[]
        } else {
            &[Need::Programs]
        }
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let y = height - 35.0;
        if self.editing.is_some() {
            self.form(ui, 40.0, width, cx);
            ui.enable(self.is_ready());
            ui.default_button("create", width - 172.0, y, 75.0, cx.t("dialog.ok"));
            ui.enable(true);
            ui.button("cancel", width - 91.0, y, 75.0, cx.t("dialog.cancel"));
            return;
        }
        ui.radio(Id("kind", 0), 16.0, 40.0, cx.t("shortcut.app"), !self.custom);
        ui.radio(Id("kind", 1), 16.0, 61.0, cx.t("shortcut.custom"), self.custom);
        if self.custom {
            self.form(ui, 86.0, width, cx);
        } else {
            self.apps(ui, (width, height), cx);
        }
        ui.enable(self.is_ready());
        ui.default_button("create", width - 172.0, y, 75.0, cx.t("shortcut.create"));
        ui.enable(true);
        ui.button("cancel", width - 91.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("kind", _) => self.custom = id.1 == 1,
            ("find", Value::Text(text)) => {
                self.find = text;
                // Lo elegido siempre está a la vista; al buscar, es el primero.
                let found = self.found(cx);
                if !found
                    .iter()
                    .any(|program| Some(&program.id) == self.selected.as_ref())
                {
                    self.selected = found.first().map(|program| program.id.clone());
                }
                cx.act(Action::Reveal("programs".into(), 0));
            }
            ("programs", Value::Pick(row)) => {
                self.selected = self.found(cx).get(row).map(|program| program.id.clone());
            }
            ("programs", Value::Open(row)) => {
                self.selected = self.found(cx).get(row).map(|program| program.id.clone());
                self.create(cx);
            }
            ("target", Value::Text(text)) => self.set_target(text),
            ("name", Value::Text(text)) => {
                // Si lo borra, vuelve a seguir al destino.
                self.named = !text.is_empty();
                self.shortcut.name = text;
            }
            ("arguments", Value::Text(text)) => self.shortcut.arguments = text,
            ("folder", Value::Text(text)) => self.shortcut.folder = text,
            ("icon", Value::Text(text)) => self.shortcut.icon = text,
            ("terminal", Value::On(on)) => self.shortcut.terminal = on,
            ("browse", _) => match id.1 {
                0 => self.browse("target", cx),
                3 => self.browse("folder", cx),
                _ => self.browse("icon", cx),
            },
            ("create", _) => self.create(cx),
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        if !self.focused {
            self.focused = true;
            if let Some(Editing { path, .. }) = &self.editing {
                cx.act(Action::Ask(Request::ReadShortcut(path.clone())));
            } else {
                cx.act(Action::Focus("find".into()));
            }
        }
        self.read(cx);
        if !self.waiting {
            return;
        }
        if let Some(result) = &cx.data.shortcut {
            self.waiting = false;
            match result {
                Ok(()) => cx.act(Action::Close),
                Err(problem) => {
                    let text = explain(problem, cx);
                    cx.act(Action::Show(Message::error(cx, text)));
                }
            }
        }
    }

    fn answered(&mut self, answer: &Answer, _: &mut Cx) {
        let Answer::Path(path) = answer else { return };
        let path = path.to_string_lossy().into_owned();
        match self.browsing {
            "target" => self.set_target(path),
            "folder" => self.shortcut.folder = path,
            _ => self.shortcut.icon = path,
        }
    }
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::seat::keyboard::Keysym;

    use super::*;
    use crate::{
        data::{Data, Programs},
        stage::Stage,
    };

    fn stage() -> Stage {
        let program = |id: &str, name: &str| Program {
            id: id.into(),
            name: name.into(),
            shown: true,
            ..Program::default()
        };
        let data = Data {
            programs: Found::Ready(Programs {
                list: vec![
                    program("a.desktop", "Archivos"),
                    program("n.desktop", "Navegador"),
                ],
                ..Programs::default()
            }),
            ..Data::default()
        };
        Stage::new(Box::new(ShortcutDialog::default()), data, Texts::new(false))
    }

    fn asked(stage: &Stage) -> Option<&ShortcutChange> {
        stage.actions.iter().rev().find_map(|action| match action {
            Action::Ask(Request::Shortcut(new)) => Some(new),
            _ => None,
        })
    }

    #[test]
    fn typing_finds_an_installed_program() {
        let mut stage = stage();
        assert!(!stage.is_enabled("create"));
        stage.tab_to("find");
        stage.typed("nave");
        stage.key(Keysym::Return);
        assert_eq!(asked(&stage), Some(&ShortcutChange::Add("n.desktop".into())));
        // Espera la respuesta para cerrarse.
        assert!(!stage.is_enabled("create"));
        assert!(!stage.actions.iter().any(|action| matches!(action, Action::Close)));
        stage.data.shortcut = Some(Ok(()));
        stage.click_on(Id("kind", 1));
        assert!(stage.actions.iter().any(|action| matches!(action, Action::Close)));
    }

    #[test]
    fn a_path_gets_a_name_and_its_details() {
        let mut stage = stage();
        stage.click_on(Id("kind", 1));
        assert_eq!(stage.unreachable(), []);
        for (field, text) in [
            ("target", "/opt/juego/iniciar.sh"),
            ("arguments", "--nivel 2"),
            ("folder", "/opt/juego"),
        ] {
            stage.tab_to(field);
            stage.typed(text);
        }
        stage.click_on("terminal");
        stage.click_on("create");
        let Some(ShortcutChange::Create(shortcut)) = asked(&stage) else {
            panic!("no se pidió");
        };
        let expected = Shortcut {
            name: "iniciar".into(),
            target: "/opt/juego/iniciar.sh".into(),
            arguments: "--nivel 2".into(),
            folder: "/opt/juego".into(),
            icon: String::new(),
            terminal: true,
        };
        assert_eq!(*shortcut, expected);
    }

    #[test]
    fn a_page_has_no_arguments() {
        let mut stage = stage();
        stage.click_on(Id("kind", 1));
        stage.tab_to("arguments");
        stage.typed("-a");
        stage.click_on("target");
        stage.typed("https://www.debian.org/distrib");
        assert!(!stage.is_enabled("arguments") && !stage.is_enabled("terminal"));
        stage.click_on("create");
        let Some(ShortcutChange::Create(shortcut)) = asked(&stage) else {
            panic!("no se pidió");
        };
        assert_eq!(
            (shortcut.name.as_str(), shortcut.arguments.as_str()),
            ("www.debian.org", "")
        );
    }

    #[test]
    fn only_a_read_shortcut_can_be_saved() {
        let mut stage = Stage::new(
            Box::new(ShortcutDialog::edit("/e/juego.desktop".into())),
            Data::default(),
            Texts::new(false),
        );
        assert!(!stage.is_enabled("create") && !stage.is_enabled("target"));
        let original = Shortcut {
            name: "Juego".into(),
            target: "/opt/juego".into(),
            arguments: "-a".into(),
            ..Shortcut::default()
        };
        stage.data.read_shortcut = Some(Ok(original.clone()));
        stage.refresh();
        assert_eq!(stage.unreachable(), []);
        stage.tab_to("target");
        stage.key(Keysym::End);
        stage.typed("2");
        stage.click_on("create");
        // El nombre ya no sigue al destino.
        let edited = Shortcut {
            target: "/opt/juego2".into(),
            ..original.clone()
        };
        let change = ShortcutChange::Edit("/e/juego.desktop".into(), Box::new((original, edited)));
        assert_eq!(asked(&stage), Some(&change));
    }
}
