//! Crea y cambia unidades con un formulario: cada opción con lo que le corresponde, y a mano solo lo
//! que no se puede elegir.

use std::{collections::HashSet, path::PathBuf};

use wlwm_ui::Rect;

use crate::{
    applets::unit_dialogs::{Picker, Question},
    art::color,
    control::{BAR, Id, Kind, List, Row, Ui, Value, label},
    dialogs::{Chooser, Message, tabs},
    i18n::Texts,
    unit_file::{Amount, Calendar, EVERY, INFINITY, PERCENT, UnitFile, escape_path, is_name_letter},
    unit_items::{Input, Item, Page, Scope, UnitKind, items},
    units::{Request, Unit},
    view::{Action, Answer, Cx, View},
};

/// Alto de un renglón del formulario.
const LINE: f32 = 25.0;
/// Dónde empieza lo que se completa, y lo que ocupa a la derecha el nombre de la opción.
const LEFT: f32 = 186.0;
const RIGHT: f32 = 160.0;
/// Renglones como mucho de una opción que se repite: el número de control lleva los dos.
const MOST: usize = 100;

/// Qué se ve de la unidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Form(Page),
    File,
}

/// Una opción en el formulario. Las que no están en [`items`] se escriben a mano.
struct Field {
    section: String,
    key: String,
    label: &'static str,
    input: Input,
    many: bool,
    page: Page,
}

/// Lo que se puede elegir en una lista desplegable.
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    /// Nada: vale lo de systemd.
    Unset,
    Value(String),
    /// Escribirlo a mano.
    Other,
    /// Una medida, con el número que ya estaba.
    Unit(usize),
    Every(usize),
}

/// Lo que se está eligiendo en otro cuadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    Units(usize),
    Unit(usize),
    Path(usize, usize),
    Options,
    /// Si se guarda aunque systemd encontró algo.
    SaveAnyway,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Reading,
    Editing,
    Checking,
    Saving,
}

pub struct Editor {
    scope: Scope,
    kind: UnitKind,
    /// El nombre sin el tipo, al crear.
    stem: String,
    /// El nombre entero de la que se cambia.
    original: Option<String>,
    /// De dónde se lee.
    path: PathBuf,
    /// Cómo estaba la unidad, si se cambia una.
    was: Option<Unit>,
    items: Vec<Item>,
    file: UnitFile,
    tab: usize,
    offset: f32,
    row: Option<usize>,
    /// Opciones que no son comunes y se agregaron, por su número.
    added: HashSet<usize>,
    /// Las que se escriben a mano aunque tengan valores para elegir.
    custom: HashSet<(usize, usize)>,
    asking: Option<Asking>,
    stage: Stage,
}

/// Lo habitual para empezar una unidad.
fn blank(kind: UnitKind, scope: Scope) -> UnitFile {
    let mut file = UnitFile::default();
    file.set("Unit", "Description", &[String::new()]);
    let own: &[(&str, &str)] = match kind {
        UnitKind::Service => &[("Type", "simple"), ("ExecStart", "")],
        UnitKind::Timer => &[("OnCalendar", "*-*-* 00:00:00"), ("Persistent", "yes")],
        _ => &[],
    };
    if let Some(section) = kind.section() {
        for (key, value) in own {
            file.set(section, key, &[(*value).to_owned()]);
        }
    }
    if let Some(target) = kind.wanted_by(scope) {
        file.set("Install", "WantedBy", &[target.to_owned()]);
    }
    file
}

impl Editor {
    pub fn create(scope: Scope) -> Self {
        let kind = UnitKind::Service;
        Self {
            scope,
            kind,
            stem: String::new(),
            original: None,
            path: PathBuf::new(),
            was: None,
            items: items(kind, scope),
            file: blank(kind, scope),
            tab: 0,
            offset: 0.0,
            row: None,
            added: HashSet::new(),
            custom: HashSet::new(),
            asking: None,
            stage: Stage::Editing,
        }
    }

    /// `None` si no tiene un archivo.
    pub fn edit(scope: Scope, unit: &Unit, cx: &mut Cx) -> Option<Self> {
        let path = unit.path.clone()?;
        // Un alias o lo que sale de un molde se cambian en el archivo que usan.
        let name = path.file_name()?.to_str()?.to_owned();
        let kind = UnitKind::of(&name)?;
        cx.act(Action::Units(Request::Read(path.clone())));
        Some(Self {
            kind,
            original: Some(name),
            path,
            was: Some(unit.clone()),
            items: items(kind, scope),
            file: UnitFile::default(),
            stage: Stage::Reading,
            ..Self::create(scope)
        })
    }

    fn read_only(&self, cx: &Cx) -> bool {
        !cx.data.units.can_change(self.scope) || self.was.as_ref().is_some_and(|unit| unit.source().is_none())
    }

    fn tabs(&self) -> Vec<(Tab, &'static str)> {
        let mut tabs = vec![(Tab::Form(Page::General), "unit.general")];
        if self.kind.section().is_some() {
            tabs.push((Tab::Form(Page::Own), self.kind.text()));
        }
        tabs.push((Tab::Form(Page::Dependencies), "unit.dependencies"));
        tabs.push((Tab::Form(Page::Install), "unit.install"));
        tabs.push((Tab::File, "unit.file"));
        tabs
    }

    fn page(&self) -> Option<Page> {
        match self.tabs().get(self.tab) {
            Some((Tab::Form(page), _)) => Some(*page),
            _ => None,
        }
    }

