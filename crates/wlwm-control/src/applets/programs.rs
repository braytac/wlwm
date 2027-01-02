//! Programas instalados: abrirlos, buscarlos y desinstalarlos, de a uno o varios a la vez.

use std::collections::BTreeSet;

use wlwm_ui::{Rect, Style};
use wlwm_xdg::locale::plain;

use crate::{
    applets::Applet,
    art::color,
    catalog::Package,
    control::{Element, Id, Kind, List, Row, Ui, Value, label},
    data::{Data, Need, Program, Work},
    i18n::Texts,
    order::{self, Sort},
    packages::{Plan, Problem, Progress, Step, short},
    view::{Action, Cx, View},
    worker::Request,
};

/// Los programas del menú inicio que tienen `find` en el nombre, sin mirar tildes ni mayúsculas.
pub fn matching<'a>(find: &str, data: &'a Data) -> Vec<&'a Program> {
    let find = plain(find.trim());
    let list = data.programs.ready().map_or(&[][..], |found| &found.list);
    list.iter()
        .filter(|program| program.shown && plain(&program.name).contains(&find))
        .collect()
}

/// Algo que se puede quitar. La lista cambia al buscar y al desinstalar, así que no alcanza la fila.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// Por el id del programa.
    Program(String),
    /// Un paquete que no está en el menú, por su nombre.
    Package(String),
}

enum Item<'a> {
    Program(&'a Program),
    Package(&'a Package),
}

impl Item<'_> {
    fn key(&self) -> Key {
        match self {
            Self::Program(program) => Key::Program(program.id.clone()),
            Self::Package(package) => Key::Package(package.name.clone()),
        }
    }
}

#[derive(Default)]
pub struct Programs {
    find: String,
    selected: Option<Key>,
    marked: BTreeSet<Key>,
    /// También los paquetes que no tienen un programa en el menú.
    everything: bool,
    /// Ya se puso el cursor en la búsqueda.
    focused: bool,
    sort: Sort,
}

/// El paquete de un programa o el que ya es.
fn package<'a>(item: &Item<'a>, data: &'a Data) -> Option<&'a Package> {
    let inventory = data.inventory.ready()?;
    match item {
        Item::Program(program) => inventory.package(inventory.owners.get(&program.id)?),
        Item::Package(package) => Some(package),
    }
}

/// `12,5 MB`. Vacío si no se sabe.
fn size_text(bytes: u64, spanish: bool) -> String {
    if bytes == 0 {
        return String::new();
    }
    if bytes < 1 << 20 {
        return format!("{} KB", bytes.div_ceil(1024));
    }
    let (value, unit) = if bytes < 1 << 30 {
        (bytes as f64 / f64::from(1 << 20), "MB")
    } else {
        (bytes as f64 / f64::from(1 << 30), "GB")
    };
    let text = format!("{value:.1} {unit}");
    if spanish { text.replace('.', ",") } else { text }
}

impl Programs {
    /// Lo que se ve al buscar `find`.
    fn items<'a>(&self, find: &str, data: &'a Data) -> Vec<Item<'a>> {
        let mut items: Vec<Item> = matching(find, data).into_iter().map(Item::Program).collect();
        let find = plain(find.trim());
        if let Some(inventory) = data.inventory.ready().filter(|_| self.everything) {
            let owned: BTreeSet<&String> = matching("", data)
                .into_iter()
                .filter_map(|program| inventory.owners.get(&program.id))
                .collect();
            let others = inventory
                .list
                .iter()
                .filter(|package| !package.library && !owned.contains(&package.name));
            items.extend(
                others
                    .filter(|package| plain(&package.name).contains(&find))
                    .map(Item::Package),
            );
        }
        if let Some((column, ascending)) = self.sort {
            let name = |item: &Item<'a>| match item {
                Item::Program(program) => program.name.as_str(),
                Item::Package(package) => package.name.as_str(),
            };
            items.sort_by(|a, b| {
                let field = |item| package(item, data);
                match column {
                    0 => order::texts(name(a), name(b), ascending),
                    1 => {
                        let version = |item| field(item).map_or("", |package| &package.installed);
                        order::texts(version(a), version(b), ascending)
                    }
                    _ => {
                        let size = |item| field(item).map_or(0, |package| package.size);
                        let (a, b) = (size(a), size(b));
                        // Lo que no se sabe va al final.
                        let order = if ascending { a.cmp(&b) } else { b.cmp(&a) };
                        (a == 0).cmp(&(b == 0)).then(order)
                    }
                }
            });
        }
        items
    }

    fn toggle(&mut self, key: Key) {
        if !self.marked.remove(&key) {
            self.marked.insert(key);
        }
    }

    fn program(&self) -> Option<&String> {
        match self.selected.as_ref()? {
            Key::Program(id) => Some(id),
            Key::Package(_) => None,
        }
    }
}

