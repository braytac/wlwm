//! Lo que hay en los repositorios de la distribución: buscar, instalar y actualizar.

use std::{
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use jiff::{Timestamp, tz::TimeZone};
use wlwm_ui::Rect;
use wlwm_xdg::locale::plain;

use crate::{
    applets::{
        Applet,
        programs::{explain, working},
    },
    art::color,
    catalog::{Catalog, Package},
    control::{Id, List, Row, Ui, Value, label},
    data::{Found, Need, Refresh, Work},
    i18n::Texts,
    order::{self, Sort},
    packages::Manager,
    view::{Action, Cx, View},
    worker::Request,
};

/// Al abrir, una lista más vieja se trae de nuevo.
const OLD: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Show {
    #[default]
    All,
    Missing,
    Installed,
    Upgradable,
}

impl Show {
    const ALL: [Self; 4] = [Self::All, Self::Missing, Self::Installed, Self::Upgradable];

    fn text(self) -> &'static str {
        match self {
            Self::All => "packages.all",
            Self::Missing => "packages.missing",
            Self::Installed => "packages.installed",
            Self::Upgradable => "packages.upgradable",
        }
    }

    fn has(self, package: &Package) -> bool {
        match self {
            Self::All => true,
            Self::Missing => !package.is_installed(),
            Self::Installed => package.is_installed(),
            Self::Upgradable => package.is_upgradable(),
        }
    }
}

/// Lo que se ve, ya armado: son decenas de miles de paquetes, y la ventana se dibuja seguido.
struct Shown {
    catalog: Arc<Catalog>,
    /// Cuántos hay de cada clase.
    counts: [usize; 4],
    /// Su lugar en la lista completa.
    places: Vec<usize>,
    rows: Rc<[Row]>,
}

pub struct Packages {
    find: String,
    show: Show,
    /// Sin bibliotecas ni paquetes de desarrollo.
    only_programs: bool,
    selected: Option<String>,
    marked: BTreeSet<String>,
    shown: Option<Shown>,
    /// Ya se puso el cursor en la búsqueda.
    focused: bool,
    /// Ya se miró si la lista era vieja.
    looked: bool,
    /// Sin elegir, primero lo que más se parece a lo buscado.
    sort: Sort,
}

impl Default for Packages {
    fn default() -> Self {
        Self {
            find: String::new(),
            show: Show::default(),
            only_programs: true,
            selected: None,
            marked: BTreeSet::new(),
            shown: None,
            focused: false,
            looked: false,
            sort: None,
        }
    }
}

/// Se puede instalar o actualizar.
fn is_offered(package: &Package) -> bool {
    !package.available.is_empty()
}

/// Qué tan cerca está de lo que se busca: primero el nombre.
fn closeness(package: &Package, find: &str) -> Option<u8> {
    let name = plain(&package.name);
    match name.find(find) {
        Some(0) if name.len() == find.len() => Some(0),
        Some(0) => Some(1),
        Some(_) => Some(2),
        None => plain(&package.summary).contains(find).then_some(3),
    }
}

fn since(moment: SystemTime, texts: &Texts) -> Option<String> {
    let zone = TimeZone::system();
    let moment = Timestamp::try_from(moment).ok()?.to_zoned_datetime(zone.clone());
    let text = if moment.date() == Timestamp::now().to_zoned_datetime(zone).date() {
        texts.with("packages.today", &moment.strftime("%H:%M").to_string())
    } else {
        moment.strftime("%Y-%m-%d %H:%M").to_string()
    };
    Some(texts.with("packages.since", &text))
}