    /// El nombre con el que se guarda. `None` si falta.
    fn name(&self) -> Option<String> {
        if let Some(name) = &self.original {
            return Some(name.clone());
        }
        let stem = match self.kind.named_after() {
            Some(key) => escape_path(self.file.get(self.kind.section()?, key)?.trim())?,
            None => self.stem.clone(),
        };
        (!stem.is_empty() && !stem.ends_with('@')).then(|| format!("{stem}.{}", self.kind.suffix()))
    }

    /// Todas las opciones: las conocidas, con un número que no cambia, y las demás del archivo.
    fn fields(&self) -> Vec<Field> {
        let mut fields: Vec<Field> = self
            .items
            .iter()
            .map(|item| Field {
                section: item.section.to_owned(),
                key: item.key.to_owned(),
                label: item.label,
                input: item.input,
                many: item.many,
                page: item.page,
            })
            .collect();
        for section in self.file.sections() {
            let page = match section {
                "Unit" => Page::General,
                "Install" => Page::Install,
                name if Some(name) == self.kind.section() => Page::Own,
                // Las secciones de otros programas se ven en el archivo.
                _ => continue,
            };
            for key in self.file.keys(section) {
                if !fields
                    .iter()
                    .any(|field| field.section == section && field.key == key)
                {
                    fields.push(Field {
                        section: section.to_owned(),
                        key: key.to_owned(),
                        label: "",
                        input: Input::Text,
                        many: true,
                        page,
                    });
                }
            }
        }
        fields
    }

    fn values(&self, field: &Field) -> Vec<String> {
        if matches!(field.input, Input::Units(_)) {
            return self.file.words(&field.section, &field.key);
        }
        let all = self.file.all(&field.section, &field.key);
        if field.many {
            return all.into_iter().take(MOST).map(ToOwned::to_owned).collect();
        }
        all.last().map(ToString::to_string).into_iter().collect()
    }

    fn is_shown(&self, index: usize, field: &Field) -> bool {
        !field.label.is_empty() || self.added.contains(&index) || !self.values(field).is_empty()
    }

    /// Renglones que ocupa una opción.
    fn lines(&self, field: &Field) -> usize {
        let values = self.values(field);
        match field.input {
            Input::Units(_) => values.len() + 1,
            _ if field.many => values.len().max(1) + usize::from(self.has_more(&values)),
            _ => 1,
        }
    }

    /// Se ofrece agregar otro renglón: el último ya está completo.
    fn has_more(&self, values: &[String]) -> bool {
        values.last().is_some_and(|value| !value.trim().is_empty()) && values.len() < MOST
    }

    /// Cambia el valor de un renglón. `None` lo saca.
    fn put(&mut self, field: &Field, row: usize, value: Option<String>) {
        let mut values = self.values(field);
        match value {
            Some(value) => {
                if row >= values.len() {
                    values.resize(row + 1, String::new());
                }
                values[row] = value;
            }
            None if row < values.len() => {
                values.remove(row);
            }
            None => {}
        }
        if matches!(field.input, Input::Units(_)) && !values.is_empty() {
            values = vec![values.join(" ")];
        }
        self.file.set(&field.section, &field.key, &values);
    }

    /// Lo que ofrece la lista desplegable de un renglón, y cuál está elegido.
    fn choices(&self, index: usize, row: usize, cx: &Cx) -> (Vec<(String, Pick)>, usize) {
        let fields = self.fields();
        let Some(field) = fields.get(index) else {
            return (Vec::new(), 0);
        };
        let value = self.values(field).get(row).cloned().unwrap_or_default();
        let mut list = Vec::new();
        let unset = |default: &str| {
            let text = if default.is_empty() {
                cx.t("unit.unset").to_owned()
            } else {
                cx.texts.with("unit.default", default)
            };
            (text, Pick::Unset)
        };
        let find = |list: &[(String, Pick)], wanted: &Pick| list.iter().position(|(_, pick)| pick == wanted);
        let chosen = Pick::Value(value.clone());
        match field.input {
            Input::Switch(default) => {
                let names = [cx.t("dialog.no"), cx.t("dialog.yes")];
                list.push(unset(names[usize::from(default)]));
                for (value, name) in [("yes", names[1]), ("no", names[0])] {
                    list.push((name.to_owned(), Pick::Value(value.into())));
                }
                let on = match value.to_lowercase().as_str() {
                    "1" | "yes" | "y" | "true" | "t" | "on" => Some(1),
                    "0" | "no" | "n" | "false" | "f" | "off" => Some(2),
                    "" => Some(0),
                    _ => None,
                };
                if let Some(on) = on {
                    return (list, on);
                }
            }
            Input::Choice(values) => {
                let named = |(value, text): &(&str, &'static str)| {
                    if text.is_empty() {
                        (*value).to_owned()
                    } else {
                        format!("{value}: {}", cx.texts.get(text))
                    }
                };
                list.push(unset(values.first().map_or("", |(value, _)| *value)));
                let values = values.iter().filter(|(value, _)| !value.is_empty());
                list.extend(values.map(|choice| (named(choice), Pick::Value(choice.0.into()))));
            }
            Input::User | Input::Group => {
                list.push(unset(""));
                let listing = cx.data.units.listing(self.scope).ready();
                let names = listing.map_or(&[][..], |listing| match field.input {
                    Input::User => &listing.users,
                    _ => &listing.groups,
                });
                list.extend(names.iter().map(|name| (name.clone(), Pick::Value(name.clone()))));
            }
            Input::Suggest(values) => {
                list.push(unset(""));
                list.extend(
                    values
                        .iter()
                        .map(|value| ((*value).to_owned(), Pick::Value((*value).into()))),
                );
                list.push((cx.t("unit.other").to_owned(), Pick::Other));
                let known = value.is_empty() || find(&list, &chosen).is_some();
                if self.custom.contains(&(index, row)) || !known {
                    let last = list.len() - 1;
                    return (list, last);
                }
            }
            Input::Amount(units) => {
                list.push(unset(""));
                for (at, unit) in units.iter().enumerate() {
                    list.push((cx.t(unit_text(units, unit)).to_owned(), Pick::Unit(at)));
                }
                let amount = Amount::parse(&value, units).filter(|_| !value.is_empty());
                return (list, amount.map_or(0, |amount| amount.unit + 1));
            }
            Input::Calendar => {
                list.push(unset(""));
                for (at, text) in EVERY_TEXT.iter().enumerate() {
                    list.push((cx.t(text).to_owned(), Pick::Every(at)));
                }
                list.push((cx.t("unit.other").to_owned(), Pick::Other));
                let last = list.len() - 1;
                let custom = self.custom.contains(&(index, row));
                let at = match Calendar::parse(&value) {
                    Some(calendar) if !custom => calendar.every + 1,
                    None if value.is_empty() && !custom => 0,
                    _ => last,
                };
                return (list, at);
            }
            _ => {}
        }
        if value.is_empty() {
            return (list, 0);
        }
        // Un valor que no se conoce se muestra igual.
        let at = find(&list, &chosen).unwrap_or_else(|| {
            list.push((value, chosen));
            list.len() - 1
        });
        (list, at)
    }

