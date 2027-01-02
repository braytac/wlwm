//! Gestor de servicios: las unidades de systemd del equipo y las del usuario.

use std::time::Duration;

use wlwm_ui::{Color, Rect};
use wlwm_xdg::locale::plain;

use crate::{
    applets::{
        Applet,
        programs::size_text,
        unit_dialogs::{Instance, Log, Question},
        unit_editor::Editor,
    },
    art::color,
    control::{Id, List, Row, Ui, Value, label},
    data::{Data, Found, Need},
    dialogs::tabs,
    i18n::Texts,
    order::{self, Sort},
    unit_items::{Scope, UnitKind},
    units::{Order, Request, Unit},
    view::{Action, Answer, Cx, View},
};

/// Lo que se espera para mirar de nuevo después de un cambio: un programa que falla enseguida primero
/// figura en marcha.
const SETTLE: Duration = Duration::from_secs(2);
/// Parar una de estas puede cerrar la sesión o dejar al equipo sin lo básico.
const VITAL: [&str; 14] = [
    "dbus",
    "systemd-logind.",
    "systemd-udevd.",
    "user@",
    "user-",
    "session-",
    "init.scope",
    "-.",
    "display-manager.",
    "greetd.",
    "lightdm.",
    "gdm",
    "sddm.",
    "graphical.target",
];

/// Cuáles se ven, por cómo están.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Any,
    Active,
    Inactive,
    Failed,
    Enabled,
    Masked,
}

impl Status {
    const ALL: [Self; 6] = [
        Self::Any,
        Self::Active,
        Self::Inactive,
        Self::Failed,
        Self::Enabled,
        Self::Masked,
    ];

    fn text(self) -> &'static str {
        match self {
            Self::Any => "units.any_state",
            Self::Active => "units.only_active",
            Self::Inactive => "units.only_inactive",
            Self::Failed => "units.only_failed",
            Self::Enabled => "units.only_enabled",
            Self::Masked => "units.only_masked",
        }
    }

    fn matches(self, unit: &Unit) -> bool {
        match self {
            Self::Any => true,
            Self::Active => unit.is_active(),
            Self::Inactive => !unit.is_active() && unit.active != "failed",
            Self::Failed => unit.active == "failed",
            Self::Enabled => unit.is_enabled() == Some(true),
            Self::Masked => unit.is_masked(),
        }
    }
}

pub struct Services {
    scope: Scope,
    find: String,
    kind: Option<UnitKind>,
    status: Status,
    /// La elegida en cada pestaña.
    selected: [Option<String>; 2],
    sort: Sort,
    /// Hubo un cambio: falta volver a mirar.
    settling: bool,
    was_busy: bool,
    /// Una que se acaba de guardar: falta mostrarla en la lista.
    saved: Option<String>,
}

/// Cómo está una unidad, en palabras.
fn state_text(unit: &Unit) -> &'static str {
    match (unit.active.as_str(), unit.sub.as_str()) {
        ("active", "running") => "units.running",
        ("active", "exited") => "units.exited",
        ("active", "waiting" | "elapsed") => "units.waiting",
        ("active", "listening") => "units.listening",
        ("active", "mounted") => "units.mounted",
        ("active", "plugged") => "units.plugged",
        ("active" | "reloading" | "refreshing", _) => "units.active",
        ("activating", "auto-restart" | "auto-restart-queued") => "units.retrying",
        ("activating", _) => "units.activating",
        ("deactivating", _) => "units.deactivating",
        ("failed", _) => "units.failed",
        _ if unit.is_template() => "units.template",
        _ => "units.stopped",
    }
}

fn lamp(unit: &Unit) -> Color {
    match unit.active.as_str() {
        "active" => color::LAMP_ON,
        "failed" => color::LAMP_FAILED,
        "activating" | "deactivating" | "reloading" | "refreshing" => color::LAMP_CHANGING,
        _ => color::LAMP_OFF,
    }
}

