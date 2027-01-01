//! Lo que se abre desde el escritorio: qué íconos se ven y la papelera.

use std::{ffi::OsString, time::Duration};

use wlwm_config::Desktop;
use wlwm_ui::Rect;
use wlwm_xdg::trash::Item;

use crate::{
    control::{Id, List, Row, Ui, Value},
    data::Need,
    i18n::Texts,
    view::{Action, Cx, Draft, View},
    worker::{Request, TrashChange},
};

/// Las casillas de los íconos del sistema: id, texto y dónde se guarda.
type Field = fn(&mut Desktop) -> &mut bool;
const SYSTEM: [(&str, &str, Field); 4] = [
    ("trash", "icons.trash", |desktop| &mut desktop.trash),
    ("home", "icons.home", |desktop| &mut desktop.home),
    ("computer", "icons.computer", |desktop| &mut desktop.computer),
    ("control_panel", "icons.control_panel", |desktop| {
        &mut desktop.control_panel
    }),
];

/// Elige qué íconos se ven en el escritorio.
pub struct DesktopIcons {
    desktop: Draft<Desktop>,
}

impl DesktopIcons {
    pub fn new(cx: &Cx) -> Self {
        Self {
            desktop: Draft::new(cx.config.desktop.clone()),
        }
    }

    /// Guarda solo lo de los íconos: el fondo se elige en otro lado.
    fn apply(&mut self, cx: &mut Cx) {
        let mut value = self.desktop.value.clone();
        cx.configure(|config| {
            config.desktop.icons = value.icons;
            for (.., field) in SYSTEM {
                *field(&mut config.desktop) = *field(&mut value);
            }
        });
    }
}

impl View for DesktopIcons {
    fn title(&self, texts: &Texts) -> String {
        texts.get("icons.title").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (360, 250)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let mut value = self.desktop.value.clone();
        ui.check("icons", 15.0, 42.0, cx.t("icons.show"), value.icons);
        ui.group(12.0, 68.0, width - 24.0, 122.0, cx.t("icons.system"));
        ui.enable(value.icons);
        for (index, (id, text, field)) in SYSTEM.into_iter().enumerate() {
            let y = 92.0 + 23.0 * index as f32;
            ui.check(id, 26.0, y, cx.t(text), *field(&mut value));
        }
        ui.enable(true);
        let y = height - 35.0;
        ui.default_button("ok", width - 246.0, y, 75.0, cx.t("dialog.ok"));
        ui.button("cancel", width - 165.0, y, 75.0, cx.t("dialog.cancel"));
        ui.enable(self.desktop.is_dirty());
        ui.button("apply", width - 84.0, y, 75.0, cx.t("dialog.apply"));
        ui.enable(true);
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("ok", _) => {
                if self.desktop.is_dirty() {
                    self.apply(cx);
                }
                cx.act(Action::Close);
            }
            ("cancel", _) => cx.act(Action::Close),
            ("apply", _) => self.apply(cx),
            ("icons", Value::On(on)) => self.desktop.value.icons = on,
            (name, Value::On(on)) => {
                if let Some((.., field)) = SYSTEM.iter().find(|(id, ..)| *id == name) {
                    *field(&mut self.desktop.value) = on;
                }
            }
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.desktop.sync(&cx.config.desktop);
    }
}

/// Cada cuánto se vuelve a mirar la papelera: otros programas también tiran cosas.
const REFRESH: Duration = Duration::from_secs(2);

/// Lo que hay en la papelera, para devolverlo o borrarlo.
#[derive(Default)]
pub struct TrashBin {
    /// Por nombre: la lista puede cambiar mientras está abierta.
    selected: Option<OsString>,
}

fn items<'a>(cx: &'a Cx) -> &'a [Item] {
    cx.data.trash.ready().map_or(&[], Vec::as_slice)
}

/// `2026-01-31T13:05:00` → `2026-01-31 13:05`.
fn when(deleted: &str) -> String {
    deleted.chars().take(16).collect::<String>().replace('T', " ")
}

impl TrashBin {
    fn selected<'a>(&self, cx: &'a Cx) -> Option<&'a Item> {
        items(cx)
            .iter()
            .find(|item| Some(&item.name) == self.selected.as_ref())
    }
}