/// Lo que dice una ventana sobre el cambio en marcha, si hay uno, y su barra de avance.
pub fn working(ui: &mut Ui, rect: Rect, cx: &Cx) -> bool {
    let (text, progress) = match &cx.data.work {
        Work::Idle => return false,
        Work::Reading => (cx.t("programs.reading").to_owned(), Progress::default()),
        Work::Checking => (cx.t("packages.checking").to_owned(), Progress::default()),
        Work::Changing(removing, progress) => {
            let text = cx.t(if *removing {
                "programs.removing"
            } else {
                "packages.changing"
            });
            (format!("{text} {}", progress.line), progress.clone())
        }
    };
    ui.text(rect.x, rect.y, rect.width, &text);
    if matches!(cx.data.work, Work::Changing(..)) {
        let frame =
            Element::space(0.0, 0.0).style(Style::fill(color::WHITE).border(1.0, color::FIELD_BORDER));
        let bar = Rect::new(rect.x, rect.y + 17.0, rect.width, 12.0);
        ui.add("", bar, Kind::Element(frame));
        let done = ((bar.width - 4.0) * progress.part).floor();
        ui.fill(
            Rect::new(bar.x + 2.0, bar.y + 2.0, done, bar.height - 4.0),
            color::PROGRESS,
        );
    }
    true
}