impl Packages {
    fn arrange(&self, catalog: &Arc<Catalog>, texts: &Texts) -> Shown {
        let find = plain(self.find.trim());
        let mut counts = [0; 4];
        let mut found: Vec<(u8, usize)> = Vec::new();
        for (place, package) in catalog.list.iter().enumerate() {
            // Lo que se puede actualizar se ve siempre.
            if self.only_programs && package.library && !package.is_upgradable() {
                continue;
            }
            for (count, show) in counts.iter_mut().zip(Show::ALL) {
                *count += usize::from(show.has(package));
            }
            if self.show.has(package)
                && let Some(closeness) = if find.is_empty() {
                    Some(0)
                } else {
                    closeness(package, &find)
                }
            {
                found.push((closeness, place));
            }
        }
        found.sort_unstable();
        if let Some((column, ascending)) = self.sort {
            found.sort_by(|(_, a), (_, b)| {
                let value = |place: usize| {
                    let package = &catalog.list[place];
                    match column {
                        0 => &package.name,
                        1 => &package.installed,
                        _ => &package.available,
                    }
                };
                order::texts(value(*a), value(*b), ascending)
            });
        }
        let places: Vec<usize> = found.into_iter().map(|(_, place)| place).collect();
        let row = |place: &usize| {
            let package = &catalog.list[*place];
            let installed = if package.is_installed() {
                &package.installed
            } else {
                texts.get("packages.not_installed")
            };
            let newer = if is_offered(package) {
                &package.available
            } else {
                texts.get("packages.current")
            };
            Row {
                check: Some(self.marked.contains(&package.name)),
                locked: !is_offered(package),
                cells: vec![package.name.clone(), installed.to_owned(), newer.to_owned()],
                bold: true,
                note: package.summary.clone(),
                fresh: package.is_upgradable(),
                ..Row::default()
            }
        };
        Shown {
            catalog: catalog.clone(),
            counts,
            rows: places.iter().map(row).collect(),
            places,
        }
    }

    fn package(&self, row: usize) -> Option<&Package> {
        let shown = self.shown.as_ref()?;
        shown.catalog.list.get(*shown.places.get(row)?)
    }

    fn toggle(&mut self, row: usize) {
        let Some(package) = self.package(row).filter(|package| is_offered(package)) else {
            return;
        };
        let on = !self.marked.contains(&package.name);
        let mut names = vec![package.name.clone()];
        if let Some(shown) = &self.shown
            && shown.catalog.manager == Manager::Pacman
            && package.is_upgradable()
        {
            // Arch no admite actualizar de a uno.
            let all = shown.catalog.list.iter();
            names = all
                .filter(|package| package.is_upgradable())
                .map(|package| package.name.clone())
                .collect();
        }
        for name in names {
            if on {
                self.marked.insert(name);
            } else {
                self.marked.remove(&name);
            }
        }
        self.shown = None;
    }

    /// Lo marcado: para instalar y para actualizar.
    fn asked(&self, catalog: &Catalog) -> (Vec<String>, Vec<String>) {
        let marked = catalog
            .list
            .iter()
            .filter(|package| self.marked.contains(&package.name));
        let (upgrade, install): (Vec<&Package>, Vec<&Package>) =
            marked.partition(|package| package.is_installed());
        let names = |list: Vec<&Package>| list.iter().map(|package| package.name.clone()).collect();
        (names(install), names(upgrade))
    }

    fn status(&self, catalog: &Catalog, (install, upgrade): (usize, usize), cx: &Cx) -> String {
        let marked = if install + upgrade == 0 {
            cx.t("packages.none_marked").to_owned()
        } else {
            let text = cx.texts.with("packages.marked", &install.to_string());
            text.replacen("{}", &upgrade.to_string(), 1)
        };
        let list = match &cx.data.refresh {
            Refresh::Running => cx.t("packages.refreshing").to_owned(),
            Refresh::Failed(problem) => cx
                .texts
                .with("packages.not_refreshed", &explain(problem, cx.texts)),
            Refresh::Idle => catalog
                .refreshed
                .and_then(|moment| since(moment, cx.texts))
                .unwrap_or_default(),
        };
        format!("{marked} {list}")
    }
}

