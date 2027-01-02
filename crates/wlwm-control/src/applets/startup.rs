//! Programas que se abren al iniciar sesión, y el agente que pide la contraseña.

use std::ffi::OsString;

use wlwm_ui::Rect;
use wlwm_xdg::polkit;

use crate::{
    applets::Applet,
    control::{Id, List, Row, Ui, Value},
    data::{Need, Startup as Item},
    dialogs::{Pages, missing},
    view::{Action, Cx, Draft},
    worker::Request,
};

pub struct Startup {
    /// Los que cambian al aplicar.
    edits: Vec<(OsString, bool)>,
    selected: Option<usize>,
    /// Si se abre el agente de polkit, y cuál. Vacío: el primero instalado.
    agent: Draft<(bool, Vec<String>)>,
    /// Los agentes instalados: nombre y programa.
    agents: Vec<(&'static str, &'static str)>,
}

fn saved(cx: &Cx) -> (bool, Vec<String>) {
    let programs = &cx.config.programs;
    (programs.polkit, programs.polkit_agent.clone())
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
            agent: Draft::new(saved(cx)),
            agents: polkit::installed(),
        }
    }

    /// Lo que ofrece la lista desplegable: el automático, los instalados y, si está puesto a mano
    /// otro programa, ese.
    fn choices(&self, cx: &Cx) -> Vec<(String, Vec<String>)> {
        let first = self.agents.first().map_or("—", |(name, _)| name);
        let mut choices = vec![(cx.texts.with("startup.automatic", first), Vec::new())];
        let installed = self.agents.iter();
        choices.extend(installed.map(|(name, program)| ((*name).to_owned(), vec![(*program).to_owned()])));
        let chosen = &self.agent.value.1;
        if !choices.iter().any(|(_, command)| command == chosen) {
            choices.push((chosen.join(" "), chosen.clone()));
        }
        choices
    }

    fn password_page(&self, ui: &mut Ui, cx: &Cx) {
        ui.paragraph(15.0, 14.0, 354.0, 3, cx.t("startup.agent_note"));
        let (on, chosen) = &self.agent.value;
        ui.check("agent", 15.0, 70.0, cx.t("startup.agent_open"), *on);
        let choices = self.choices(cx);
        let selected = choices.iter().position(|(_, command)| command == chosen);
        ui.enable(*on);
        ui.text(15.0, 103.0, 70.0, cx.t("startup.agent"));
        let names = choices.into_iter().map(|(name, _)| name).collect();
        ui.combo("agent_program", 90.0, 99.0, 279.0, names, selected);
        ui.enable(true);
        let missing = self.agents.is_empty() && chosen.is_empty();
        if missing {
            ui.paragraph(15.0, 132.0, 354.0, 2, cx.t("startup.agent_missing"));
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
        vec!["startup.startup", "startup.password"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        if tab == "startup.password" {
            self.password_page(ui, cx);
            return;
        }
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
            ("agent", Value::On(on)) => self.agent.value.0 = on,
            ("agent_program", Value::Pick(index)) => {
                if let Some((_, command)) = self.choices(cx).into_iter().nth(index) {
                    self.agent.value.1 = command;
                }
            }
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
        !self.edits.is_empty() || self.agent.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        for (id, enabled) in std::mem::take(&mut self.edits) {
            cx.act(Action::Ask(Request::Enable(id, enabled)));
        }
        if self.agent.is_dirty() {
            let (on, command) = self.agent.value.clone();
            cx.configure(|config| {
                config.programs.polkit = on;
                config.programs.polkit_agent = command;
            });
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.agent.sync(&saved(cx));
    }
}