impl View for Programs {
    fn title(&self, texts: &Texts) -> String {
        texts.get("applets.programs").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (600, 470)
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Programs, Need::Inventory]
    }

    fn applet(&self) -> Option<Applet> {
        Some(Applet::Programs)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let y = height - 35.0;
        let close = |ui: &mut Ui| ui.button("cancel", width - 89.0, y, 75.0, cx.t("dialog.close"));
        if cx.data.programs.ready().is_none() {
            ui.text(15.0, 44.0, 300.0, cx.t("programs.reading"));
            close(ui);
            return;
        }
        ui.text(15.0, 44.0, 56.0, cx.t("programs.find"));
        ui.field("find", 73.0, 41.0, width - 88.0, &self.find, false);
        let items = self.items(&self.find, cx.data);
        let inventory = cx.data.inventory.ready();
        let mut rows = Vec::new();
        for item in &items {
            let (icon, name) = match item {
                Item::Program(program) => (program.icon.as_str(), &program.name),
                Item::Package(package) => ("package-x-generic", &package.name),
            };
            let package = package(item, cx.data);
            let version = package.map_or_else(String::new, |package| package.installed.clone());
            let size = size_text(package.map_or(0, |package| package.size), cx.texts.spanish);
            rows.push(Row {
                icon: ui
                    .icons
                    .find(&[icon, "application-x-executable"], None, 16, ui.scale),
                check: Some(self.marked.contains(&item.key())),
                cells: vec![name.clone(), version, size],
                ..Row::default()
            });
        }
        let empty = rows.is_empty();
        let list = List {
            columns: vec![
                (cx.t("programs.list").to_owned(), 330.0),
                (cx.t("packages.version").to_owned(), 130.0),
                (cx.t("programs.size").to_owned(), 100.0),
            ],
            sortable: true,
            sort: self.sort,
            rows: rows.into(),
            selected: items.iter().position(|item| Some(item.key()) == self.selected),
            ..List::default()
        };
        let area = Rect::new(15.0, 72.0, width - 30.0, height - 164.0);
        ui.list("installed", area, list);
        if empty {
            let text = label(cx.t("programs.nothing"), color::DISABLED);
            ui.label(Rect::new(area.x + 8.0, area.y + 26.0, 330.0, 15.0), text);
        }
        ui.enable(inventory.is_some());
        let text = cx.t("programs.everything");
        ui.check("everything", 15.0, height - 84.0, text, self.everything);
        ui.enable(true);
        let note = Rect::new(15.0, height - 65.0, width - 30.0, 30.0);
        if !working(ui, note, cx) {
            let text = match &self.selected {
                Some(Key::Program(id)) => {
                    let list = cx.data.programs.ready().map_or(&[][..], |found| &found.list);
                    let found = list.iter().find(|program| program.id == *id);
                    found.map(|program| program.comment.as_str())
                }
                Some(Key::Package(name)) => inventory
                    .and_then(|inventory| inventory.package(name))
                    .map(|package| package.summary.as_str()),
                None => None,
            };
            ui.text(note.x, note.y, note.width, text.unwrap_or_default());
        }
        ui.button("add", 15.0, y, 140.0, cx.t("programs.add"));
        ui.enable(self.program().is_some());
        ui.button("open", 161.0, y, 75.0, cx.t("programs.open"));
        ui.enable(!self.marked.is_empty() && cx.data.work == Work::Idle);
        let text = cx.texts.with("programs.remove", &self.marked.len().to_string());
        ui.button("remove", width - 325.0, y, 230.0, &text);
        ui.enable(true);
        close(ui);
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let key = |view: &Self, row: usize| view.items(&view.find, cx.data).get(row).map(Item::key);
        match (id.0, value) {
            ("find", Value::Text(text)) => {
                self.find = text;
                // Lo elegido tiene que estar a la vista. Lo marcado sigue, para juntar varios buscando.
                let items = self.items(&self.find, cx.data);
                if !items.iter().any(|item| Some(item.key()) == self.selected) {
                    self.selected = None;
                }
                cx.act(Action::Reveal("installed".into(), 0));
            }
            ("installed", Value::Pick(row)) => self.selected = key(self, row),
            ("installed", Value::Toggle(row)) => {
                if let Some(key) = key(self, row) {
                    self.toggle(key);
                }
            }
            ("installed", Value::Open(row)) => match key(self, row) {
                Some(Key::Program(id)) => cx.act(Action::Launch(id)),
                Some(key) => self.toggle(key),
                None => {}
            },
            ("installed", Value::Sort(column)) => {
                self.sort = order::clicked(self.sort, column, &[2]);
                cx.act(Action::Reveal("installed".into(), 0));
            }
            ("everything", Value::On(on)) => {
                self.everything = on;
                if !on {
                    // Lo que deja de verse no se puede quitar sin querer.
                    self.marked.retain(|key| matches!(key, Key::Program(_)));
                }
            }
            ("open", _) => {
                if let Some(id) = self.program() {
                    cx.act(Action::Launch(id.clone()));
                }
            }
            ("remove", _) => {
                let (mut programs, mut packages) = (Vec::new(), Vec::new());
                for key in &self.marked {
                    match key {
                        Key::Program(id) => programs.push(id.clone()),
                        Key::Package(name) => packages.push(name.clone()),
                    }
                }
                cx.act(Action::Ask(Request::PlanRemoval(programs, packages)));
            }
            ("add", _) => cx.act(Action::Open(Applet::Packages)),
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        if cx.data.programs.ready().is_none() {
            return;
        }
        // El campo aparece recién con la lista.
        if !self.focused {
            self.focused = true;
            cx.act(Action::Focus("find".into()));
        }
        // Lo que ya se quitó.
        let there: BTreeSet<Key> = self.items("", cx.data).iter().map(Item::key).collect();
        self.marked.retain(|key| there.contains(key));
        self.selected = self.selected.take().filter(|key| there.contains(key));
    }
}

/// Por qué no se hizo un cambio de paquetes, en palabras.
pub fn explain(problem: &Problem, texts: &Texts) -> String {
    match problem {
        Problem::NotAPackage(name, file) => {
            format!(
                "{name}: {}",
                texts.with("programs.not_a_package", &file.to_string_lossy())
            )
        }
        Problem::Needed(packages) => texts.with("programs.needed", &packages.join(", ")),
        Problem::Desktop => texts.get("programs.desktop").to_owned(),
        Problem::NoPassword => texts.get("programs.no_password").to_owned(),
        Problem::Denied => texts.get("programs.denied").to_owned(),
        Problem::Failed(reason) => texts.with("programs.failed", reason),
    }
}

/// Pregunta antes de cambiar paquetes, con todo lo que va a pasar.
pub struct ConfirmChange {
    plan: Plan,
}

impl ConfirmChange {
    pub fn new(plan: Plan) -> Self {
        Self { plan }
    }

    fn removes(&self) -> bool {
        !self.plan.remove.is_empty()
    }

