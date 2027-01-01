//! Programas instalados: abrirlos, buscarlos y desinstalarlos. Agregar es cosa del gestor de software
//! de la distribución.

use wlwm_ui::Rect;
use wlwm_xdg::locale::plain;

use crate::{
    applets::Applet,
    art::color,
    control::{Id, List, Row, Ui, Value, label},
    data::{Need, Program, Removal},
    dialogs::{Pages, missing},
    i18n::Texts,
    packages::{Plan, Problem, short},
    view::{Action, Cx, View},
    worker::Request,
};

#[derive(Default)]
pub struct Programs {
    find: String,
    /// El elegido, por su id: la lista cambia al buscar y al desinstalar.
    selected: Option<String>,
    /// Ya se puso el cursor en la búsqueda.
    focused: bool,
}

/// Los programas del menú inicio que tienen `find` en el nombre, sin mirar tildes ni mayúsculas.
pub fn matching<'a>(find: &str, cx: &'a Cx) -> Vec<&'a Program> {
    let find = plain(find.trim());
    let list = cx.data.programs.ready().map_or(&[][..], |found| &found.list);
    list.iter()
        .filter(|program| program.shown && plain(&program.name).contains(&find))
        .collect()
}

impl Programs {
    /// El elegido, si está a la vista.
    fn selected<'a>(&self, cx: &'a Cx) -> Option<&'a Program> {
        let id = self.selected.as_ref()?;
        let found = matching(&self.find, cx);
        found.into_iter().find(|program| program.id == *id)
    }
}

