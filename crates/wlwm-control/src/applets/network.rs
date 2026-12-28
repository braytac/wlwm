//! Estado de las conexiones y redes inalámbricas.

use wlwm_system::network::{Link, Network as State, Point, Request, Security, bars};
use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, List, Row, Ui, Value},
    data::Need,
    dialogs::{Pages, missing},
    services,
    view::{Action, Answer, Cx},
};

pub struct Network {
    /// Red elegida, por su nombre: su id cambia cuando se vuelve a buscar.
    selected: Option<String>,
}

fn link_text(link: Link) -> &'static str {
    match link {
        Link::Up => "network.connected",
        Link::Connecting => "network.connecting",
        Link::Down => "network.disconnected",
    }
}

fn points(state: &State) -> &[Point] {
    state.wifi.as_ref().map_or(&[], |wifi| &wifi.points)
}

fn ask(cx: &mut Cx, request: Request) {
    cx.act(Action::Service(services::Request::Network(request)));
}

impl Network {
    pub fn new() -> Self {
        Self { selected: None }
    }

    fn point<'a>(&self, state: &'a State) -> Option<&'a Point> {
        let name = self.selected.as_ref()?;
        points(state).iter().find(|point| point.name == *name)
    }

    fn pick(&mut self, row: usize, cx: &Cx) {
        let state = cx.data.network.ready();
        let point = state.and_then(|state| points(state).get(row));
        self.selected = point.map(|point| point.name.clone());
    }

    /// Conecta la red elegida, o la desconecta.
    fn toggle(&self, cx: &mut Cx) {
        let point = cx
            .data
            .network
            .ready()
            .and_then(|state| self.point(state))
            .cloned();
        match point {
            Some(point) if point.link != Link::Down => ask(cx, Request::Disconnect(point)),
            Some(point) if point.security != Security::Enterprise => {
                ask(cx, Request::Connect(point, None));
            }
            _ => {}
        }
    }
}

impl Pages for Network {
    fn applet(&self) -> Applet {
        Applet::Network
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Network]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["network.connections"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        let Some(state) = cx.data.network.ready() else {
            missing(
                ui,
                &cx.data.network,
                cx.t("network.asking"),
                cx.t("network.missing"),
            );
            return;
        };
        ui.group(15.0, 12.0, 356.0, 60.0, cx.t("network.wired"));
        let icon = ui
            .icons
            .find(&["network-wired", "network-workgroup"], None, 32, ui.scale);
        ui.image(Rect::new(27.0, 32.0, 32.0, 32.0), icon);
        let text = match state.wired {
            Some(Link::Up) if state.limited => "network.limited",
            Some(link) => link_text(link),
            None => "network.no_wired",
        };
        ui.text(72.0, 40.0, 290.0, cx.t(text));
        ui.group(15.0, 82.0, 356.0, 262.0, cx.t("network.wireless"));
        let Some(wifi) = &state.wifi else {
            ui.text(27.0, 104.0, 330.0, cx.t("network.no_wireless"));
            return;
        };
        ui.check("wifi", 27.0, 104.0, cx.t("network.enable"), wifi.enabled);
        let mut rows = Vec::new();
        for point in &wifi.points {
            let icon = match bars(point.strength) {
                0 | 1 => "network-wireless-signal-weak",
                2 => "network-wireless-signal-ok",
                3 => "network-wireless-signal-good",
                _ => "network-wireless-signal-excellent",
            };
            let state = match (point.link, point.security) {
                (Link::Down, Security::Open) => "network.open",
                (Link::Down, _) => "network.secure",
                (link, _) => link_text(link),
            };
            rows.push(Row {
                icon: ui.icons.find(&[icon, "network-wireless"], None, 16, ui.scale),
                check: None,
                cells: vec![
                    point.name.clone(),
                    format!("{} %", point.strength),
                    cx.t(state).to_owned(),
                ],
            });
        }
        let empty = rows.is_empty();
        let chosen = self.point(state);
        let list = List {
            columns: vec![
                (cx.t("network.name").to_owned(), 160.0),
                (cx.t("network.signal").to_owned(), 50.0),
                (cx.t("network.state").to_owned(), 118.0),
            ],
            rows,
            selected: chosen.and_then(|point| wifi.points.iter().position(|other| other == point)),
        };
        ui.enable(wifi.enabled);
        ui.list("points", Rect::new(27.0, 126.0, 332.0, 154.0), list);
        if empty {
            let text = if wifi.enabled {
                "network.none"
            } else {
                "network.off"
            };
            ui.enable(false);
            ui.text(36.0, 150.0, 300.0, cx.t(text));
        }
        ui.enable(wifi.enabled);
        ui.button("scan", 27.0, 288.0, 90.0, cx.t("network.scan"));
        let enterprise =
            chosen.is_some_and(|point| point.security == Security::Enterprise && point.link == Link::Down);
        ui.enable(chosen.is_some() && !enterprise);
        let text = if chosen.is_some_and(|point| point.link != Link::Down) {
            "network.disconnect"
        } else {
            "network.connect"
        };
        ui.button("toggle", 259.0, 288.0, 100.0, cx.t(text));
        ui.enable(true);
        if enterprise {
            ui.paragraph(27.0, 314.0, 332.0, 2, cx.t("network.enterprise"));
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("wifi", Value::On(on)) => ask(cx, Request::EnableWifi(on)),
            ("scan", _) => ask(cx, Request::Scan),
            ("points", Value::Pick(row)) => self.pick(row, cx),
            ("points", Value::Open(row)) => {
                self.pick(row, cx);
                self.toggle(cx);
            }
            ("toggle", _) => self.toggle(cx),
            _ => {}
        }
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        false
    }

    fn apply(&mut self, _: &mut Cx) {}

    fn answered(&mut self, answer: &Answer, cx: &mut Cx) {
        let Answer::Password(id, password) = answer else {
            return;
        };
        let state = cx.data.network.ready();
        let point = state.and_then(|state| points(state).iter().find(|point| point.id == *id));
        if let Some(point) = point.cloned() {
            ask(cx, Request::Connect(point, Some(password.clone())));
        }
    }
}