/// Si se inicia sola, en palabras. Vacío en las que no tienen un archivo.
fn file_state_text(unit: &Unit) -> Option<&'static str> {
    Some(match unit.file_state.as_str() {
        _ if unit.is_masked() => "units.masked",
        "enabled" | "enabled-runtime" => "units.enabled",
        "disabled" => "units.disabled",
        "static" => "units.static",
        "indirect" => "units.indirect",
        "linked" | "linked-runtime" => "units.linked",
        "generated" => "units.generated",
        "transient" => "units.transient",
        "bad" => "units.bad",
        _ => return None,
    })
}

/// En qué momento se activa.
fn trigger_text(unit: &Unit, texts: &Texts) -> String {
    if unit.is_masked() {
        return texts.get("units.never").to_owned();
    }
    if !unit.next.is_empty() {
        return texts.with("units.next", &unit.next);
    }
    if let Some(trigger) = unit.triggered_by.first() {
        return texts.with("units.by", trigger);
    }
    let at_boot = |name: &String| {
        matches!(
            name.as_str(),
            "default.target"
                | "graphical.target"
                | "multi-user.target"
                | "basic.target"
                | "sysinit.target"
                | "local-fs.target"
                | "sockets.target"
                | "timers.target"
                | "paths.target"
                | "swap.target"
                | "graphical-session.target"
        )
    };
    if unit.wanted_by.iter().any(at_boot) {
        return texts.get("units.at_start").to_owned();
    }
    match unit.wanted_by.first() {
        Some(name) => texts.with("units.with", name),
        None => texts.get("units.on_demand").to_owned(),
    }
}

impl Services {
    pub fn new(cx: &mut Cx) -> Self {
        // Pudo haber cambiado desde la última vez que se abrió.
        for scope in Scope::ALL {
            if *cx.data.units.listing(scope) != Found::Unasked {
                cx.act(Action::Units(Request::List(scope)));
            }
        }
        Self {
            scope: Scope::System,
            find: String::new(),
            kind: None,
            status: Status::Any,
            selected: [None, None],
            sort: None,
            settling: false,
            was_busy: false,
            saved: None,
        }
    }