impl Pages for Programs {
    fn applet(&self) -> Applet {
        Applet::Programs
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Programs]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["programs.installed"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        let Some(found) = cx.data.programs.ready() else {
            let text = cx.t("programs.reading");
            missing(ui, &cx.data.programs, text, text);
            return;
        };
        ui.text(15.0, 15.0, 56.0, cx.t("programs.find"));
        ui.field("find", 73.0, 12.0, 296.0, &self.find, false);
        ui.text(15.0, 42.0, 354.0, cx.t("programs.list"));
        let programs = matching(&self.find, cx);
        let mut rows = Vec::new();
        for program in &programs {
            let names = [program.icon.as_str(), "application-x-executable"];
            rows.push(Row {
                icon: ui.icons.find(&names, None, 16, ui.scale),
                ..Row::new(&program.name)
            });
        }
        let empty = rows.is_empty();
        let list = List {
            rows,
            selected: programs
                .iter()
                .position(|program| Some(&program.id) == self.selected.as_ref()),
            ..List::default()
        };
        ui.list("installed", Rect::new(15.0, 60.0, 354.0, 210.0), list);
        if empty {
            let text = label(cx.t("programs.nothing"), color::DISABLED);
            ui.label(Rect::new(23.0, 66.0, 330.0, 15.0), text);
        }
        let selected = self.selected(cx);
        let note = match &cx.data.removal {
            Removal::Idle => selected.map(|program| program.comment.clone()),
            Removal::Checking => Some(cx.t("programs.checking").to_owned()),
            Removal::Removing(name) => Some(cx.texts.with("programs.removing", name)),
        };
        if let Some(note) = note {
            ui.paragraph(15.0, 276.0, 354.0, 2, &note);
        }
        ui.enable(selected.is_some() && cx.data.removal == Removal::Idle);
        ui.button("remove", 198.0, 312.0, 90.0, cx.t("programs.remove"));
        ui.enable(selected.is_some());
        ui.button("open", 294.0, 312.0, 75.0, cx.t("programs.open"));
        ui.enable(true);
        if found.store.is_some() {
            ui.button("store", 15.0, 312.0, 150.0, cx.t("programs.store"));
        } else {
            ui.paragraph(15.0, 309.0, 178.0, 2, cx.t("programs.no_store"));
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("find", Value::Text(text)) => {
                self.find = text;
                // Solo cuenta lo que está a la vista: al borrar la búsqueda no vuelve a aparecer
                // elegido algo que no se ve.
                if self.selected(cx).is_none() {
                    self.selected = None;
                }
                cx.act(Action::Reveal("installed".into(), 0));
            }
            ("installed", Value::Pick(row)) => {
                let found = matching(&self.find, cx);
                self.selected = found.get(row).map(|program| program.id.clone());
            }
            ("installed", Value::Open(row)) => {
                if let Some(program) = matching(&self.find, cx).get(row) {
                    cx.act(Action::Launch(program.id.clone()));
                }
            }
            ("open", _) => {
                if let Some(program) = self.selected(cx) {
                    cx.act(Action::Launch(program.id.clone()));
                }
            }
            ("remove", _) => {
                if let Some(program) = self.selected(cx) {
                    cx.act(Action::Ask(Request::PlanRemoval(program.id.clone())));
                }
            }
            ("store", _) => {
                if let Some(id) = cx.data.programs.ready().and_then(|found| found.store.clone()) {
                    cx.act(Action::Launch(id));
                }
            }
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        // El campo aparece recién con la lista.
        if !self.focused && cx.data.programs.ready().is_some() {
            self.focused = true;
            cx.act(Action::Focus("find".into()));
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        false
    }

    fn apply(&mut self, _: &mut Cx) {}
}

/// Por qué no se desinstaló un programa, en palabras.
pub fn explain(name: &str, problem: &Problem, texts: &Texts) -> String {
    let why = match problem {
        Problem::NotAPackage(file) => texts.with("programs.not_a_package", &file.to_string_lossy()),
        Problem::Needed(packages) => texts.with("programs.needed", &packages.join(", ")),
        Problem::Desktop => texts.get("programs.desktop").to_owned(),
        Problem::NoPassword => texts.get("programs.no_password").to_owned(),
        Problem::Denied => texts.get("programs.denied").to_owned(),
        Problem::Failed(reason) => texts.with("programs.failed", name) + " " + reason,
    };
    match problem {
        Problem::Failed(_) => why,
        _ => format!("{name}: {why}"),
    }
}

/// Pregunta antes de desinstalar, con todo lo que se va a ir.
pub struct RemoveDialog {
    plan: Plan,
}

impl RemoveDialog {
    pub fn new(plan: Plan) -> Self {
        Self { plan }
    }
}

impl View for RemoveDialog {
    fn title(&self, texts: &Texts) -> String {
        texts.get("programs.remove_title").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (380, if self.plan.also.is_empty() { 130 } else { 270 })
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&["dialog-warning"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        let question = cx.texts.with("programs.ask", &self.plan.name);
        ui.paragraph(62.0, 42.0, width - 80.0, 2, &question);
        if !self.plan.also.is_empty() {
            ui.text(62.0, 78.0, width - 80.0, cx.t("programs.also"));
            let list = List {
                rows: self.plan.also.iter().map(|name| Row::new(short(name))).collect(),
                ..List::default()
            };
            ui.list("also", Rect::new(62.0, 97.0, width - 78.0, height - 145.0), list);
        }
        let (y, middle) = (height - 35.0, width / 2.0);
        ui.button("yes", middle - 80.0, y, 75.0, cx.t("dialog.yes"));
        // No quitar nada es lo seguro: es lo que hace Intro.
        ui.default_button("cancel", middle + 5.0, y, 75.0, cx.t("dialog.no"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        match id.0 {
            "yes" => cx.act(Action::Ask(Request::Remove(self.plan.clone()))),
            "cancel" => {}
            _ => return,
        }
        cx.act(Action::Close);
    }
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::seat::keyboard::Keysym;

    use super::*;
    use crate::{
        data::{Data, Found, Programs},
        packages::Manager,
        stage::Stage,
    };

    fn programs(names: &[&str]) -> Found<Programs> {
        let program = |name: &&str| Program {
            id: format!("{name}.desktop"),
            name: (*name).to_owned(),
            shown: true,
            ..Program::default()
        };
        Found::Ready(Programs {
            list: names.iter().map(program).collect(),
            ..Programs::default()
        })
    }

    fn stage() -> Stage {
        let data = Data {
            programs: programs(&["Archivos", "Cámara", "Navegador"]),
            ..Data::default()
        };
        Stage::applet(Applet::Programs, data, Texts::new(false))
    }

    fn planned(stage: &Stage) -> Vec<&str> {
        let ids = stage.actions.iter().filter_map(|action| match action {
            Action::Ask(Request::PlanRemoval(id)) => Some(id.as_str()),
            _ => None,
        });
        ids.collect()
    }

    #[test]
    fn typing_narrows_the_list_and_removes_the_one_found() {
        let mut stage = stage();
        assert!(!stage.is_enabled("remove"));
        // Se escribe sin tocar nada antes, y sin la tilde.
        stage.typed("cama");
        stage.tab_to("installed");
        stage.key(Keysym::Down);
        stage.click_on("remove");
        assert_eq!(planned(&stage), ["Cámara.desktop"]);
        // Lo elegido deja de estarlo cuando no se ve.
        stage.tab_to("find");
        stage.typed("zzz");
        assert!(!stage.is_enabled("remove") && !stage.is_enabled("open"));
        assert_eq!(stage.unreachable(), []);
    }

    #[test]
    fn after_removing_nothing_else_gets_selected() {
        let mut stage = stage();
        stage.tab_to("installed");
        stage.key(Keysym::Down);
        assert!(stage.is_enabled("remove"));
        stage.data.removal = Removal::Removing("Archivos".into());
        stage.refresh();
        assert!(!stage.is_enabled("remove"));
        stage.data.removal = Removal::Idle;
        stage.data.programs = programs(&["Cámara", "Navegador"]);
        stage.refresh();
        assert!(!stage.is_enabled("remove"));
    }

    #[test]
    fn removing_has_to_be_confirmed() {
        let plan = Plan {
            name: "Cámara".into(),
            package: "camara".into(),
            manager: Manager::Apt,
            also: vec!["camara-datos".into()],
        };
        let dialog = || Box::new(RemoveDialog::new(plan.clone()));
        let removed = |stage: &Stage| {
            let mut actions = stage.actions.iter();
            actions.any(|action| matches!(action, Action::Ask(Request::Remove(asked)) if *asked == plan))
        };
        let mut stage = Stage::new(dialog(), Data::default(), Texts::new(false));
        stage.key(Keysym::Return);
        assert!(!removed(&stage));
        let mut stage = Stage::new(dialog(), Data::default(), Texts::new(false));
        stage.click_on("yes");
        assert!(removed(&stage));
    }
}
