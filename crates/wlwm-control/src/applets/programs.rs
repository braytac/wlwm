//! Programas instalados. Agregar y quitar es cosa del gestor de software de la distribución.

use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, List, Row, Ui, Value},
    data::{Need, Program},
    dialogs::{Pages, missing},
    view::{Action, Cx},
};

#[derive(Default)]
pub struct Programs {
    selected: Option<usize>,
}

pub fn shown<'a>(cx: &'a Cx) -> Vec<&'a Program> {
    let list = cx.data.programs.ready().map_or(&[][..], |found| &found.list);
    list.iter().filter(|program| program.shown).collect()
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
        ui.text(15.0, 14.0, 354.0, cx.t("programs.list"));
        let programs = shown(cx);
        let mut rows = Vec::new();
        for program in &programs {
            let names = [program.icon.as_str(), "application-x-executable"];
            rows.push(Row {
                icon: ui.icons.find(&names, None, 16, ui.scale),
                ..Row::new(&program.name)
            });
        }
        let list = List {
            rows,
            selected: self.selected,
            ..List::default()
        };
        ui.list("installed", Rect::new(15.0, 32.0, 354.0, 238.0), list);
        let selected = self.selected.and_then(|row| programs.get(row));
        if let Some(program) = selected {
            ui.paragraph(15.0, 276.0, 354.0, 2, &program.comment);
        }
        ui.enable(selected.is_some());
        ui.button("open", 294.0, 312.0, 75.0, cx.t("programs.open"));
        ui.enable(true);
        if found.store.is_some() {
            ui.button("store", 15.0, 312.0, 160.0, cx.t("programs.store"));
        } else {
            ui.paragraph(15.0, 309.0, 270.0, 2, cx.t("programs.no_store"));
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let launched = match (id.0, value) {
            ("installed", Value::Pick(row)) => {
                self.selected = Some(row);
                None
            }
            ("installed", Value::Open(row)) => shown(cx).get(row).map(|program| program.id.clone()),
            ("open", _) => {
                let programs = shown(cx);
                self.selected
                    .and_then(|row| programs.get(row))
                    .map(|program| program.id.clone())
            }
            ("store", _) => cx.data.programs.ready().and_then(|found| found.store.clone()),
            _ => None,
        };
        if let Some(id) = launched {
            cx.act(Action::Launch(id));
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        false
    }

    fn apply(&mut self, _: &mut Cx) {}
}