impl View for TrashBin {
    fn title(&self, texts: &Texts) -> String {
        texts.get("trash.title").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (560, 340)
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Trash]
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let items = items(cx);
        let icons = ["folder", "text-x-generic"].map(|name| ui.icons.find(&[name], None, 16, ui.scale));
        let rows = items.iter().map(|item| {
            let original = item.original.as_deref();
            let name = original
                .and_then(|path| path.file_name())
                .unwrap_or(&item.name)
                .to_string_lossy()
                .into_owned();
            let folder = original
                .and_then(|path| path.parent())
                .map_or_else(String::new, |folder| folder.display().to_string());
            Row {
                icon: icons[usize::from(!item.directory)].clone(),
                cells: vec![name, folder, when(&item.deleted)],
                ..Row::default()
            }
        });
        let list = List {
            columns: vec![
                (cx.t("trash.name").to_owned(), 180.0),
                (cx.t("trash.place").to_owned(), 230.0),
                (cx.t("trash.deleted").to_owned(), 110.0),
            ],
            rows: rows.collect(),
            selected: items
                .iter()
                .position(|item| Some(&item.name) == self.selected.as_ref()),
            ..List::default()
        };
        ui.list("items", Rect::new(12.0, 38.0, width - 24.0, height - 86.0), list);
        let y = height - 35.0;
        let selected = self.selected(cx);
        ui.enable(selected.is_some_and(|item| item.original.is_some()));
        ui.button("restore", 12.0, y, 90.0, cx.t("trash.restore"));
        ui.enable(selected.is_some());
        ui.button("delete", 108.0, y, 90.0, cx.t("trash.delete"));
        ui.enable(!items.is_empty());
        ui.button("empty", 204.0, y, 120.0, cx.t("trash.empty"));
        ui.enable(true);
        ui.default_button("cancel", width - 87.0, y, 75.0, cx.t("trash.close"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("items", Value::Pick(row)) => {
                self.selected = items(cx).get(row).map(|item| item.name.clone());
            }
            ("restore", _) => {
                if let Some(name) = self.selected.take() {
                    cx.act(Action::Ask(Request::Trash(Some(TrashChange::Restore(name)))));
                }
            }
            ("delete", _) => {
                if let Some(item) = self.selected(cx) {
                    let name = item.original.as_deref().and_then(|path| path.file_name());
                    let name = name.unwrap_or(&item.name).to_string_lossy().into_owned();
                    let question = cx.texts.with("trash.ask_delete", &name);
                    let change = TrashChange::Delete(item.name.clone());
                    cx.act(Action::Show(Box::new(Confirm { question, change })));
                }
            }
            ("empty", _) => cx.act(Action::Show(Box::new(Confirm::empty(cx)))),
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn wakes(&self) -> Option<Duration> {
        Some(REFRESH)
    }

    fn tick(&mut self, cx: &mut Cx) {
        cx.act(Action::Ask(Request::Trash(None)));
    }
}

/// Pregunta antes de borrar para siempre.
pub struct Confirm {
    question: String,
    change: TrashChange,
}

impl Confirm {
    pub fn empty(cx: &Cx) -> Self {
        Self {
            question: cx.t("trash.ask_empty").to_owned(),
            change: TrashChange::Empty,
        }
    }
}

impl View for Confirm {
    fn title(&self, texts: &Texts) -> String {
        texts.get("trash.title").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (380, 150)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&["dialog-warning"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        ui.paragraph(62.0, 42.0, width - 80.0, 4, &self.question);
        let (y, middle) = (height - 35.0, width / 2.0);
        ui.button("yes", middle - 80.0, y, 75.0, cx.t("dialog.yes"));
        // No borrar es lo seguro: es lo que hace Intro.
        ui.default_button("cancel", middle + 5.0, y, 75.0, cx.t("dialog.no"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        match id.0 {
            "yes" => cx.act(Action::Ask(Request::Trash(Some(self.change.clone())))),
            "cancel" => {}
            _ => return,
        }
        cx.act(Action::Close);
    }
}
