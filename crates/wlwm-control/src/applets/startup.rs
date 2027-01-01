//! Programas que se abren al iniciar sesión.

use std::ffi::OsString;

use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, List, Row, Ui, Value},
    data::{Need, Startup as Item},
    dialogs::{Pages, missing},
    view::{Action, Cx},
    worker::Request,
};

pub struct Startup {
    /// Los que cambian al aplicar.
    edits: Vec<(OsString, bool)>,
    selected: Option<usize>,
}

impl Startup {
    pub fn new(cx: &mut Cx) -> Self {
        // Otro programa pudo haber cambiado algo desde la última vez.
        if cx.data.startup.ready().is_some() {
            cx.act(Action::Ask(Request::Startup));
        }
        Self {
            edits: Vec::new(),
            selected: None,
        }
    }

    fn enabled(&self, item: &Item) -> bool {
        let edited = self.edits.iter().find(|(id, _)| *id == item.id);
        edited.map_or(item.enabled, |(_, enabled)| *enabled)
    }
}

impl Pages for Startup {
    fn applet(&self) -> Applet {
        Applet::Startup
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Startup]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["startup.startup"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        let Some(items) = cx.data.startup.ready() else {
            let text = cx.t("startup.reading");
            missing(ui, &cx.data.startup, text, text);
            return;
        };
        ui.paragraph(15.0, 14.0, 354.0, 2, cx.t("startup.note"));
        let mut rows = Vec::new();
        for item in items {
            rows.push(Row {
                icon: ui
                    .icons
                    .find(&[&item.icon, "application-x-executable"], None, 16, ui.scale),
                check: Some(self.enabled(item)),
                cells: vec![item.name.clone()],
                ..Row::default()
            });
        }
        let list = List {
            rows: rows.into(),
            selected: self.selected,
            ..List::default()
        };
        ui.list("items", Rect::new(15.0, 50.0, 354.0, 250.0), list);
        if items.is_empty() {
            ui.enable(false);
            ui.text(24.0, 56.0, 330.0, cx.t("startup.empty"));
            ui.enable(true);
        }
        if let Some(item) = self.selected.and_then(|row| items.get(row)) {
            ui.paragraph(15.0, 308.0, 354.0, 2, &item.comment);
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("items", Value::Pick(row)) => self.selected = Some(row),
            ("items", Value::Toggle(row) | Value::Open(row)) => {
                let items = cx.data.startup.ready();
                if let Some(item) = items.and_then(|items| items.get(row)) {
                    let enabled = !self.enabled(item);
                    self.edits.retain(|(id, _)| *id != item.id);
                    if enabled != item.enabled {
                        self.edits.push((item.id.clone(), enabled));
                    }
                }
            }
            _ => {}
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        !self.edits.is_empty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        for (id, enabled) in std::mem::take(&mut self.edits) {
            cx.act(Action::Ask(Request::Enable(id, enabled)));
        }
    }
}