    /// Un renglón de una opción, en `area`.
    fn widget(&self, ui: &mut Ui, (index, row): (usize, usize), field: &Field, area: Rect, cx: &Cx) {
        let id = |name| Id(name, number(index, row));
        let value = self.values(field).get(row).cloned().unwrap_or_default();
        let Rect { x, y, width, .. } = area;
        let choose = |ui: &mut Ui, width: f32| {
            let (list, at) = self.choices(index, row, cx);
            let other = list.get(at).is_some_and(|(_, pick)| *pick == Pick::Other);
            let names = list.into_iter().map(|(name, _)| name).collect();
            ui.combo(id("choice"), x, y, width, names, Some(at));
            other
        };
        match field.input {
            Input::Text | Input::Units(_) => ui.field(id("text"), x, y, width, &value, false),
            Input::Number => ui.field(id("number"), x, y, 90.0, &value, false),
            Input::Path(_) => {
                ui.field(id("text"), x, y, width - 90.0, &value, false);
                ui.button(id("browse"), x + width - 84.0, y - 1.0, 84.0, cx.t("unit.browse"));
            }
            Input::Switch(_) | Input::Choice(_) | Input::User | Input::Group => {
                choose(ui, width);
            }
            Input::Suggest(_) | Input::Calendar => {
                let half = (width * 0.5).floor().min(170.0);
                if choose(ui, half) {
                    ui.field(id("text"), x + half + 6.0, y, width - half - 6.0, &value, false);
                } else if matches!(field.input, Input::Calendar)
                    && let Some(calendar) = Calendar::parse(&value).filter(|calendar| calendar.has_time())
                {
                    let x = x + half + 8.0;
                    ui.text(x, y + 3.0, 24.0, cx.t("unit.at"));
                    ui.spin(id("hour"), (x + 24.0, y, 42.0), calendar.hour, (0, 23), 2);
                    ui.text(x + 69.0, y + 3.0, 6.0, ":");
                    ui.spin(id("minute"), (x + 75.0, y, 42.0), calendar.minute, (0, 59), 2);
                }
            }
            Input::Amount(units) => {
                let amount = Amount::parse(&value, units);
                if value.is_empty() || amount.is_some() {
                    let amount = amount.filter(|_| !value.is_empty());
                    let limitless = amount
                        .as_ref()
                        .is_some_and(|amount| units.get(amount.unit) == Some(&INFINITY));
                    let wide = if amount.is_some() && !limitless { 70.0 } else { 0.0 };
                    if wide > 0.0 {
                        let number = amount.map(|amount| amount.number).unwrap_or_default();
                        ui.field(id("amount"), x, y, wide - 6.0, &number, false);
                    }
                    let (list, at) = self.choices(index, row, cx);
                    let names = list.into_iter().map(|(name, _)| name).collect();
                    ui.combo(id("choice"), x + wide, y, 150.0, names, Some(at));
                } else {
                    // Escrito de otra forma: se deja como está.
                    ui.field(id("text"), x, y, width, &value, false);
                }
            }
            Input::Unit(_) => {
                let shown = if value.is_empty() {
                    self.same_name(field, cx)
                } else {
                    value.clone()
                };
                ui.text(x + 2.0, y + 3.0, width - 92.0, &shown);
                ui.button(id("unit"), x + width - 84.0, y - 1.0, 84.0, cx.t("unit.choose"));
            }
        }
    }

    /// La unidad que inicia si no se elige otra: el servicio con el mismo nombre.
    fn same_name(&self, field: &Field, cx: &Cx) -> String {
        let same = self.name().filter(|_| field.label == "unit.triggers");
        let stem = same.as_deref().and_then(|name| name.rsplit_once('.'));
        stem.map_or_else(
            || cx.t("unit.unset").to_owned(),
            |(stem, _)| cx.texts.with("unit.default", &format!("{stem}.service")),
        )
    }