    /// Qué pasa con cada cosa. Lo que ya dice la pregunta no se repite.
    fn rows(&self, texts: &Texts) -> Vec<Row> {
        let plan = &self.plan;
        let steps = |steps: &[Step]| -> Vec<String> {
            let text = |step: &Step| match (step.old.as_str(), step.new.as_str()) {
                ("", new) => format!("{} {new}", step.name),
                (old, new) => format!("{} {old} → {new}", step.name),
            };
            steps.iter().map(text).collect()
        };
        let chosen = if plan.chosen.len() > 1 {
            plan.chosen.clone()
        } else {
            Vec::new()
        };
        let gone = plan.gone.iter().map(|name| short(name).to_owned()).collect();
        let parts = [
            ("packages.to_remove", chosen),
            ("packages.to_install", steps(&plan.install)),
            ("packages.to_upgrade", steps(&plan.upgrade)),
            ("packages.needed", steps(&plan.needed)),
            ("programs.also", gone),
        ];
        let mut rows = Vec::new();
        for (title, names) in parts.into_iter().filter(|(_, names)| !names.is_empty()) {
            rows.push(Row {
                bold: true,
                ..Row::new(texts.get(title))
            });
            rows.extend(names.into_iter().map(|name| Row::new(format!("    {name}"))));
        }
        rows
    }
}

impl View for ConfirmChange {
    fn title(&self, texts: &Texts) -> String {
        let name = if self.removes() {
            "programs.remove_title"
        } else {
            "packages.confirm"
        };
        texts.get(name).to_owned()
    }

