//! Cuadros chicos del gestor de servicios: preguntas, el registro y la búsqueda en una lista.

use std::collections::BTreeSet;

use wlwm_ui::Rect;
use wlwm_xdg::locale::plain;

use crate::{
    art::color,
    control::{Id, List, Row, Ui, Value, label},
    i18n::Texts,
    unit_file::is_name_letter,
    unit_items::Scope,
    units::{Order, Request},
    view::{Action, Answer, Cx, View},
};

/// Pregunta antes de hacer algo. Lo seguro es lo que hace Intro.
pub struct Question {
    pub text: String,
    /// Lo que se hace al contestar que sí. Sin nada, se le avisa a la ventana que preguntó.
    pub request: Option<Request>,
    /// Lo que systemd encontró, renglón por renglón.
    pub details: Vec<String>,
}

impl View for Question {
    fn title(&self, texts: &Texts) -> String {
        texts.get("applets.services").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        if self.details.is_empty() {
            (420, 160)
        } else {
            (600, 300)
        }
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&["dialog-question"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        let lines = if self.details.is_empty() { 4 } else { 2 };
        ui.paragraph(62.0, 42.0, width - 80.0, lines, &self.text);
        if !self.details.is_empty() {
            let list = List {
                rows: self.details.iter().map(Row::new).collect(),
                ..List::default()
            };
            let area = Rect::new(16.0, 82.0, width - 32.0, height - 130.0);
            ui.list("details", area, list);
        }
        let (y, middle) = (height - 35.0, width / 2.0);
        ui.button("yes", middle - 80.0, y, 75.0, cx.t("dialog.yes"));
        ui.default_button("cancel", middle + 5.0, y, 75.0, cx.t("dialog.no"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        match id.0 {
            "yes" => cx.act(match self.request.take() {
                Some(request) => Action::Units(request),
                None => Action::Answer(Answer::Yes),
            }),
            "cancel" => {}
            _ => return,
        }
        cx.act(Action::Close);
    }
}

/// Pide el nombre con el que se usa un molde: lo que va después de la arroba.
pub struct Instance {
    pub scope: Scope,
    pub order: Order,
    /// El molde, como `getty@.service`.
    pub template: String,
    pub name: String,
}

impl View for Instance {
    fn title(&self, _: &Texts) -> String {
        self.template.clone()
    }

    fn size(&self) -> (u32, u32) {
        (420, 158)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        ui.paragraph(16.0, 42.0, width - 32.0, 2, cx.t("units.instance"));
        let (before, after) = self.template.split_once('@').unwrap_or_default();
        let before = format!("{before}@");
        let left = ui.text_width(&before, false) + 2.0;
        let right = ui.text_width(after, false) + 2.0;
        ui.text(16.0, 85.0, left, &before);
        let wide = (width - 36.0 - left - right).min(200.0);
        ui.field("name", 18.0 + left, 82.0, wide, &self.name, false);
        ui.text(22.0 + left + wide, 85.0, right, after);
        let y = height - 35.0;
        ui.enable(!self.name.is_empty());
        ui.default_button("ok", width - 172.0, y, 75.0, cx.t("dialog.ok"));
        ui.enable(true);
        ui.button("cancel", width - 91.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("name", Value::Text(text)) => self.name = text.chars().filter(|c| is_name_letter(*c)).collect(),
            ("ok", _) => {
                let name = self.template.replacen('@', &format!("@{}", self.name), 1);
                cx.act(Action::Units(Request::Change(self.scope, self.order, name)));
                cx.act(Action::Close);
            }
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }
}

/// Lo último que registró una unidad.
pub struct Log {
    scope: Scope,
    name: String,
    selected: Option<usize>,
}

impl Log {
    pub fn new(scope: Scope, name: &str, cx: &mut Cx) -> Box<Self> {
        cx.act(Action::Units(Request::Log(scope, name.to_owned())));
        Box::new(Self {
            scope,
            name: name.to_owned(),
            selected: None,
        })
    }
}

impl View for Log {
    fn title(&self, texts: &Texts) -> String {
        texts.with("units.log_of", &self.name)
    }

    fn size(&self) -> (u32, u32) {
        (760, 440)
    }

    fn is_resizable(&self) -> bool {
        true
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let found = cx.data.units.log.as_ref().filter(|(name, _)| *name == self.name);
        let lines = found.map(|(_, lines)| lines);
        let list = List {
            rows: lines.into_iter().flatten().map(Row::new).collect(),
            selected: self.selected,
            ..List::default()
        };
        let area = Rect::new(14.0, 40.0, width - 28.0, height - 120.0);
        ui.list("lines", area, list);
        if lines.is_none() {
            ui.text(area.x + 8.0, area.y + 6.0, 300.0, cx.t("units.reading"));
        }
        // Un renglón largo se lee entero abajo.
        let chosen = self.selected.and_then(|row| lines?.get(row));
        if let Some(line) = chosen {
            ui.paragraph(14.0, height - 74.0, width - 28.0, 2, line);
        }
        let y = height - 35.0;
        ui.button("refresh", 14.0, y, 90.0, cx.t("units.refresh"));
        ui.default_button("cancel", width - 89.0, y, 75.0, cx.t("dialog.close"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("lines", Value::Pick(row)) => self.selected = Some(row),
            ("refresh", _) => {
                self.selected = None;
                cx.act(Action::Units(Request::Log(self.scope, self.name.clone())));
            }
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }
}

/// Elige de una lista larga mientras se escribe parte del nombre.
pub struct Picker {
    pub title: String,
    /// Nombre y descripción.
    pub options: Vec<(String, String)>,
    /// Se puede marcar más de uno.
    pub many: bool,
    find: String,
    selected: Option<String>,
    marked: BTreeSet<String>,
}

impl Picker {
    pub fn new(title: String, options: Vec<(String, String)>, many: bool) -> Self {
        let selected = options.first().map(|(name, _)| name.clone());
        Self {
            title,
            options,
            many,
            find: String::new(),
            selected,
            marked: BTreeSet::new(),
        }
    }

    /// Lo que coincide: primero lo que empieza así, después lo que lo tiene en el nombre, y al final
    /// lo que lo tiene en la descripción.
    fn found(&self) -> Vec<&(String, String)> {
        let find = plain(self.find.trim());
        let rank = |(name, detail): &(String, String)| {
            let name = plain(name);
            if name.starts_with(&find) {
                Some(0)
            } else if name.contains(&find) {
                Some(1)
            } else {
                plain(detail).contains(&find).then_some(2)
            }
        };
        let options = self.options.iter();
        let mut found: Vec<_> = options
            .filter_map(|option| Some((rank(option)?, option)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, option)| option).collect()
    }

    fn toggle(&mut self, name: String) {
        if !self.marked.remove(&name) {
            self.marked.insert(name);
        }
    }

    /// Lo marcado, o lo que está elegido si no se marcó nada.
    fn chosen(&self) -> Vec<String> {
        if self.marked.is_empty() {
            self.selected.iter().cloned().collect()
        } else {
            self.marked.iter().cloned().collect()
        }
    }

    fn accept(&self, cx: &mut Cx) {
        cx.act(Action::Answer(Answer::Names(self.chosen())));
        cx.act(Action::Close);
    }
}

impl View for Picker {
    fn title(&self, _: &Texts) -> String {
        self.title.clone()
    }

    fn size(&self) -> (u32, u32) {
        (560, 420)
    }

    fn is_resizable(&self) -> bool {
        true
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        ui.text(14.0, 43.0, 56.0, cx.t("units.find"));
        ui.field("find", 72.0, 40.0, width - 86.0, &self.find, false);
        let found = self.found();
        let rows = found.iter().map(|(name, detail)| Row {
            check: self.many.then(|| self.marked.contains(name)),
            cells: vec![name.clone(), detail.clone()],
            ..Row::default()
        });
        let list = List {
            columns: vec![
                (cx.t("units.name").to_owned(), ((width - 28.0) * 0.45).floor()),
                (cx.t("units.description").to_owned(), 100.0),
            ],
            rows: rows.collect(),
            selected: found
                .iter()
                .position(|(name, _)| Some(name) == self.selected.as_ref()),
            ..List::default()
        };
        let area = Rect::new(14.0, 70.0, width - 28.0, height - 116.0);
        ui.list("options", area, list);
        if found.is_empty() {
            let text = label(cx.t("units.nothing"), color::DISABLED);
            ui.label(Rect::new(area.x + 8.0, area.y + 26.0, 300.0, 15.0), text);
        }
        let y = height - 35.0;
        if !self.marked.is_empty() {
            let count = self.marked.len().to_string();
            ui.text(14.0, y + 4.0, 200.0, &cx.texts.with("units.marked", &count));
        }
        ui.enable(!self.chosen().is_empty());
        ui.default_button("ok", width - 170.0, y, 75.0, cx.t("dialog.ok"));
        ui.enable(true);
        ui.button("cancel", width - 89.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let name = |view: &Self, row: usize| view.found().get(row).map(|(name, _)| name.clone());
        match (id.0, value) {
            ("find", Value::Text(text)) => {
                self.find = text;
                // Al escribir, lo elegido es lo primero que coincide.
                self.selected = name(self, 0);
                cx.act(Action::Reveal("options".into(), 0));
            }
            ("options", Value::Pick(row)) => self.selected = name(self, row),
            ("options", Value::Toggle(row)) => {
                if let Some(name) = name(self, row) {
                    self.toggle(name);
                }
            }
            ("options", Value::Open(row)) => {
                self.selected = name(self, row);
                if self.marked.is_empty() {
                    self.accept(cx);
                } else if let Some(name) = self.selected.clone() {
                    self.toggle(name);
                }
            }
            ("ok", _) => self.accept(cx),
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }
}