    /// El encabezado de la primera página: el nombre, el tipo y de dónde viene.
    fn header(&self, ui: &mut Ui, mut y: f32, width: f32, cx: &Cx) -> f32 {
        ui.text(12.0, y + 3.0, LEFT - 16.0, cx.t("units.name"));
        let wide = width - LEFT - RIGHT;
        if self.original.is_some() || self.kind.named_after().is_some() {
            let name = self.name().unwrap_or_else(|| cx.t("unit.named_after").to_owned());
            ui.text(LEFT + 2.0, y + 3.0, wide + RIGHT - 10.0, &name);
        } else {
            ui.field("name", LEFT, y, wide, &self.stem, false);
            let suffix = format!(".{}", self.kind.suffix());
            ui.text(LEFT + wide + 4.0, y + 3.0, 90.0, &suffix);
        }
        y += LINE;
        ui.text(12.0, y + 3.0, LEFT - 16.0, cx.t("unit.kind"));
        if self.original.is_some() {
            ui.text(LEFT + 2.0, y + 3.0, wide, cx.t(self.kind.text()));
        } else {
            let kinds = UnitKind::creatable(self.scope);
            let names = kinds.iter().map(|kind| cx.t(kind.text()).to_owned()).collect();
            let at = kinds.iter().position(|kind| *kind == self.kind);
            ui.combo("kind", LEFT, y, wide, names, at);
        }
        y + LINE
    }

    /// Por qué no se puede cambiar, o qué pasa al guardar.
    fn note(&self, cx: &Cx) -> Option<String> {
        let unit = self.was.as_ref()?;
        if unit.source().is_none() {
            return Some(cx.t("unit.generated_note").to_owned());
        }
        if self.read_only(cx) {
            return Some(cx.t("units.locked").to_owned());
        }
        let folder = crate::units::own_folder(self.scope);
        let packaged = self.path.parent() != Some(&folder);
        packaged.then(|| cx.texts.with("unit.packaged_note", &folder.display().to_string()))
    }

    fn form(&self, ui: &mut Ui, page: Page, area: Rect, cx: &Cx) {
        let fields = self.fields();
        ui.clip(Some(area));
        ui.at((area.x, area.y - self.offset));
        let mut y = 8.0;
        if page == Page::General {
            y = self.header(ui, y, area.width, cx);
        }
        let wide = area.width - LEFT - RIGHT;
        for (index, field) in fields.iter().enumerate() {
            if field.page != page || !self.is_shown(index, field) {
                continue;
            }
            let name = if field.label.is_empty() {
                &field.key
            } else {
                cx.texts.get(field.label)
            };
            ui.text(12.0, y + 3.0, LEFT - 16.0, name);
            // El nombre de la opción, para quien la conoce así o la quiere buscar.
            if !field.label.is_empty() {
                let key = label(&field.key, color::NOTE);
                ui.label(
                    Rect::new(area.width - RIGHT + 32.0, y + 3.0, RIGHT - 34.0, 15.0),
                    key,
                );
            }
            let values = self.values(field);
            let drop = |ui: &mut Ui, row: usize, y: f32| {
                let x = area.width - RIGHT + 4.0;
                ui.button(Id("drop", number(index, row)), x, y - 1.0, 23.0, "×");
            };
            if matches!(field.input, Input::Units(_)) {
                for (row, name) in values.iter().enumerate() {
                    ui.text(LEFT + 2.0, y + 3.0, wide - 4.0, name);
                    drop(ui, row, y);
                    y += LINE;
                }
                let id = Id("units", number(index, 0));
                ui.button(id, LEFT, y - 1.0, 110.0, cx.t("unit.add_units"));
                y += LINE;
                continue;
            }
            let rows = if field.many { values.len().max(1) } else { 1 };
            for row in 0..rows {
                let place = Rect::new(LEFT, y, wide, 21.0);
                self.widget(ui, (index, row), field, place, cx);
                let single = matches!(field.input, Input::Unit(_)) && !values.is_empty();
                if field.many && values.len() > 1 || single {
                    drop(ui, row, y);
                }
                y += LINE;
            }
            if field.many && self.has_more(&values) {
                let id = Id("more", number(index, values.len()));
                ui.link(id, LEFT + 2.0, y, wide, None, cx.t("unit.add_row"));
                y += LINE;
            }
        }
        if self.options(page).next().is_some() {
            ui.link("options", 12.0, y + 6.0, 300.0, None, cx.t("unit.more_options"));
        }
        ui.at((0.0, 0.0));
        ui.clip(None);
    }

    /// Lo que ocupa una página del formulario.
    fn height(&self, page: Page) -> f32 {
        let fields = self.fields();
        let shown = fields
            .iter()
            .enumerate()
            .filter(|(index, field)| field.page == page && self.is_shown(*index, field));
        let lines: usize = shown.map(|(_, field)| self.lines(field)).sum();
        let header = if page == Page::General { 2 } else { 0 };
        (lines + header + 1) as f32 * LINE + 16.0
    }

    /// Las opciones de una página que todavía no se ven.
    fn options(&self, page: Page) -> impl Iterator<Item = (usize, &Item)> {
        self.items.iter().enumerate().filter(move |(index, item)| {
            item.page == page
                && !item.is_common()
                && !self.added.contains(index)
                && self.file.all(item.section, item.key).is_empty()
        })
    }

    /// Las unidades que se pueden nombrar. Un molde no: le falta el nombre.
    fn known(&self, kinds: &[UnitKind], cx: &Cx) -> Vec<(String, String)> {
        let own = self.name();
        let listing = cx.data.units.listing(self.scope).ready();
        listing
            .into_iter()
            .flat_map(|listing| &listing.units)
            .filter(|unit| !unit.is_template() && Some(&unit.name) != own.as_ref())
            .filter(|unit| kinds.is_empty() || unit.kind().is_some_and(|kind| kinds.contains(&kind)))
            .map(|unit| (unit.name.clone(), unit.description.clone()))
            .collect()
    }

    fn complain(&self, text: String, cx: &mut Cx) {
        let message = Message::error(cx, text);
        cx.act(Action::Show(message));
    }

