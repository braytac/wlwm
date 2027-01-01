//! Barra de tareas y menú Inicio.

use wlwm_config::{Alignment, Monitors, ProgramList, StartMenu, Taskbar as Settings};
use wlwm_ipc::{Relay, Request};
use wlwm_ui::{Color, Node, Rect, Style};

use crate::{
    applets::Applet,
    art::color,
    control::{Id, Kind, List, Row, Ui, Value, fill, place},
    data::{Found, Need},
    dialogs::{Pages, missing},
    view::{Action, Cx, Draft},
    worker,
};

pub struct Taskbar {
    draft: Draft<Settings>,
    start: Draft<StartMenu>,
    /// Íconos que cambian al aplicar, con su nuevo lugar.
    icons: Vec<(String, bool)>,
    selected: Option<usize>,
    /// Ya se borró la lista de archivos recientes.
    cleared: bool,
}

const ALIGNMENTS: [(Alignment, &str); 3] = [
    (Alignment::Skin, "bar.align_skin"),
    (Alignment::Left, "bar.align_left"),
    (Alignment::Center, "bar.align_center"),
];
/// Cada forma de listar los programas, su nombre y qué hace.
const PROGRAMS: [(ProgramList, &str, &str); 2] = [
    (ProgramList::All, "bar.all_programs", "bar.all_programs_note"),
    (ProgramList::Categories, "bar.categories", "bar.categories_note"),
];
const MONITORS: [(Monitors, &str); 2] = [
    (Monitors::All, "bar.all_monitors"),
    (Monitors::Primary, "bar.main_monitor"),
];

impl Taskbar {
    pub fn new(cx: &mut Cx) -> Self {
        Self {
            draft: Draft::new(cx.config.taskbar.clone()),
            start: Draft::new(cx.config.start_menu.clone()),
            icons: Vec::new(),
            selected: None,
            cleared: false,
        }
    }

    fn shown(&self, id: &str, now: bool) -> bool {
        let edited = self.icons.iter().find(|(other, _)| other == id);
        edited.map_or(now, |(_, shown)| *shown)
    }

    /// Una barra dibujada con lo elegido.
    fn sample(&self, ui: &mut Ui) {
        let settings = &self.draft.value;
        let area = Rect::new(27.0, 32.0, 330.0, 32.0);
        let mut parts = vec![place(
            Rect::new(0.0, 0.0, area.width, area.height),
            Node::space(0.0, 0.0).style(Style::fill(color::CATEGORY).border(1.0, color::FIELD_BORDER)),
        )];
        if !settings.autohide {
            let height = 18.0;
            let top = area.height - height - 1.0;
            let paper = Color::rgb(0xe8, 0xeb, 0xf2);
            parts.push(fill(Rect::new(1.0, top, area.width - 2.0, height), paper));
            let mut widths = vec![14.0];
            widths.extend(settings.search.then_some(14.0));
            widths.extend(settings.task_view.then_some(14.0));
            // Tres programas, uno con dos ventanas.
            let programs = if settings.group { 3 } else { 4 };
            widths.extend((0..programs).map(|_| 14.0));
            let total: f32 = widths.iter().map(|width| width + 4.0).sum();
            let mut x = if settings.alignment == Alignment::Center {
                ((area.width - total) / 2.0).round()
            } else {
                4.0
            };
            for (index, width) in widths.into_iter().enumerate() {
                let paint = if index == 0 {
                    color::SELECTION
                } else {
                    color::FIELD_BORDER
                };
                parts.push(fill(Rect::new(x, top + 3.0, width, 12.0), paint));
                x += width + 4.0;
            }
        } else {
            let paper = Color::rgb(0xe8, 0xeb, 0xf2);
            parts.push(fill(
                Rect::new(1.0, area.height - 3.0, area.width - 2.0, 2.0),
                paper,
            ));
        }
        ui.add("", area, Kind::Element(Node::stack(parts)));
    }
}