    fn size(&self) -> (u32, u32) {
        let short = self.plan.chosen.len() == 1 && self.plan.gone.is_empty();
        if short { (400, 130) } else { (460, 340) }
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let removes = self.removes();
        let icon = if removes {
            "dialog-warning"
        } else {
            "system-software-install"
        };
        let icon = ui.icons.find(&[icon, "dialog-information"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        let question = match self.plan.chosen.as_slice() {
            [] if self.plan.vague => cx.t("packages.vague").to_owned(),
            [] => cx.t("packages.ask").to_owned(),
            [name] => cx.texts.with("programs.ask", name),
            names => cx.texts.with("programs.ask_many", &names.len().to_string()),
        };
        ui.paragraph(62.0, 42.0, width - 80.0, 2, &question);
        let rows = self.rows(cx.texts);
        if !rows.is_empty() {
            let list = List {
                rows: rows.into(),
                ..List::default()
            };
            let area = Rect::new(62.0, 76.0, width - 78.0, height - 124.0);
            ui.list("changes", area, list);
        }
        let (y, middle) = (height - 35.0, width / 2.0);
        let yes = cx.t(if removes { "programs.yes" } else { "dialog.ok" });
        ui.button("yes", middle - 95.0, y, 90.0, yes);
        // No cambiar nada es lo seguro: es lo que hace Intro.
        ui.default_button("cancel", middle + 5.0, y, 90.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        match id.0 {
            "yes" => cx.act(Action::Ask(Request::Change(Box::new(self.plan.clone())))),
            "cancel" => {}
            _ => return,
        }
        cx.act(Action::Close);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use smithay_client_toolkit::seat::keyboard::Keysym;

    use super::*;
    use crate::{
        catalog::Inventory,
        data::{Found, Programs},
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
        let package = |name: &str, library| Package {
            name: name.to_owned(),
            installed: format!("{name}-1"),
            library,
            ..Package::default()
        };
        let inventory = Inventory {
            list: vec![
                package("camara", false),
                package("htop", false),
                package("libz", true),
            ],
            owners: [("Cámara.desktop".to_owned(), "camara".to_owned())].into(),
        };
        let data = Data {
            programs: programs(&["Archivos", "Cámara", "Navegador"]),
            inventory: Found::Ready(Arc::new(inventory)),
            ..Data::default()
        };
        Stage::applet(Applet::Programs, data, Texts::new(false))
    }

    /// Los programas y los paquetes que se pidió quitar.
    fn planned(stage: &Stage) -> Option<(Vec<&str>, Vec<&str>)> {
        stage.actions.iter().rev().find_map(|action| match action {
            Action::Ask(Request::PlanRemoval(ids, packages)) => Some((
                ids.iter().map(String::as_str).collect(),
                packages.iter().map(String::as_str).collect(),
            )),
            _ => None,
        })
    }

    fn rows(stage: &Stage) -> Vec<String> {
        let list = stage.list("installed");
        list.rows
            .iter()
            .map(|row| row.cells.join(" ").trim().to_owned())
            .collect()
    }

    #[test]
    fn several_found_by_typing_are_removed_together() {
        let mut stage = stage();
        assert!(!stage.is_enabled("remove"));
        // Se escribe sin tocar nada antes, y sin la tilde.
        stage.typed("cama");
        assert_eq!(rows(&stage), ["Cámara camara-1"]);
        stage.tab_to("installed");
        stage.key(Keysym::Down);
        stage.key(Keysym::space);
        stage.tab_to("find");
        for _ in 0..4 {
            stage.key(Keysym::BackSpace);
        }
        stage.typed("nave");
        // Lo elegido deja de estarlo cuando no se ve. Lo marcado, no.
        assert!(stage.is_enabled("remove") && !stage.is_enabled("open"));
        stage.tab_to("installed");
        stage.key(Keysym::Down);
        stage.key(Keysym::space);
        stage.click_on("remove");
        assert_eq!(
            planned(&stage),
            Some((vec!["Cámara.desktop", "Navegador.desktop"], vec![]))
        );
        assert_eq!(stage.unreachable(), []);
    }

    #[test]
    fn packages_without_a_program_are_shown_on_request() {
        let mut stage = stage();
        stage.click_on("everything");
        // Ni los que ya están por su programa, ni las bibliotecas.
        assert_eq!(
            rows(&stage),
            ["Archivos", "Cámara camara-1", "Navegador", "htop htop-1"]
        );
        stage.tab_to("installed");
        stage.key(Keysym::End);
        stage.key(Keysym::space);
        stage.click_on("remove");
        assert_eq!(planned(&stage), Some((vec![], vec!["htop"])));
        stage.click_on("everything");
        assert!(!stage.is_enabled("remove"));
    }

    #[test]
    fn what_was_removed_is_no_longer_marked() {
        let mut stage = stage();
        stage.tab_to("installed");
        stage.key(Keysym::Down);
        stage.key(Keysym::space);
        assert!(stage.is_enabled("remove") && stage.is_enabled("open"));
        stage.data.work = Work::Changing(true, Progress::default());
        stage.refresh();
        assert!(!stage.is_enabled("remove"));
        stage.data.work = Work::Idle;
        stage.data.programs = programs(&["Cámara", "Navegador"]);
        stage.refresh();
        assert!(!stage.is_enabled("remove") && !stage.is_enabled("open"));
    }

    #[test]
    fn a_column_title_sorts_the_list() {
        let mut stage = stage();
        let title = |stage: &mut Stage, x: f32| {
            let list = stage.rect("installed");
            stage.click(list.x + x, list.y + 8.0);
        };
        title(&mut stage, 20.0);
        assert_eq!(rows(&stage), ["Archivos", "Cámara camara-1", "Navegador"]);
        title(&mut stage, 20.0);
        assert_eq!(rows(&stage), ["Navegador", "Cámara camara-1", "Archivos"]);
        // Por versión: las que no se conocen quedan al final.
        title(&mut stage, 340.0);
        assert_eq!(rows(&stage)[0], "Cámara camara-1");
        assert_eq!(stage.list("installed").sort, Some((1, true)));
    }

    #[test]
    fn sizes_are_written_in_the_unit_that_fits() {
        assert_eq!(size_text(0, true), "");
        assert_eq!(size_text(300_000, true), "293 KB");
        assert_eq!(size_text(13_107_200, true), "12,5 MB");
        assert_eq!(size_text(2_147_483_648, false), "2.0 GB");
    }

    #[test]
    fn a_change_has_to_be_confirmed() {
        let plan = Plan {
            chosen: vec!["Cámara".into()],
            remove: vec!["camara".into()],
            gone: vec!["camara-datos:amd64".into()],
            ..Plan::new(Manager::Apt)
        };
        let dialog = || Box::new(ConfirmChange::new(plan.clone()));
        let changed = |stage: &Stage| {
            let mut actions = stage.actions.iter();
            actions.any(|action| matches!(action, Action::Ask(Request::Change(asked)) if **asked == plan))
        };
        let mut stage = Stage::new(dialog(), Data::default(), Texts::new(false));
        let rows: Vec<_> = stage
            .list("changes")
            .rows
            .iter()
            .map(|row| row.cells[0].trim())
            .collect();
        assert_eq!(rows, ["These packages will be removed too:", "camara-datos"]);
        stage.key(Keysym::Return);
        assert!(!changed(&stage));
        let mut stage = Stage::new(dialog(), Data::default(), Texts::new(false));
        stage.click_on("yes");
        assert!(changed(&stage));
    }
}