    fn open_tab(&mut self, page: Page) {
        let found = self.tabs().iter().position(|(tab, _)| *tab == Tab::Form(page));
        self.tab = found.unwrap_or(0);
        self.offset = 0.0;
    }

    fn save(&mut self, cx: &mut Cx) {
        if self.stage != Stage::Editing || self.read_only(cx) {
            return;
        }
        for group in self.kind.required() {
            let has = |key: &&str| {
                [self.kind.section().unwrap_or_default(), "Unit"]
                    .iter()
                    .any(|section| {
                        let values = self.file.all(section, key);
                        values.iter().any(|value| !value.trim().is_empty())
                    })
            };
            if !group.iter().any(has) {
                let labels = self
                    .items
                    .iter()
                    .filter(|item| item.is_common() && group.contains(&item.key));
                let names: Vec<&str> = labels.map(|item| cx.texts.get(item.label)).collect();
                self.complain(cx.texts.with("unit.needs", &names.join(", ")), cx);
                self.open_tab(Page::Own);
                return;
            }
        }
        let Some(name) = self.name() else {
            self.complain(
                cx.t(if self.kind.named_after().is_some() {
                    "unit.bad_path"
                } else {
                    "unit.needs_name"
                })
                .to_owned(),
                cx,
            );
            self.open_tab(if self.kind.named_after().is_some() {
                Page::Own
            } else {
                Page::General
            });
            return;
        };
        if self.original.is_none() && cx.data.units.find(self.scope, &name).is_some() {
            self.complain(cx.texts.with("unit.name_taken", &name), cx);
            self.open_tab(Page::General);
            return;
        }
        self.stage = Stage::Checking;
        cx.act(Action::Units(Request::Check(self.scope, name, self.file.text())));
    }

    fn send(&mut self, cx: &mut Cx) {
        if let Some(name) = self.name() {
            self.stage = Stage::Saving;
            cx.act(Action::Units(Request::Save(self.scope, name, self.file.text())));
        }
    }

    /// Lo que pasa al elegir en una lista desplegable.
    fn picked(&mut self, index: usize, row: usize, at: usize, cx: &Cx) {
        let (list, _) = self.choices(index, row, cx);
        let (Some((_, pick)), Some(field)) = (list.into_iter().nth(at), self.fields().into_iter().nth(index))
        else {
            return;
        };
        let old = self.values(&field).get(row).cloned().unwrap_or_default();
        self.custom.remove(&(index, row));
        let value = match pick {
            Pick::Unset => None,
            Pick::Value(value) => Some(value),
            Pick::Other => {
                self.custom.insert((index, row));
                Some(old)
            }
            Pick::Unit(unit) => {
                let Input::Amount(units) = field.input else { return };
                let number = Amount::parse(&old, units).map(|amount| amount.number);
                let number = number.filter(|number| !number.is_empty());
                let number = number.unwrap_or_else(|| "1".into());
                Some(Amount { number, unit }.text(units))
            }
            Pick::Every(every) => {
                let old = Calendar::parse(&old);
                let (hour, minute) = old.map_or((0, 0), |old| (old.hour, old.minute));
                Some(Calendar { every, hour, minute }.text())
            }
        };
        if value.is_none() {
            // Sigue a la vista aunque quede sin valor.
            self.added.insert(index);
        }
        self.put(&field, row, value);
    }

    fn ask_units(&mut self, index: usize, cx: &mut Cx) {
        let fields = self.fields();
        let Some(field) = fields.get(index) else { return };
        let (kinds, many) = match field.input {
            Input::Units(kinds) => (kinds, true),
            Input::Unit(kinds) => (kinds, false),
            _ => return,
        };
        let taken = self.values(field);
        let mut options = self.known(kinds, cx);
        options.retain(|(name, _)| !taken.contains(name));
        let title = if field.label.is_empty() {
            field.key.clone()
        } else {
            cx.texts.get(field.label).to_owned()
        };
        self.asking = Some(if many {
            Asking::Units(index)
        } else {
            Asking::Unit(index)
        });
        cx.act(Action::Show(Box::new(Picker::new(title, options, many))));
    }

    fn browse(&mut self, index: usize, row: usize, cx: &mut Cx) {
        let fields = self.fields();
        let Some(field) = fields.get(index) else { return };
        let Input::Path(wanted) = field.input else { return };
        let value = self.values(field).get(row).cloned().unwrap_or_default();
        let (_, path, _) = command(&value);
        let folder = if path.starts_with('/') {
            PathBuf::from(path)
        } else if field.key.starts_with("Exec") {
            "/usr/bin".into()
        } else {
            std::env::home_dir().unwrap_or_else(|| "/".into())
        };
        self.asking = Some(Asking::Path(index, row));
        let chooser = Chooser::listing(wanted, folder, cx);
        cx.act(Action::Show(chooser));
    }

    fn file(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        let text = self.file.text();
        let list = List {
            rows: text.lines().map(Row::new).collect(),
            selected: self.row,
            ..List::default()
        };
        ui.text(
            area.x + 12.0,
            area.y + 10.0,
            area.width - 24.0,
            cx.t("unit.file_note"),
        );
        let list_area = Rect::new(
            area.x + 12.0,
            area.y + 32.0,
            area.width - 24.0,
            area.height - 44.0,
        );
        ui.list("file", list_area, list);
    }
}

/// Opción y renglón en un solo número, para el control.
fn number(index: usize, row: usize) -> u32 {
    (index * MOST + row.min(MOST - 1)) as u32
}