impl Pages for Taskbar {
    fn applet(&self) -> Applet {
        Applet::Taskbar
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Tray, Need::Skins]
    }

    fn height(&self) -> u32 {
        420
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["bar.taskbar", "bar.start", "bar.icons"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        if tab == "bar.start" {
            ui.group(15.0, 12.0, 354.0, 134.0, cx.t("bar.programs"));
            let mut y = 34.0;
            for (index, (programs, name, note)) in PROGRAMS.into_iter().enumerate() {
                let on = programs == self.start.value.programs;
                ui.radio(Id("programs", index as u32), 27.0, y, cx.t(name), on);
                ui.paragraph(46.0, y + 18.0, 311.0, 2, cx.t(note));
                y += 54.0;
            }
            ui.group(15.0, 156.0, 354.0, 128.0, cx.t("bar.recent_title"));
            ui.check("recent", 27.0, 178.0, cx.t("bar.recent"), self.start.value.recent);
            ui.paragraph(46.0, 196.0, 311.0, 2, cx.t("bar.recent_note"));
            ui.enable(!self.cleared);
            ui.button("clear_recent", 27.0, 238.0, 110.0, cx.t("bar.clear_recent"));
            ui.enable(true);
            ui.paragraph(147.0, 234.0, 210.0, 3, cx.t("bar.clear_recent_note"));
            return;
        }
        if tab == "bar.icons" {
            let Found::Ready(icons) = &cx.data.tray else {
                missing(ui, &cx.data.tray, cx.t("bar.asking"), cx.t("bar.no_bar"));
                return;
            };
            ui.paragraph(15.0, 14.0, 354.0, 3, cx.t("bar.icons_note"));
            let rows = icons.iter().map(|icon| Row {
                check: Some(self.shown(&icon.id, icon.shown)),
                ..Row::new(if icon.title.is_empty() {
                    &icon.id
                } else {
                    &icon.title
                })
            });
            let list = List {
                rows: rows.collect(),
                selected: self.selected,
                ..List::default()
            };
            ui.list("icons", Rect::new(15.0, 64.0, 354.0, 200.0), list);
            if icons.is_empty() {
                ui.enable(false);
                ui.text(24.0, 70.0, 300.0, cx.t("bar.no_icons"));
            }
            return;
        }
        ui.group(15.0, 12.0, 354.0, 176.0, cx.t("bar.look"));
        self.sample(ui);
        let settings = &self.draft.value;
        ui.check("autohide", 27.0, 76.0, cx.t("bar.autohide"), settings.autohide);
        ui.check("group", 27.0, 98.0, cx.t("bar.group"), settings.group);
        ui.text(27.0, 125.0, 120.0, cx.t("bar.align"));
        let names = ALIGNMENTS.map(|(_, name)| cx.t(name).to_owned());
        let at = ALIGNMENTS
            .iter()
            .position(|(alignment, _)| *alignment == settings.alignment);
        ui.combo("alignment", 157.0, 122.0, 200.0, names.to_vec(), at);
        ui.text(27.0, 153.0, 120.0, cx.t("bar.monitors"));
        let names = MONITORS.map(|(_, name)| cx.t(name).to_owned());
        let at = MONITORS
            .iter()
            .position(|(monitors, _)| *monitors == settings.monitors);
        ui.combo("monitors", 157.0, 150.0, 200.0, names.to_vec(), at);
        ui.group(15.0, 198.0, 354.0, 72.0, cx.t("bar.buttons"));
        // Una skin de una versión que no los tenía no los muestra.
        let skins = cx.data.skins.ready().map_or(&[][..], Vec::as_slice);
        let skin = &cx.config.appearance.skin;
        let mut skins = skins.iter().filter(|(installed, _)| installed.id == *skin);
        ui.enable(skins.all(|(_, skin)| skin.taskbar.extra_buttons));
        ui.check("search", 27.0, 218.0, cx.t("bar.search"), settings.search);
        ui.check(
            "task_view",
            27.0,
            240.0,
            cx.t("bar.task_view"),
            settings.task_view,
        );
        ui.enable(true);
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let settings = &mut self.draft.value;
        match (id.0, value) {
            ("autohide", Value::On(on)) => settings.autohide = on,
            ("group", Value::On(on)) => settings.group = on,
            ("search", Value::On(on)) => settings.search = on,
            ("task_view", Value::On(on)) => settings.task_view = on,
            ("recent", Value::On(on)) => self.start.value.recent = on,
            ("clear_recent", _) => {
                self.cleared = true;
                cx.act(Action::Ask(worker::Request::ClearRecent));
            }
            ("programs", _) => {
                if let Some((programs, ..)) = PROGRAMS.get(id.1 as usize) {
                    self.start.value.programs = *programs;
                }
            }
            ("alignment", Value::Pick(row)) => {
                if let Some((alignment, _)) = ALIGNMENTS.get(row) {
                    settings.alignment = *alignment;
                }
            }
            ("monitors", Value::Pick(row)) => {
                if let Some((monitors, _)) = MONITORS.get(row) {
                    settings.monitors = *monitors;
                }
            }
            ("icons", Value::Pick(row)) => self.selected = Some(row),
            ("icons", Value::Toggle(row) | Value::Open(row)) => {
                let icons = cx.data.tray.ready();
                if let Some(icon) = icons.and_then(|icons| icons.get(row)) {
                    let shown = !self.shown(&icon.id, icon.shown);
                    self.icons.retain(|(id, _)| *id != icon.id);
                    if shown != icon.shown {
                        self.icons.push((icon.id.clone(), shown));
                    }
                }
            }
            _ => {}
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.draft.is_dirty() || self.start.is_dirty() || !self.icons.is_empty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        for (id, shown) in std::mem::take(&mut self.icons) {
            cx.act(Action::Compositor(Request::Relay(Relay::ShowTray { id, shown })));
        }
        let (taskbar, start) = (self.draft.value.clone(), self.start.value.clone());
        cx.configure(|config| {
            config.taskbar = taskbar;
            config.start_menu = start;
        });
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.draft.sync(&cx.config.taskbar);
        self.start.sync(&cx.config.start_menu);
    }
}