    /// Las que se ven, en orden.
    fn units<'a>(&self, data: &'a Data, texts: &Texts) -> Vec<&'a Unit> {
        let Some(listing) = data.units.listing(self.scope).ready() else {
            return Vec::new();
        };
        let find = plain(self.find.trim());
        let mut units: Vec<&Unit> = listing
            .units
            .iter()
            .filter(|unit| self.kind.is_none_or(|kind| unit.kind() == Some(kind)))
            .filter(|unit| self.status.matches(unit))
            .filter(|unit| plain(&unit.name).contains(&find) || plain(&unit.description).contains(&find))
            .collect();
        if let Some((column, ascending)) = self.sort {
            let text = |unit| Self::cells(unit, texts)[column.min(4)].clone();
            let mut keyed: Vec<(String, &Unit)> = units.into_iter().map(|unit| (text(unit), unit)).collect();
            keyed.sort_by(|(a, _), (b, _)| order::texts(a, b, ascending));
            units = keyed.into_iter().map(|(_, unit)| unit).collect();
        }
        units
    }

    fn cells(unit: &Unit, texts: &Texts) -> [String; 5] {
        let start = file_state_text(unit).map_or_else(String::new, |name| texts.get(name).to_owned());
        [
            unit.name.clone(),
            unit.description.clone(),
            texts.get(state_text(unit)).to_owned(),
            start,
            trigger_text(unit, texts),
        ]
    }

    fn chosen<'a>(&self, data: &'a Data) -> Option<&'a Unit> {
        let name = self.selected[self.scope as usize].as_ref()?;
        data.units.find(self.scope, name)
    }

    /// Los datos de la elegida, en tres renglones.
    fn details(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        let line = |ui: &mut Ui, row: f32, text: &str| {
            ui.text(area.x, area.y + row * 16.0, area.width, text);
        };
        let Some(unit) = self.chosen(cx.data) else {
            let count = self.units(cx.data, cx.texts).len().to_string();
            line(ui, 0.0, &cx.texts.with("units.count", &count));
            return;
        };
        let mut title = label(
            if unit.description.is_empty() {
                &unit.name
            } else {
                &unit.description
            },
            color::BLACK,
        );
        title.bold = true;
        ui.label(Rect::new(area.x, area.y, area.width, 15.0), title);
        let mut path = unit
            .path
            .as_ref()
            .map_or_else(String::new, |path| path.display().to_string());
        if unit.drop_ins {
            path = format!("{path} {}", cx.t("units.drop_ins"));
        }
        line(ui, 1.0, &path);
        let mut facts = Vec::new();
        if unit.is_active() && !unit.since.is_empty() {
            facts.push(cx.texts.with("units.since", &unit.since));
        }
        if unit.pid != 0 {
            facts.push(cx.texts.with("units.process", &unit.pid.to_string()));
        }
        if unit.memory != 0 {
            let size = size_text(unit.memory, cx.texts.spanish);
            facts.push(cx.texts.with("units.memory", &size));
        }
        if !unit.result.is_empty() {
            facts.push(cx.texts.with("units.result", &unit.result));
        }
        facts.push(trigger_text(unit, cx.texts));
        line(ui, 2.0, &facts.join("  ·  "));
    }

    /// Las acciones sobre la elegida: control, texto, orden y si se puede.
    fn orders(&self, cx: &Cx) -> [(&'static str, &'static str, Order, bool); 5] {
        let unit = self.chosen(cx.data);
        let state = &cx.data.units;
        let free = state.busy.is_none() && state.can_change(self.scope);
        let can = |test: &dyn Fn(&Unit) -> bool| free && unit.is_some_and(test);
        let is = |test: fn(&Unit) -> bool| unit.is_some_and(test);
        let enabled = unit.and_then(Unit::is_enabled);
        let masked = is(Unit::is_masked);
        let real = |unit: &Unit| !matches!(unit.kind(), Some(UnitKind::Device | UnitKind::Scope));
        let (enable, disable) = (
            ("enable", "units.enable", Order::Enable),
            ("enable", "units.disable", Order::Disable),
        );
        let (mask, unmask) = (
            ("mask", "units.mask", Order::Mask),
            ("mask", "units.unmask", Order::Unmask),
        );
        let (enable_id, enable_text, enable_order) = if enabled == Some(true) { disable } else { enable };
        let (mask_id, mask_text, mask_order) = if masked { unmask } else { mask };
        [
            (
                "start",
                "units.start",
                Order::Start,
                can(&|unit| real(unit) && !unit.is_active() && !masked),
            ),
            ("stop", "units.stop", Order::Stop, can(&Unit::is_active)),
            (
                "restart",
                "units.restart",
                Order::Restart,
                can(&|unit| real(unit) && unit.is_active() && !masked),
            ),
            (
                enable_id,
                enable_text,
                enable_order,
                can(&|_| enabled.is_some() && !masked),
            ),
            (
                mask_id,
                mask_text,
                mask_order,
                // Una propia no se puede: el enlace iría donde está su archivo.
                can(&|unit| masked || (real(unit) && unit.path.is_some() && !unit.is_own(self.scope))),
            ),
        ]
    }

    fn order(&self, order: Order, cx: &mut Cx) {
        let Some(unit) = self.chosen(cx.data) else {
            return;
        };
        let name = unit.name.clone();
        let needs_name = matches!(order, Order::Start | Order::Enable | Order::Disable);
        if unit.is_template() && needs_name {
            cx.act(Action::Show(Box::new(Instance {
                scope: self.scope,
                order,
                template: name,
                name: String::new(),
            })));
            return;
        }
        let stops = matches!(order, Order::Stop | Order::Restart | Order::Mask);
        let vital = VITAL.iter().any(|vital| name.starts_with(vital));
        let text = match order {
            Order::Delete => {
                let listing = cx.data.units.listing(self.scope).ready();
                let replaced = listing.is_some_and(|listing| listing.replaced.contains(&name));
                let text = if replaced {
                    "units.ask_restore"
                } else {
                    "units.ask_delete"
                };
                Some(cx.texts.with(text, &name))
            }
            _ if stops && vital => Some(cx.texts.with("units.ask_vital", &name)),
            _ => None,
        };
        let request = Request::Change(self.scope, order, name);
        cx.act(match text {
            Some(text) => Action::Show(Box::new(Question {
                text,
                request: Some(request),
                details: Vec::new(),
            })),
            None => Action::Units(request),
        });
    }

    fn edit(&self, cx: &mut Cx) {
        if let Some(unit) = self.chosen(cx.data)
            && let Some(editor) = Editor::edit(self.scope, unit, cx)
        {
            cx.act(Action::Show(Box::new(editor)));
        }
    }

    fn top(&self, ui: &mut Ui, page: Rect, cx: &Cx) {
        let y = page.y + 11.0;
        let mut right = page.x + page.width - 12.0;
        if self.scope == Scope::System {
            let state = &cx.data.units;
            let (id, text, icons) = if state.unlocked {
                (
                    "lock",
                    "units.lock",
                    ["changes-allow", "changes-allow-symbolic", "dialog-password"],
                )
            } else {
                (
                    "unlock",
                    "units.unlock",
                    [
                        "changes-prevent",
                        "changes-prevent-symbolic",
                        "system-lock-screen",
                    ],
                )
            };
            let wide = 110.0;
            right -= wide;
            ui.enable(!state.unlocking);
            ui.button(id, right, y - 1.0, wide, cx.t(text));
            ui.enable(true);
            right -= 22.0;
            let icon = ui.icons.find(&icons, None, 16, ui.scale);
            ui.image(Rect::new(right, y + 2.0, 16.0, 16.0), icon);
            right -= 8.0;
        }
        // La búsqueda va primero: es donde empieza el teclado.
        let status_left = right - 130.0;
        let kind_left = status_left - 156.0;
        ui.text(page.x + 12.0, y + 3.0, 50.0, cx.t("units.find"));
        let left = page.x + 64.0;
        ui.field("find", left, y, kind_left - left - 8.0, &self.find, false);
        let mut kinds = vec![cx.t("units.any_kind").to_owned()];
        kinds.extend(UnitKind::ALL.map(|kind| cx.t(kind.text()).to_owned()));
        let at = self
            .kind
            .and_then(|kind| UnitKind::ALL.iter().position(|other| *other == kind));
        ui.combo(
            "kind",
            kind_left,
            y,
            150.0,
            kinds,
            Some(at.map_or(0, |at| at + 1)),
        );
        let statuses = Status::ALL.map(|status| cx.t(status.text()).to_owned());
        let at = Status::ALL.iter().position(|status| *status == self.status);
        ui.combo("status", status_left, y, 130.0, statuses.to_vec(), at);
    }

    fn list(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        let units = self.units(cx.data, cx.texts);
        let rows = units.iter().map(|unit| Row {
            lamp: Some(lamp(unit)),
            cells: Self::cells(unit, cx.texts).to_vec(),
            ..Row::default()
        });
        let column = |name: &str, part: f32| (cx.texts.get(name).to_owned(), (area.width * part).floor());
        let selected = self.selected[self.scope as usize].as_ref();
        let list = List {
            columns: vec![
                column("units.name", 0.28),
                column("units.description", 0.28),
                column("units.state", 0.12),
                column("units.start_kind", 0.12),
                column("units.when", 0.2),
            ],
            sortable: true,
            sort: self.sort,
            rows: rows.collect(),
            selected: units.iter().position(|unit| Some(&unit.name) == selected),
            ..List::default()
        };
        ui.list("units", area, list);
        let state = &cx.data.units;
        let text = match state.listing(self.scope) {
            Found::Ready(_) if units.is_empty() => cx.t("units.nothing").to_owned(),
            Found::Ready(_) => return,
            _ if !state.available => cx.t("units.no_systemd").to_owned(),
            Found::Missing => cx.texts.with("units.not_read", state.error(self.scope)),
            _ => cx.t("units.reading").to_owned(),
        };
        let text = label(text, color::DISABLED).lines(3);
        ui.label(
            Rect::new(area.x + 8.0, area.y + 26.0, area.width - 30.0, 45.0),
            text,
        );
    }
}