/// Un comando en partes: los signos que systemd admite adelante, el programa y lo demás.
fn command(value: &str) -> (&str, &str, &str) {
    let start = value.find(|c: char| !"@-:+!|".contains(c)).unwrap_or(value.len());
    let (signs, rest) = value.split_at(start);
    if let Some(quoted) = rest.strip_prefix('"')
        && let Some((path, rest)) = quoted.split_once('"')
    {
        return (signs, path, rest);
    }
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (path, rest) = rest.split_at(end);
    (signs, path, rest)
}

const EVERY_TEXT: [&str; EVERY.len()] = [
    "unit.every_minute",
    "unit.every_hour",
    "unit.every_day",
    "unit.every_weekday",
    "unit.every_monday",
    "unit.every_tuesday",
    "unit.every_wednesday",
    "unit.every_thursday",
    "unit.every_friday",
    "unit.every_saturday",
    "unit.every_sunday",
    "unit.every_month",
    "unit.every_year",
];

fn unit_text(units: &[&str], unit: &str) -> &'static str {
    match unit {
        INFINITY => "unit.no_limit",
        "%" if units == PERCENT => "unit.percent_cpu",
        "%" => "unit.percent_memory",
        "K" => "unit.kilobytes",
        "M" => "unit.megabytes",
        "G" => "unit.gigabytes",
        "T" => "unit.terabytes",
        "ms" => "unit.milliseconds",
        "s" => "unit.seconds",
        "min" => "unit.minutes",
        "h" => "unit.hours",
        _ => "unit.days",
    }
}

impl View for Editor {
    fn title(&self, texts: &Texts) -> String {
        match &self.original {
            Some(name) => texts.with("dialog.properties", name),
            None => texts.get("unit.new_title").to_owned(),
        }
    }

    fn size(&self) -> (u32, u32) {
        (700, 560)
    }

