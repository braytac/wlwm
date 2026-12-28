//! Con qué programa se abre cada cosa.

use crate::{
    applets::Applet,
    control::{Id, Ui, Value},
    data::{Need, Program, Role},
    dialogs::{Pages, missing},
    view::{Action, Cx},
    worker::Request,
};

pub struct Defaults {
    /// Los que cambian al aplicar, por su id.
    edits: Vec<(Role, String)>,
}

fn text(role: Role) -> &'static str {
    match role {
        Role::Browser => "defaults.browser",
        Role::Mail => "defaults.mail",
        Role::Files => "defaults.files",
        Role::Terminal => "defaults.terminal",
        Role::Text => "defaults.text",
        Role::Pictures => "defaults.pictures",
        Role::Music => "defaults.music",
        Role::Video => "defaults.video",
    }
}

fn candidates<'a>(cx: &'a Cx, role: Role) -> Vec<&'a Program> {
    let list = cx.data.programs.ready().map_or(&[][..], |found| &found.list);
    list.iter()
        .filter(|program| program.roles.contains(&role))
        .collect()
}

/// El que está elegido sin contar lo que se editó.
fn saved<'a>(cx: &'a Cx, role: Role) -> Option<&'a str> {
    if role != Role::Terminal {
        return cx.data.programs.ready()?.chosen(role);
    }
    let command = &cx.config.programs.terminal;
    let programs = candidates(cx, role);
    let name = |command: &[String]| command.first()?.rsplit('/').next().map(str::to_owned);
    programs
        .iter()
        .find(|program| program.terminal == *command)
        .or_else(|| {
            programs
                .iter()
                .find(|program| name(&program.terminal) == name(command))
        })
        .map(|program| program.id.as_str())
}

impl Defaults {
    pub fn new(_: &mut Cx) -> Self {
        Self { edits: Vec::new() }
    }

    fn chosen<'a>(&'a self, cx: &'a Cx, role: Role) -> Option<&'a str> {
        let edited = self.edits.iter().find(|(other, _)| *other == role);
        edited.map(|(_, id)| id.as_str()).or_else(|| saved(cx, role))
    }
}

impl Pages for Defaults {
    fn applet(&self) -> Applet {
        Applet::Defaults
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Programs]
    }

    fn height(&self) -> u32 {
        410
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["defaults.programs"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        if cx.data.programs.ready().is_none() {
            let text = cx.t("programs.reading");
            missing(ui, &cx.data.programs, text, text);
            return;
        }
        ui.paragraph(15.0, 14.0, 354.0, 2, cx.t("defaults.note"));
        for (index, role) in Role::ALL.into_iter().enumerate() {
            let y = 52.0 + 29.0 * index as f32;
            ui.text(15.0, y + 3.0, 130.0, cx.t(text(role)));
            let programs = candidates(cx, role);
            let chosen = self.chosen(cx, role);
            let selected = programs
                .iter()
                .position(|program| Some(program.id.as_str()) == chosen);
            let names: Vec<String> = programs.iter().map(|program| program.name.clone()).collect();
            if names.is_empty() {
                ui.enable(false);
                let none = vec![cx.t("defaults.none").to_owned()];
                ui.combo(Id("role", index as u32), 150.0, y, 219.0, none, Some(0));
                ui.enable(true);
            } else {
                ui.combo(Id("role", index as u32), 150.0, y, 219.0, names, selected);
            }
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let ("role", Value::Pick(row)) = (id.0, value) else {
            return;
        };
        let Some(role) = Role::ALL.get(id.1 as usize).copied() else {
            return;
        };
        if let Some(program) = candidates(cx, role).get(row) {
            let id = program.id.clone();
            let same = saved(cx, role) == Some(id.as_str());
            self.edits.retain(|(other, _)| *other != role);
            if !same {
                self.edits.push((role, id));
            }
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        !self.edits.is_empty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        for (role, id) in std::mem::take(&mut self.edits) {
            if role != Role::Terminal {
                cx.act(Action::Ask(Request::Choose(role, id)));
                continue;
            }
            let command = candidates(cx, role)
                .into_iter()
                .find(|program| program.id == id)
                .map(|program| program.terminal.clone());
            if let Some(command) = command {
                cx.configure(|config| config.programs.terminal = command);
            }
        }
    }
}