impl View for Packages {
    fn title(&self, texts: &Texts) -> String {
        texts.get("applets.packages").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (680, 540)
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Catalog, Need::Programs]
    }

    fn applet(&self) -> Option<Applet> {
        Some(Applet::Packages)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let bottom = height - 35.0;
        let close = |ui: &mut Ui| ui.button("cancel", width - 89.0, bottom, 75.0, cx.t("dialog.close"));
        let Some(catalog) = cx.data.catalog.ready() else {
            let missing = cx.data.catalog == Found::Missing;
            let text = if missing {
                "packages.unsupported"
            } else {
                "packages.reading"
            };
            ui.paragraph(15.0, 44.0, width - 30.0, 3, cx.t(text));
            let store = cx
                .data
                .programs
                .ready()
                .is_some_and(|found| found.store.is_some());
            if missing && store {
                ui.button("store", 15.0, 96.0, 180.0, cx.t("panel.store"));
            }
            close(ui);
            return;
        };
        if !self
            .shown
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(&shown.catalog, catalog))
        {
            self.shown = Some(self.arrange(catalog, cx.texts));
        }
        let (rows, counts) = match &self.shown {
            Some(shown) => (shown.rows.clone(), shown.counts),
            None => return,
        };

        let right = width - 205.0;
        ui.text(15.0, 38.0, right - 30.0, cx.t("packages.find"));
        ui.field("find", 15.0, 54.0, right - 27.0, &self.find, false);
        ui.text(right, 38.0, 190.0, cx.t("packages.show"));
        let kinds = Show::ALL.iter().zip(counts);
        let kinds = kinds.map(|(show, count)| format!("{} ({count})", cx.t(show.text())));
        let chosen = Show::ALL.iter().position(|show| *show == self.show);
        ui.combo("show", right, 54.0, 190.0, kinds.collect(), chosen);

        let empty = rows.is_empty();
        let selected = self.shown.as_ref().and_then(|shown| {
            let name = self.selected.as_ref()?;
            shown
                .places
                .iter()
                .position(|place| catalog.list[*place].name == *name)
        });
        let list = List {
            columns: vec![
                (cx.t("packages.program").to_owned(), 331.0),
                (cx.t("packages.old").to_owned(), 150.0),
                (cx.t("packages.new").to_owned(), 150.0),
            ],
            rows,
            selected,
            tall: true,
            sortable: true,
            sort: self.sort,
        };
        let area = Rect::new(15.0, 84.0, width - 30.0, height - 192.0);
        ui.list("packages", area, list);
        if empty {
            let text = label(cx.t("programs.nothing"), color::DISABLED);
            ui.label(Rect::new(area.x + 8.0, area.y + 26.0, 330.0, 15.0), text);
        }

        let y = height - 101.0;
        ui.check(
            "only_programs",
            15.0,
            y,
            cx.t("packages.only_programs"),
            self.only_programs,
        );
        let (install, upgrade) = self.asked(catalog);
        let note = Rect::new(15.0, height - 81.0, width - 30.0, 30.0);
        if !working(ui, note, cx) {
            let mut text = self.status(catalog, (install.len(), upgrade.len()), cx);
            // Un error puede ocupar los dos renglones.
            let failed = matches!(cx.data.refresh, Refresh::Failed(_));
            if catalog.manager == Manager::Pacman && !failed {
                text = text + "\n" + cx.t("packages.together");
            }
            ui.paragraph(note.x, note.y, note.width, 2, &text);
        }

        let idle = cx.data.work == Work::Idle && cx.data.refresh != Refresh::Running;
        ui.enable(idle);
        ui.button("refresh", 15.0, bottom, 110.0, cx.t("packages.refresh"));
        ui.enable(catalog.list.iter().any(Package::is_upgradable));
        ui.button("mark", 131.0, bottom, 150.0, cx.t("packages.mark"));
        ui.enable(idle && !self.marked.is_empty());
        let go = match (install.is_empty(), upgrade.is_empty()) {
            (true, true) => "packages.go",
            (false, true) => "packages.install",
            (true, false) => "packages.upgrade",
            (false, false) => "packages.both",
        };
        ui.button("go", width - 255.0, bottom, 160.0, cx.t(go));
        ui.enable(true);
        close(ui);
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("find", Value::Text(text)) => {
                self.find = text;
                self.shown = None;
                cx.act(Action::Reveal("packages".into(), 0));
            }
            ("show", Value::Pick(index)) => {
                self.show = Show::ALL[index.min(3)];
                self.shown = None;
                cx.act(Action::Reveal("packages".into(), 0));
            }
            ("only_programs", Value::On(on)) => {
                self.only_programs = on;
                self.shown = None;
            }
            ("packages", Value::Sort(column)) => {
                self.sort = order::clicked(self.sort, column, &[]);
                self.shown = None;
                cx.act(Action::Reveal("packages".into(), 0));
            }
            ("packages", Value::Pick(row)) => {
                self.selected = self.package(row).map(|package| package.name.clone());
            }
            ("packages", Value::Toggle(row) | Value::Open(row)) => self.toggle(row),
            ("mark", _) => {
                if let Some(catalog) = cx.data.catalog.ready() {
                    let newer = catalog.list.iter().filter(|package| package.is_upgradable());
                    self.marked.extend(newer.map(|package| package.name.clone()));
                }
                self.show = Show::Upgradable;
                self.shown = None;
                cx.act(Action::Reveal("packages".into(), 0));
            }
            ("refresh", _) => {
                if let Some(catalog) = cx.data.catalog.ready() {
                    cx.act(Action::Ask(Request::Refresh(catalog.manager)));
                }
            }
            ("go", _) => {
                if let Some(catalog) = cx.data.catalog.ready() {
                    let (install, upgrade) = self.asked(catalog);
                    cx.act(Action::Ask(Request::PlanChange(
                        catalog.manager,
                        install,
                        upgrade,
                    )));
                }
            }
            ("store", _) => {
                if let Some(id) = cx.data.programs.ready().and_then(|found| found.store.clone()) {
                    cx.act(Action::Launch(id));
                }
            }
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        let Some(catalog) = cx.data.catalog.ready() else {
            return;
        };
        // El campo aparece recién con la lista.
        if !self.focused {
            self.focused = true;
            cx.act(Action::Focus("find".into()));
        }
        if !self.looked {
            self.looked = true;
            let fresh = |moment: SystemTime| moment.elapsed().is_ok_and(|age| age < OLD);
            if !catalog.refreshed.is_some_and(fresh) {
                cx.act(Action::Ask(Request::Refresh(catalog.manager)));
            }
        }
        let known = self
            .shown
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(&shown.catalog, catalog));
        if !known && !self.marked.is_empty() {
            // Lo que ya se instaló o se actualizó.
            let offered = catalog.list.iter().filter(|package| is_offered(package));
            let offered: BTreeSet<&String> = offered.map(|package| &package.name).collect();
            self.marked.retain(|name| offered.contains(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use smithay_client_toolkit::seat::keyboard::Keysym;

    use super::*;
    use crate::{data::Data, stage::Stage};

    fn package(name: &str, summary: &str, installed: &str, available: &str) -> Package {
        let [name, summary, installed, available] = [name, summary, installed, available].map(String::from);
        Package {
            library: name.starts_with("lib"),
            name,
            summary,
            installed,
            available,
            size: 0,
        }
    }

    fn data(manager: Manager, refreshed: Option<SystemTime>) -> Data {
        let list = vec![
            package("editor", "Escribe música", "", "1"),
            package("gimp", "Editor de imágenes", "1", "2"),
            package("libgimp", "Biblioteca", "", "2"),
            package("libvieja", "Biblioteca", "1", "2"),
            package("vim", "Otro editor", "9", ""),
        ];
        let catalog = Catalog {
            manager,
            list,
            refreshed,
        };
        Data {
            catalog: Found::Ready(Arc::new(catalog)),
            ..Data::default()
        }
    }

    fn stage(manager: Manager) -> Stage {
        let data = data(manager, Some(SystemTime::now()));
        Stage::applet(Applet::Packages, data, Texts::new(false))
    }

    /// Lo último que se pidió instalar y actualizar.
    fn asked(stage: &Stage) -> Option<(Vec<&str>, Vec<&str>)> {
        stage.actions.iter().rev().find_map(|action| match action {
            Action::Ask(Request::PlanChange(_, install, upgrade)) => Some((
                install.iter().map(String::as_str).collect(),
                upgrade.iter().map(String::as_str).collect(),
            )),
            _ => None,
        })
    }

    fn rows(stage: &Stage) -> Vec<&str> {
        let list = stage.list("packages");
        list.rows.iter().map(|row| row.cells[0].as_str()).collect()
    }

    #[test]
    fn the_search_looks_at_names_first_and_hides_libraries() {
        let mut stage = stage(Manager::Apt);
        // Una biblioteca con una versión nueva se ve igual.
        assert_eq!(rows(&stage), ["editor", "gimp", "libvieja", "vim"]);
        stage.typed("editor");
        assert_eq!(rows(&stage), ["editor", "gimp", "vim"]);
        stage.click_on("only_programs");
        stage.tab_to("find");
        for _ in 0..6 {
            stage.key(Keysym::BackSpace);
        }
        // Sin la tilde, y en la descripción.
        stage.typed("imagen");
        assert_eq!(rows(&stage), ["gimp"]);
        assert_eq!(stage.unreachable(), []);
    }

    #[test]
    fn what_is_marked_is_installed_or_updated() {
        let mut stage = stage(Manager::Apt);
        assert!(!stage.is_enabled("go"));
        stage.tab_to("packages");
        stage.key(Keysym::Down);
        stage.key(Keysym::space);
        stage.key(Keysym::Down);
        stage.key(Keysym::space);
        // Lo que está al día no se marca.
        stage.key(Keysym::End);
        stage.key(Keysym::space);
        stage.click_on("go");
        assert_eq!(asked(&stage), Some((vec!["editor"], vec!["gimp"])));
        // Mientras se trabaja no se pide otra cosa, y lo que ya se hizo se desmarca.
        stage.data.work = Work::Checking;
        stage.refresh();
        assert!(!stage.is_enabled("go") && !stage.is_enabled("refresh"));
        stage.data.work = Work::Idle;
        let Some(catalog) = stage.data.catalog.ready() else {
            panic!()
        };
        let mut catalog = Catalog::clone(catalog);
        catalog.list[0].installed = std::mem::take(&mut catalog.list[0].available);
        stage.data.catalog = Found::Ready(Arc::new(catalog));
        stage.refresh();
        stage.click_on("go");
        assert_eq!(asked(&stage), Some((vec![], vec!["gimp"])));
    }

    #[test]
    fn arch_updates_everything_at_once() {
        for (manager, expected) in [
            (Manager::Dnf, vec!["gimp"]),
            (Manager::Pacman, vec!["gimp", "libvieja"]),
        ] {
            let mut stage = stage(manager);
            stage.typed("gimp");
            stage.tab_to("packages");
            stage.key(Keysym::Down);
            stage.key(Keysym::space);
            stage.click_on("go");
            assert_eq!(asked(&stage), Some((vec![], expected)));
        }
    }

    #[test]
    fn an_old_list_is_refreshed_once() {
        let hours = |hours| SystemTime::now().checked_sub(hours * OLD);
        for (refreshed, expected) in [(hours(0), 0), (hours(2), 1), (None, 1)] {
            let data = data(Manager::Apt, refreshed);
            let mut stage = Stage::applet(Applet::Packages, data, Texts::new(false));
            stage.refresh();
            stage.data.refresh = Refresh::Failed(crate::packages::Problem::Denied);
            stage.refresh();
            let refreshes = |action: &&Action| matches!(action, Action::Ask(Request::Refresh(_)));
            assert_eq!(stage.actions.iter().filter(refreshes).count(), expected);
        }
    }
}