    fn is_resizable(&self) -> bool {
        true
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let sheet = Rect::new(9.0, 56.0, width - 18.0, height - 98.0);
        let names = self
            .tabs()
            .iter()
            .map(|(_, name)| cx.texts.get(name).to_owned())
            .collect();
        tabs(ui, names, self.tab, sheet);
        let read_only = self.read_only(cx);
        let inside = Rect::new(
            sheet.x + 1.0,
            sheet.y + 2.0,
            sheet.width - 4.0,
            sheet.height - 5.0,
        );
        if self.stage == Stage::Reading {
            ui.text(24.0, 70.0, 300.0, cx.t("units.reading"));
        } else if let Some(page) = self.page() {
            let content = self.height(page);
            let mut area = inside;
            self.offset = self.offset.clamp(0.0, (content - area.height).max(0.0));
            if content > area.height {
                area.width -= BAR;
                let bar = Rect::new(area.x + area.width, area.y, BAR, area.height);
                let offset = self.offset;
                ui.add("scroll", bar, Kind::Scroll { offset, content });
            }
            ui.enable(!read_only && self.stage == Stage::Editing);
            self.form(ui, page, area, cx);
            ui.enable(true);
        } else {
            self.file(ui, inside, cx);
        }
        let y = height - 33.0;
        let note = match self.stage {
            Stage::Checking => Some(cx.t("unit.checking").to_owned()),
            Stage::Saving => Some(cx.t("unit.saving").to_owned()),
            _ => self.note(cx),
        };
        if let Some(note) = note {
            ui.paragraph(12.0, y - 3.0, width - 190.0, 2, &note);
        }
        if read_only {
            ui.default_button("cancel", width - 84.0, y, 75.0, cx.t("dialog.close"));
            return;
        }
        ui.enable(self.stage == Stage::Editing);
        ui.default_button("save", width - 165.0, y, 75.0, cx.t("unit.save"));
        ui.enable(true);
        ui.button("cancel", width - 84.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let (index, row) = (id.1 as usize / MOST, id.1 as usize % MOST);
        let field = self.fields().into_iter().nth(index);
        match (id.0, value, field) {
            ("tab", _, _) => {
                self.tab = id.1 as usize;
                self.offset = 0.0;
                cx.act(Action::Reveal("file".into(), 0));
            }
            ("scroll", Value::Number(offset), _) => self.offset = offset as f32,
            ("file", Value::Pick(row), _) => self.row = Some(row),
            ("cancel", ..) => cx.act(Action::Close),
            ("save", ..) => self.save(cx),
            _ if self.read_only(cx) => {}
            ("name", Value::Text(text), _) => {
                let text = text.replace(' ', "-");
                self.stem = text.chars().filter(|c| is_name_letter(*c)).collect();
            }
            ("kind", Value::Pick(row), _) => {
                let kind = UnitKind::creatable(self.scope).get(row).copied();
                if let Some(kind) = kind.filter(|kind| *kind != self.kind) {
                    let about = self
                        .file
                        .get("Unit", "Description")
                        .unwrap_or_default()
                        .to_owned();
                    self.kind = kind;
                    self.items = items(kind, self.scope);
                    self.file = blank(kind, self.scope);
                    self.file.set("Unit", "Description", &[about]);
                    self.added.clear();
                    self.custom.clear();
                }
            }
            ("text", Value::Text(text), Some(field)) => self.put(&field, row, Some(text)),
            ("number", Value::Text(text), Some(field)) => {
                let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                self.put(&field, row, Some(digits));
            }
            ("amount", Value::Text(text), Some(field)) => {
                let Input::Amount(units) = field.input else { return };
                let old = self.values(&field).get(row).cloned().unwrap_or_default();
                if let Some(mut amount) = Amount::parse(&old, units) {
                    amount.number = text.chars().filter(char::is_ascii_digit).collect();
                    self.put(&field, row, Some(amount.text(units)));
                }
            }
            ("hour" | "minute", Value::Number(number), Some(field)) => {
                let old = self.values(&field).get(row).cloned().unwrap_or_default();
                if let Some(mut calendar) = Calendar::parse(&old) {
                    if id.0 == "hour" {
                        calendar.hour = number;
                    } else {
                        calendar.minute = number;
                    }
                    self.put(&field, row, Some(calendar.text()));
                }
            }
            ("choice", Value::Pick(at), _) => self.picked(index, row, at, cx),
            ("drop", _, Some(field)) => {
                self.custom.retain(|(other, _)| *other != index);
                self.put(&field, row, None);
            }
            ("more", _, Some(field)) => {
                let new = match field.input {
                    Input::Calendar => "*-*-* 00:00:00".to_owned(),
                    _ => String::new(),
                };
                self.put(&field, row, Some(new));
                cx.act(Action::Focus(Id("text", number(index, row))));
            }
            ("units" | "unit", ..) => self.ask_units(index, cx),
            ("browse", ..) => self.browse(index, row, cx),
            ("options", ..) => {
                let Some(page) = self.page() else { return };
                let options = self.options(page);
                let mut options: Vec<(String, String)> = options
                    .map(|(_, item)| (item.key.to_owned(), format!("[{}]", item.section)))
                    .collect();
                options.sort();
                self.asking = Some(Asking::Options);
                let title = cx.t("unit.options_title").to_owned();
                cx.act(Action::Show(Box::new(Picker::new(title, options, true))));
            }
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        let state = &cx.data.units;
        match self.stage {
            Stage::Reading => match &state.text {
                Some((path, Ok(text))) if *path == self.path => {
                    self.file = UnitFile::parse(text);
                    self.stage = Stage::Editing;
                }
                Some((path, Err(error))) if *path == self.path => {
                    cx.act(Action::Show(Message::notice(cx.t("dialog.error"), error)));
                    cx.act(Action::Close);
                }
                _ => {}
            },
            Stage::Checking => {
                let name = self.name();
                let found = state
                    .checked
                    .as_ref()
                    .filter(|(other, _)| Some(other) == name.as_ref());
                match found {
                    Some((_, found)) if found.is_empty() => self.send(cx),
                    Some((_, found)) => {
                        self.stage = Stage::Editing;
                        self.asking = Some(Asking::SaveAnyway);
                        cx.act(Action::Show(Box::new(Question {
                            text: cx.t("unit.save_anyway").to_owned(),
                            request: None,
                            details: found.clone(),
                        })));
                    }
                    None => {}
                }
            }
            Stage::Saving => {
                let name = self.name();
                let Some((_, done)) = state
                    .saved
                    .as_ref()
                    .filter(|(other, _)| Some(other) == name.as_ref())
                else {
                    return;
                };
                if !done {
                    self.stage = Stage::Editing;
                    return;
                }
                self.stage = Stage::Editing;
                if let Some(name) = name {
                    cx.act(Action::Answer(Answer::Saved(self.scope, name)));
                }
                cx.act(Action::Close);
            }
            Stage::Editing => {}
        }
    }

    fn answered(&mut self, answer: &Answer, cx: &mut Cx) {
        let Some(asking) = self.asking.take() else { return };
        match (asking, answer) {
            (Asking::SaveAnyway, Answer::Yes) => self.send(cx),
            (Asking::Options, Answer::Names(names)) => {
                let found = self.items.iter().enumerate();
                let found = found.filter(|(_, item)| names.iter().any(|name| name == item.key));
                // La misma opción puede estar en otra página, ya a la vista.
                let page = self.page();
                let found = found.filter(|(_, item)| Some(item.page) == page);
                self.added.extend(found.map(|(index, _)| index));
            }
            (Asking::Units(index), Answer::Names(names)) => {
                if let Some(field) = self.fields().get(index) {
                    let mut all = self.values(field);
                    all.extend(names.iter().cloned());
                    self.file.set(&field.section, &field.key, &[all.join(" ")]);
                }
            }
            (Asking::Unit(index), Answer::Names(names)) => {
                if let Some(field) = self.fields().get(index) {
                    self.put(field, 0, names.first().cloned());
                }
            }
            (Asking::Path(index, row), Answer::Path(path)) => {
                let Some(field) = self.fields().into_iter().nth(index) else {
                    return;
                };
                // El signo «%» tiene un significado para systemd.
                let path = path.to_string_lossy().replace('%', "%%");
                let value = if field.key.starts_with("Exec") {
                    let old = self.values(&field).get(row).cloned().unwrap_or_default();
                    let (signs, _, rest) = command(&old);
                    if path.contains(' ') {
                        format!("{signs}\"{path}\"{rest}")
                    } else {
                        format!("{signs}{path}{rest}")
                    }
                } else {
                    path
                };
                self.put(&field, row, Some(value));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::seat::keyboard::Keysym;

    use super::*;
    use crate::{data::Data, stage::Stage, units::Listing};

    fn data() -> Data {
        let mut data = Data::default();
        let unit = |name: &str| Unit {
            name: name.into(),
            ..Unit::default()
        };
        let listing = Listing {
            units: ["network-online.target", "getty@.service", "viejo.service"]
                .map(unit)
                .to_vec(),
            ..Listing::default()
        };
        data.units.listed(Scope::User, Ok(listing));
        data
    }

    fn create() -> Stage {
        Stage::new(Box::new(Editor::create(Scope::User)), data(), Texts::new(false))
    }

    fn index(kind: UnitKind, key: &str) -> usize {
        let items = items(kind, Scope::User);
        items.iter().position(|item| item.key == key).unwrap()
    }

    fn control(name: &'static str, key: &str, row: usize) -> Id {
        Id(name, number(index(UnitKind::Service, key), row))
    }

    fn fill(stage: &mut Stage, id: Id, text: &str) {
        stage.click_on(id);
        stage.typed(text);
    }

    /// Lo que se pidió revisar: nombre y archivo.
    fn checked(stage: &mut Stage) -> Option<(String, String)> {
        stage.actions.drain(..).find_map(|action| match action {
            Action::Units(Request::Check(_, name, text)) => Some((name, text)),
            _ => None,
        })
    }

    #[test]
    fn a_service_is_made_by_choosing() {
        let mut stage = create();
        stage.click_on("save");
        // Falta el programa: lo avisa y va a su página.
        assert!(checked(&mut stage).is_none());
        fill(&mut stage, control("text", "ExecStart", 0), "/bin/sleep 9");
        // Reiniciar: «si falla», con el teclado.
        stage.click_on(control("choice", "Restart", 0));
        stage.key(Keysym::Down);
        stage.key(Keysym::Down);
        stage.key(Keysym::Return);
        stage.click_on(Id("tab", 0));
        fill(&mut stage, "name".into(), "mi prueba/");
        fill(&mut stage, control("text", "Description", 0), "Una prueba");
        stage.click_on(Id("tab", 2));
        stage.click_on(control("units", "After", 0));
        assert!(matches!(stage.actions.pop(), Some(Action::Show(_))));
        stage.answer(&Answer::Names(vec![
            "network-online.target".into(),
            "viejo.service".into(),
        ]));
        stage.click_on(control("drop", "After", 1));
        stage.click_on("save");
        let (name, text) = checked(&mut stage).unwrap();
        assert_eq!(name, "mi-prueba.service");
        assert_eq!(
            text,
            "[Unit]\nDescription=Una prueba\nAfter=network-online.target\n\n[Service]\nType=simple\n\
             ExecStart=/bin/sleep 9\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n"
        );
        // Sin nada que objetar, se guarda; y cuando se guardó, se cierra.
        stage.data.units.checked = Some((name.clone(), Vec::new()));
        stage.refresh();
        assert!(matches!(
            stage.actions.pop(),
            Some(Action::Units(Request::Save(..)))
        ));
        stage.data.units.saved = Some((name, true));
        stage.refresh();
        assert!(matches!(stage.actions.pop(), Some(Action::Close)));
    }

    #[test]
    fn what_systemd_finds_is_asked_first() {
        let mut stage = create();
        fill(&mut stage, "name".into(), "x");
        stage.click_on(Id("tab", 1));
        fill(&mut stage, control("text", "ExecStart", 0), "/noesta");
        stage.click_on("save");
        stage.data.units.checked = Some(("x.service".into(), vec!["no está".into()]));
        stage.refresh();
        assert!(matches!(stage.actions.pop(), Some(Action::Show(_))));
        stage.answer(&Answer::Yes);
        assert!(
            stage
                .actions
                .iter()
                .any(|action| matches!(action, Action::Units(Request::Save(..))))
        );
    }

    #[test]
    fn a_taken_name_is_refused() {
        let mut stage = create();
        fill(&mut stage, "name".into(), "viejo");
        stage.click_on(Id("tab", 1));
        fill(&mut stage, control("text", "ExecStart", 0), "/bin/true");
        stage.click_on("save");
        assert!(checked(&mut stage).is_none());
    }

    #[test]
    fn a_time_limit_is_a_number_and_a_unit() {
        let mut stage = create();
        stage.click_on(Id("tab", 1));
        let choice = control("choice", "RestartSec", 0);
        // Sin definir → segundos.
        for _ in 0..2 {
            stage.tab_to_id(choice);
            stage.key(Keysym::Down);
        }
        let amount = control("amount", "RestartSec", 0);
        stage.tab_to_id(amount);
        stage.key(Keysym::End);
        stage.typed("5x");
        fill(&mut stage, control("text", "ExecStart", 0), "/bin/true");
        stage.click_on(Id("tab", 0));
        fill(&mut stage, "name".into(), "x");
        stage.click_on("save");
        assert!(checked(&mut stage).unwrap().1.contains("\nRestartSec=15s\n"));
    }

    #[test]
    fn every_page_is_reached_with_the_keyboard() {
        for tab in 0..5 {
            let mut stage = create();
            stage.click_on(Id("tab", tab));
            assert_eq!(stage.unreachable(), [], "{tab}");
        }
    }

    #[test]
    fn a_program_is_replaced_and_its_arguments_stay() {
        assert_eq!(command("-/bin/sh -c x"), ("-", "/bin/sh", " -c x"));
        assert_eq!(command("\"/a b\" c"), ("", "/a b", " c"));
        assert_eq!(command(""), ("", "", ""));
    }

    #[test]
    fn searching_finds_names_first() {
        let option = |name: &str, about: &str| (name.to_owned(), about.to_owned());
        let options = vec![
            option("a.service", "Uses the network"),
            option("my-network.service", ""),
            option("network-online.target", "Network"),
            option("z.service", ""),
        ];
        let picker = Picker::new(String::new(), options, false);
        let mut stage = Stage::new(Box::new(picker), Data::default(), Texts::new(false));
        stage.typed("network");
        let names: Vec<_> = stage
            .list("options")
            .rows
            .iter()
            .map(|row| row.cells[0].clone())
            .collect();
        assert_eq!(
            names,
            ["network-online.target", "my-network.service", "a.service"]
        );
        stage.key(Keysym::Return);
        let chosen = stage.actions.iter().find_map(|action| match action {
            Action::Answer(Answer::Names(names)) => Some(names.clone()),
            _ => None,
        });
        assert_eq!(chosen, Some(vec!["network-online.target".to_owned()]));
    }
}