impl View for Services {
    fn title(&self, texts: &Texts) -> String {
        texts.get("applets.services").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (860, 580)
    }

    fn is_resizable(&self) -> bool {
        true
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Units]
    }

    fn applet(&self) -> Option<Applet> {
        Some(Applet::Services)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let page = Rect::new(9.0, 56.0, width - 18.0, height - 98.0);
        let names = [cx.t("units.system"), cx.t("units.user")];
        tabs(
            ui,
            names.map(ToOwned::to_owned).to_vec(),
            self.scope as usize,
            page,
        );
        self.top(ui, page, cx);
        let (x, wide) = (page.x + 12.0, page.width - 24.0);
        let bottom = page.y + page.height;
        self.list(ui, Rect::new(x, page.y + 42.0, wide, page.height - 135.0), cx);
        self.details(ui, Rect::new(x, bottom - 87.0, wide, 48.0), cx);

        let mut left = x;
        for (id, text, _, can) in self.orders(cx) {
            ui.enable(can);
            ui.button(id, left, bottom - 33.0, 96.0, cx.t(text));
            left += if id == "restart" { 112.0 } else { 102.0 };
        }
        ui.enable(true);
        // Qué está pasando, o por qué no se puede tocar nada.
        let state = &cx.data.units;
        let note = match &state.busy {
            Some((order, name)) => cx.texts.with(order.text(), name),
            None if state.unlocking => cx.t("units.unlocking").to_owned(),
            None if !state.can_change(self.scope) => cx.t("units.locked").to_owned(),
            None => String::new(),
        };
        let area = Rect::new(left + 8.0, bottom - 36.0, x + wide - left - 8.0, 30.0);
        ui.paragraph(area.x, area.y, area.width, 2, &note);

        let y = height - 33.0;
        let unit = self.chosen(cx.data);
        let can = state.can_change(self.scope);
        let free = can && state.busy.is_none();
        ui.enable(can && state.listing(self.scope).ready().is_some());
        ui.button("new", 9.0, y, 96.0, cx.t("units.new"));
        let source = unit.is_none_or(|unit| unit.source().is_some());
        ui.enable(unit.is_some_and(|unit| unit.path.is_some() && !unit.is_masked()));
        let text = if can && source { "units.edit" } else { "units.look" };
        ui.button("edit", 111.0, y, 96.0, cx.t(text));
        ui.enable(free && unit.is_some_and(|unit| unit.is_own(self.scope)));
        let listing = state.listing(self.scope).ready();
        let replaced =
            unit.is_some_and(|unit| listing.is_some_and(|listing| listing.replaced.contains(&unit.name)));
        let text = if replaced { "units.restore" } else { "units.delete" };
        ui.button("delete", 213.0, y, 130.0, cx.t(text));
        ui.enable(unit.is_some_and(|unit| !unit.is_template()));
        ui.button("log", 349.0, y, 96.0, cx.t("units.log"));
        ui.enable(true);
        ui.button("refresh", width - 186.0, y, 90.0, cx.t("units.refresh"));
        ui.button("cancel", width - 90.0, y, 81.0, cx.t("dialog.close"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let first = |cx: &mut Cx| cx.act(Action::Reveal("units".into(), 0));
        match (id.0, value) {
            ("tab", _) => {
                self.scope = Scope::ALL[(id.1 as usize).min(1)];
                first(cx);
            }
            ("find", Value::Text(text)) => {
                self.find = text;
                first(cx);
            }
            ("kind", Value::Pick(row)) => {
                self.kind = row.checked_sub(1).and_then(|at| UnitKind::ALL.get(at).copied());
                first(cx);
            }
            ("status", Value::Pick(row)) => {
                self.status = Status::ALL.get(row).copied().unwrap_or(Status::Any);
                first(cx);
            }
            ("units", Value::Sort(column)) => {
                self.sort = order::clicked(self.sort, column, &[]);
                first(cx);
            }
            ("units", Value::Pick(row)) => {
                let units = self.units(cx.data, cx.texts);
                self.selected[self.scope as usize] = units.get(row).map(|unit| unit.name.clone());
            }
            ("units", Value::Open(_)) => self.edit(cx),
            ("unlock", _) => cx.act(Action::Units(Request::Unlock)),
            ("lock", _) => cx.act(Action::Units(Request::Lock)),
            ("start" | "stop" | "restart" | "enable" | "mask", _) => {
                let orders = self.orders(cx);
                if let Some((.., order, _)) = orders.iter().find(|(name, ..)| *name == id.0) {
                    self.order(*order, cx);
                }
            }
            ("new", _) => cx.act(Action::Show(Box::new(Editor::create(self.scope)))),
            ("edit", _) => self.edit(cx),
            ("delete", _) => self.order(Order::Delete, cx),
            ("log", _) => {
                if let Some(unit) = self.chosen(cx.data) {
                    let log = Log::new(self.scope, &unit.name, cx);
                    cx.act(Action::Show(log));
                }
            }
            ("refresh", _) => cx.act(Action::Units(Request::List(self.scope))),
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        let busy = cx.data.units.busy.is_some();
        self.settling |= self.was_busy && !busy;
        self.was_busy = busy;
        let Some(name) = self.saved.take() else {
            return;
        };
        if cx.data.units.find(self.scope, &name).is_none() {
            // Todavía no llegó la lista nueva.
            self.saved = Some(name);
            return;
        }
        let at = |view: &Self| {
            let units = view.units(cx.data, cx.texts);
            units.iter().position(|unit| unit.name == name)
        };
        if at(self).is_none() {
            // La tapaba un filtro.
            self.find.clear();
            self.kind = None;
            self.status = Status::Any;
        }
        if let Some(row) = at(self) {
            cx.act(Action::Reveal("units".into(), row));
        }
        self.selected[self.scope as usize] = Some(name);
    }

    fn answered(&mut self, answer: &Answer, cx: &mut Cx) {
        let Answer::Saved(scope, name) = answer else {
            return;
        };
        // Lo que ya está en marcha sigue con lo de antes.
        let unit = cx.data.units.find(*scope, name);
        if unit.is_some_and(Unit::is_active) {
            cx.act(Action::Show(Box::new(Question {
                text: cx.texts.with("unit.ask_restart", name),
                request: Some(Request::Change(*scope, Order::Restart, name.clone())),
                details: Vec::new(),
            })));
        }
        if *scope == self.scope {
            self.saved = Some(name.clone());
        }
    }

    fn wakes(&self) -> Option<Duration> {
        self.settling.then_some(SETTLE)
    }

    fn tick(&mut self, cx: &mut Cx) {
        self.settling = false;
        for scope in Scope::ALL {
            cx.act(Action::Units(Request::List(scope)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{stage::Stage, units::Listing};

    fn unit(name: &str, description: &str, active: &str, file_state: &str) -> Unit {
        Unit {
            name: name.into(),
            description: description.into(),
            load: "loaded".into(),
            active: active.into(),
            file_state: file_state.into(),
            path: Some(format!("/usr/lib/systemd/system/{name}").into()),
            ..Unit::default()
        }
    }

    fn stage(unlocked: bool) -> Stage {
        let mut data = Data::default();
        data.units.available = true;
        data.units.unlocked = unlocked;
        let mut own = unit("mia.service", "Una propia", "inactive", "disabled");
        own.path = Some("/etc/systemd/system/mia.service".into());
        let long = "Regular background program processing daemon with a description that does not fit";
        let listing = Listing {
            units: vec![
                unit("cron.service", long, "active", "enabled"),
                unit("dbus.service", "D-Bus", "active", "static"),
                unit("getty@.service", "Getty", "", "disabled"),
                own,
                unit("roto.timer", "Broken", "failed", "masked"),
            ],
            ..Listing::default()
        };
        data.units.listed(Scope::System, Ok(listing));
        data.units.listed(Scope::User, Ok(Listing::default()));
        Stage::applet(Applet::Services, data, Texts::new(false))
    }

    fn names(stage: &Stage) -> Vec<&str> {
        let rows = stage.list("units").rows.iter();
        rows.map(|row| row.cells[0].as_str()).collect()
    }

    fn pick(stage: &mut Stage, row: usize) {
        let area = stage.rect("units");
        stage.click(area.x + 60.0, area.y + 20.0 + 17.0 * row as f32 + 8.0);
    }

    fn asked(stage: &mut Stage) -> Option<Request> {
        let last = stage.actions.pop();
        match last {
            Some(Action::Units(request)) => Some(request),
            _ => None,
        }
    }

    #[test]
    fn rows_are_filtered_and_sorted() {
        let mut stage = stage(false);
        stage.click_on("find");
        stage.typed("serv");
        assert_eq!(names(&stage).len(), 4);
        stage.typed("zz");
        assert!(names(&stage).is_empty());
        for _ in 0..6 {
            stage.key(smithay_client_toolkit::seat::keyboard::Keysym::BackSpace);
        }
        let area = stage.rect("units");
        // Dos clics en «Nombre»: de la Z a la A.
        for _ in 0..2 {
            stage.click(area.x + 30.0, area.y + 8.0);
        }
        assert_eq!(names(&stage)[0], "roto.timer");
    }

    #[test]
    fn the_system_is_locked_until_asked() {
        let mut stage = stage(false);
        pick(&mut stage, 0);
        for id in ["start", "stop", "restart", "enable", "mask", "new", "delete"] {
            assert!(!stage.is_enabled(id), "{id}");
        }
        // Mirar se puede siempre.
        assert!(stage.is_enabled("edit") && stage.is_enabled("log"));
        stage.click_on("unlock");
        assert_eq!(asked(&mut stage), Some(Request::Unlock));
        // Las del usuario no llevan candado.
        stage.click_on(Id("tab", 1));
        assert!(stage.is_enabled("new"));
    }

    #[test]
    fn each_unit_offers_what_it_can_do() {
        let mut stage = stage(true);
        let can =
            |stage: &Stage| ["start", "stop", "enable", "mask", "delete"].map(|id| stage.is_enabled(id));
        for (row, expected) in [
            (0, [false, true, true, true, false]),
            (1, [false, true, false, true, false]),
            // Un molde pide el nombre.
            (2, [true, false, true, true, false]),
            (3, [true, false, true, false, true]),
            (4, [false, false, false, true, false]),
        ] {
            pick(&mut stage, row);
            assert_eq!(can(&stage), expected, "{row}");
        }
        pick(&mut stage, 0);
        stage.click_on("enable");
        let change = |order, name: &str| Some(Request::Change(Scope::System, order, name.into()));
        assert_eq!(asked(&mut stage), change(Order::Disable, "cron.service"));
        pick(&mut stage, 4);
        stage.click_on("mask");
        assert_eq!(asked(&mut stage), change(Order::Unmask, "roto.timer"));
        // Parar algo de lo que depende la sesión, y borrar, se preguntan.
        for (row, id) in [(1, "stop"), (3, "delete"), (2, "start")] {
            pick(&mut stage, row);
            stage.click_on(id);
            assert!(matches!(stage.actions.pop(), Some(Action::Show(_))), "{id}");
        }
    }

    #[test]
    fn a_new_unit_ends_up_chosen() {
        let mut stage = stage(true);
        stage.click_on("find");
        stage.typed("zz");
        stage.answer(&Answer::Saved(Scope::System, "mia.service".into()));
        assert_eq!((names(&stage).len(), stage.list("units").selected), (5, Some(3)));
    }

    #[test]
    fn what_runs_is_restarted_from_its_own_list() {
        let mut stage = stage(true);
        let saved = |stage: &mut Stage, scope| {
            stage.answer(&Answer::Saved(scope, "dbus.service".into()));
            let asks = |action| matches!(action, Action::Show(_));
            stage.actions.drain(..).any(asks)
        };
        assert!(saved(&mut stage, Scope::System));
        assert!(!saved(&mut stage, Scope::User));
    }

    #[test]
    fn a_cut_description_is_shown_whole() {
        let mut stage = stage(false);
        let area = stage.rect("units");
        let x = area.x + area.width * 0.28 + 30.0;
        let tip = stage.hover(x, area.y + 28.0);
        assert!(tip.is_some_and(|text| text.ends_with("does not fit")));
        // La que entra no necesita nada.
        assert_eq!(stage.hover(x, area.y + 45.0), None);
    }
}
