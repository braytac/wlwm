//! Fondo e íconos del escritorio, y monitores.

use std::path::{Path, PathBuf};

use wlwm_config::{Desktop, Fit, Lock, Render, Saver};
use wlwm_ipc::{Output, OutputSettings, Request as IpcRequest};
use wlwm_ui::{Align, Node, Rect, Style};

use crate::{
    applets::{
        Applet,
        power::{time_name, times},
    },
    art::color,
    control::{Element, Id, Kind, List, Row, Ui, Value, fill, label, place},
    data::{Need, Preview},
    desktop::DesktopIcons,
    dialogs::{Chooser, Message, Pages, missing, monitor},
    screens::{self, Area},
    view::{Action, Answer, Cx, Draft},
    worker::Request,
};

const FITS: [(Fit, &str); 4] = [
    (Fit::Fill, "screen.fill"),
    (Fit::Contain, "screen.contain"),
    (Fit::Stretch, "screen.stretch"),
    (Fit::Center, "screen.center"),
];
const SAVERS: [(Saver, &str); 3] = [
    (Saver::None, "screen.no_saver"),
    (Saver::Blank, "screen.blank"),
    (Saver::Clock, "screen.clock"),
];
/// Quién dibuja: su nombre y para qué sirve.
const RENDERS: [(Render, &str, &str); 3] = [
    (Render::Auto, "screen.auto", "screen.auto_note"),
    (Render::Cpu, "screen.cpu", "screen.cpu_note"),
    (Render::Gpu, "screen.gpu", "screen.gpu_note"),
];
/// Escalas que se ofrecen, en porcentaje.
const SCALES: [u32; 9] = [100, 125, 150, 175, 200, 225, 250, 300, 350];
/// Giros que se ofrecen, en grados hacia la derecha.
const ROTATIONS: [(u16, &str); 4] = [
    (0, "screen.upright"),
    (90, "screen.right"),
    (180, "screen.upside_down"),
    (270, "screen.left"),
];
/// Dibujo donde se acomodan los monitores.
const BOARD: Rect = Rect::new(15.0, 34.0, 354.0, 150.0);

/// Cómo se pasa del escritorio al dibujo.
#[derive(Debug, Clone, Copy)]
struct Map {
    factor: f32,
    origin: (f32, f32),
}

impl Map {
    fn new(areas: &[Area]) -> Self {
        let width = areas.iter().map(|area| area.right()).max().unwrap_or(1).max(1) as f32;
        let height = areas.iter().map(|area| area.bottom()).max().unwrap_or(1).max(1) as f32;
        // Queda lugar alrededor para llevar un monitor a cualquier lado.
        let factor = (BOARD.width * 0.62 / width).min(BOARD.height * 0.62 / height);
        let origin = (
            (BOARD.width - width * factor) / 2.0,
            (BOARD.height - height * factor) / 2.0,
        );
        Self { factor, origin }
    }

    fn rect(&self, area: Area) -> Rect {
        Rect::new(
            (self.origin.0 + area.x as f32 * self.factor).round(),
            (self.origin.1 + area.y as f32 * self.factor).round(),
            (area.width as f32 * self.factor).round(),
            (area.height as f32 * self.factor).round(),
        )
    }
}

/// Un monitor que se está arrastrando.
struct Drag {
    /// El dibujo no cambia de escala mientras tanto.
    map: Map,
    start: (f32, f32),
    from: Area,
    to: Area,
    /// Se movió lo suficiente para no ser un clic.
    moved: bool,
}

pub struct Display {
    desktop: Draft<Desktop>,
    lock: Draft<Lock>,
    render: Draft<Render>,
    /// Vacío hasta que contesta el compositor.
    screens: Draft<Vec<OutputSettings>>,
    selected: usize,
    drag: Option<Drag>,
}

/// Fondos que se ofrecen: el de la apariencia, el elegido si está en otra carpeta y los que se encontraron.
fn wallpapers(cx: &Cx, chosen: &Path) -> Vec<PathBuf> {
    let found = cx.data.wallpapers.ready().map_or(&[][..], Vec::as_slice);
    let mut all = vec![PathBuf::new()];
    if !chosen.as_os_str().is_empty() && !found.iter().any(|path| path == chosen) {
        all.push(chosen.to_owned());
    }
    all.extend_from_slice(found);
    all
}

/// Esperas que se ofrecen. «Nunca» es no tener protector.
fn waits(now: u16) -> Vec<u16> {
    let mut waits = times(now);
    waits.retain(|time| *time > 0);
    waits
}

fn percent(scale: f64) -> u32 {
    (scale * 100.0).round() as u32
}

/// Las escalas que se ofrecen, con la actual aunque no sea una de ellas.
fn scales(now: f64) -> Vec<u32> {
    let now = percent(now);
    let mut scales = SCALES.to_vec();
    if let Err(at) = scales.binary_search(&now) {
        scales.insert(at, now);
    }
    scales
}

impl Display {
    pub fn new(cx: &mut Cx) -> Self {
        let display = Self {
            desktop: Draft::new(cx.config.desktop.clone()),
            lock: Draft::new(cx.config.lock.clone()),
            render: Draft::new(cx.config.render),
            screens: Draft::new(Vec::new()),
            selected: 0,
            drag: None,
        };
        if cx.data.outputs.ready().is_some() {
            // Pudieron enchufar o sacar uno desde la última vez.
            cx.act(Action::Compositor(IpcRequest::Outputs));
        }
        display.ask_preview(cx);
        display
    }

    fn preview(&self, cx: &Cx) -> Preview {
        Preview {
            path: self.desktop.value.wallpaper.clone(),
            skin: cx.config.appearance.skin.clone(),
            fit: self.desktop.value.fit,
            // El doble, para que se vea bien en una pantalla de mucha densidad.
            pixels: (346, 242),
        }
    }

    fn ask_preview(&self, cx: &mut Cx) {
        cx.act(Action::Ask(Request::Preview(self.preview(cx))));
    }

    /// Los monitores conectados, si coinciden con lo que se está editando.
    fn outputs<'a>(&self, cx: &'a Cx) -> &'a [Output] {
        let outputs = cx.data.outputs.ready().map_or(&[][..], Vec::as_slice);
        if outputs.len() == self.screens.value.len() {
            outputs
        } else {
            &[]
        }
    }

    /// Guarda dónde quedó cada monitor encendido, sin huecos.
    fn arrange(&mut self, outputs: &[Output], change: Option<(usize, Area)>) {
        let mut areas = screens::areas(&self.screens.value, outputs);
        if let Some((index, area)) = change {
            areas[index] = area;
        }
        let lit: Vec<usize> = (0..areas.len())
            .filter(|index| self.screens.value[*index].enabled)
            .collect();
        let mut on: Vec<Area> = lit.iter().map(|index| areas[*index]).collect();
        let moved = change.and_then(|(index, _)| lit.iter().position(|other| *other == index));
        screens::tidy(&mut on, moved);
        for (index, area) in lit.into_iter().zip(on) {
            self.screens.value[index].position = Some([area.x, area.y]);
        }
    }

    fn desktop_page(&self, ui: &mut Ui, cx: &Cx) {
        let settings = &self.desktop.value;
        let wanted = self.preview(cx);
        let shown = cx.data.preview.as_ref().filter(|(preview, _)| *preview == wanted);
        let mut screen = vec![];
        if let Some(image) = shown.and_then(|(_, image)| image.clone()) {
            let whole = Rect::new(0.0, 0.0, 173.0, 121.0);
            screen.push(place(whole, Node::image(image)));
        }
        monitor(ui, 14.0, Node::stack(screen));
        ui.text(15.0, 188.0, 200.0, cx.t("screen.background"));
        let paths = wallpapers(cx, &settings.wallpaper);
        let icon = ui.icons.find(&["image-x-generic"], None, 16, ui.scale);
        let rows = paths.iter().map(|path| Row {
            icon: icon.clone(),
            ..Row::new(path.file_stem().map_or_else(
                || cx.t("screen.own_wallpaper").to_owned(),
                |name| name.to_string_lossy().into_owned(),
            ))
        });
        let list = List {
            rows: rows.collect(),
            selected: paths.iter().position(|path| *path == settings.wallpaper),
            ..List::default()
        };
        ui.list("wallpapers", Rect::new(15.0, 207.0, 272.0, 115.0), list);
        ui.button("browse", 297.0, 207.0, 75.0, cx.t("screen.browse"));
        ui.text(297.0, 240.0, 75.0, cx.t("screen.position"));
        let names = FITS.map(|(_, name)| cx.t(name).to_owned()).to_vec();
        let at = FITS.iter().position(|(fit, _)| *fit == settings.fit);
        ui.combo("fit", 297.0, 257.0, 75.0, names, at);
        ui.button("icons", 15.0, 332.0, 170.0, cx.t("icons.button"));
    }

    fn saver_page(&self, ui: &mut Ui, cx: &Cx) {
        let lock = &self.lock.value;
        let whole = Rect::new(0.0, 0.0, 173.0, 121.0);
        let mut screen = vec![];
        if lock.saver != Saver::None {
            screen.push(fill(whole, color::BLACK));
        }
        if lock.saver == Saver::Clock {
            let mut time = label("12:30", color::WHITE).align(Align::Center).size(30);
            time.lines = 1;
            screen.push(place(whole, Node::label(time)));
        }
        monitor(ui, 14.0, Node::stack(screen));
        ui.group(15.0, 188.0, 354.0, 84.0, cx.t("screen.saver"));
        let names = SAVERS.map(|(_, name)| cx.t(name).to_owned()).to_vec();
        let at = SAVERS.iter().position(|(saver, _)| *saver == lock.saver);
        ui.combo("saver", 27.0, 210.0, 170.0, names, at);
        ui.enable(lock.saver != Saver::None);
        ui.text(209.0, 213.0, 50.0, cx.t("screen.wait"));
        let waits = waits(lock.wait);
        let names = waits.iter().map(|time| time_name(*time, cx)).collect();
        let at = waits.iter().position(|time| *time == lock.wait);
        ui.combo("wait", 259.0, 210.0, 98.0, names, at);
        ui.check("password", 27.0, 243.0, cx.t("screen.password"), lock.password);
        ui.enable(true);
        ui.check(
            "on_suspend",
            15.0,
            284.0,
            cx.t("screen.on_suspend"),
            lock.on_suspend,
        );
    }

    fn board(&self, ui: &mut Ui, outputs: &[Output]) {
        let mut areas = screens::areas(&self.screens.value, outputs);
        let map = self
            .drag
            .as_ref()
            .map_or_else(|| Map::new(&areas), |drag| drag.map);
        let back = Style::fill(color::WHITE).border(1.0, color::FIELD_BORDER);
        ui.add("", BOARD, Kind::Element(Node::space(0.0, 0.0).style(back)));
        if let Some(drag) = &self.drag {
            areas[self.selected] = drag.to;
        }
        ui.clip(Some(Rect::new(
            BOARD.x + 9.0,
            BOARD.y + 56.0,
            BOARD.width,
            BOARD.height,
        )));
        // El elegido va al final: queda encima mientras se arrastra.
        let others = (0..areas.len()).filter(|index| *index != self.selected);
        for index in others.chain([self.selected]) {
            let mut rect = map.rect(areas[index]);
            rect.x += BOARD.x;
            rect.y += BOARD.y;
            let picture = self.picture(index, (rect.width, rect.height));
            ui.add(Id("screen", index as u32), rect, Kind::Canvas(picture));
        }
        ui.clip(None);
    }

    /// Rectángulo numerado, como en XP.
    fn picture(&self, index: usize, (width, height): (f32, f32)) -> Element {
        let on = self.screens.value[index].enabled;
        let chosen = index == self.selected;
        let paper = if on { color::SCREEN } else { color::FACE };
        let border = if chosen {
            color::SELECTION
        } else {
            color::FIELD_BORDER
        };
        let style = Style::fill(paper).border(if chosen { 3.0 } else { 1.0 }, border);
        let ink = if on { color::WHITE } else { color::DISABLED };
        let mut number = label((index + 1).to_string(), ink)
            .align(Align::Center)
            .size((height * 0.45).clamp(9.0, 40.0) as u16);
        number.bold = true;
        let whole = Rect::new(0.0, 0.0, width, height);
        Node::stack(vec![
            place(whole, Node::space(0.0, 0.0).style(style)),
            place(whole, Node::label(number)),
        ])
    }

    fn settings_page(&self, ui: &mut Ui, cx: &Cx) {
        if cx.data.outputs.ready().is_none() {
            missing(
                ui,
                &cx.data.outputs,
                cx.t("screen.asking"),
                cx.t("screen.missing"),
            );
            return;
        }
        let outputs = self.outputs(cx);
        let settings = &self.screens.value;
        let (Some(output), Some(chosen)) = (outputs.get(self.selected), settings.get(self.selected)) else {
            return;
        };
        ui.text(
            15.0,
            14.0,
            354.0,
            cx.t(if outputs.len() > 1 {
                "screen.drag"
            } else {
                "screen.one"
            }),
        );
        self.board(ui, outputs);
        ui.text(15.0, 196.0, 60.0, cx.t("screen.monitor"));
        let names = outputs
            .iter()
            .enumerate()
            .map(|(index, output)| format!("{}. {}", index + 1, output.settings.name));
        ui.combo(
            "monitor",
            90.0,
            193.0,
            279.0,
            names.collect(),
            Some(self.selected),
        );
        let lit = settings.iter().filter(|output| output.enabled).count();
        // El último encendido no se puede apagar.
        ui.enable(lit > 1 || !chosen.enabled);
        ui.check("enabled", 90.0, 221.0, cx.t("screen.enabled"), chosen.enabled);
        ui.enable(true);
        ui.group(15.0, 242.0, 354.0, 82.0, cx.t("screen.mode"));
        let mode = screens::mode(chosen.mode.as_deref())
            .or_else(|| screens::mode(output.modes.first().map(String::as_str)));
        let now = mode.map(|mode| (mode.width, mode.height));
        let resolutions = screens::resolutions(output);
        let names = resolutions
            .iter()
            .map(|(width, height)| format!("{width} × {height}"));
        let at = resolutions.iter().position(|resolution| Some(*resolution) == now);
        ui.enable(chosen.enabled);
        ui.text(27.0, 265.0, 65.0, cx.t("screen.resolution"));
        ui.combo("resolution", 94.0, 262.0, 110.0, names.collect(), at);
        ui.text(214.0, 265.0, 65.0, cx.t("screen.refresh"));
        let rates = now.map_or_else(Vec::new, |now| screens::rates(output, now));
        let names = rates.iter().map(|(rate, _)| {
            let text = format!("{} Hz", (rate * 100.0).round() / 100.0);
            if cx.texts.spanish {
                text.replace('.', ",")
            } else {
                text
            }
        });
        let rate = mode.and_then(|mode| mode.refresh);
        let at = rates.iter().position(|(other, _)| Some(*other) == rate);
        ui.combo("rate", 279.0, 262.0, 80.0, names.collect(), at.or(Some(0)));
        ui.text(27.0, 294.0, 65.0, cx.t("screen.scale"));
        let scales = scales(chosen.scale);
        let at = scales.iter().position(|scale| *scale == percent(chosen.scale));
        let names = scales.iter().map(|scale| format!("{scale} %")).collect();
        ui.combo("scale", 94.0, 291.0, 70.0, names, at);
        ui.text(174.0, 294.0, 58.0, cx.t("screen.rotation"));
        let names = ROTATIONS.map(|(_, name)| cx.t(name).to_owned()).to_vec();
        let at = ROTATIONS
            .iter()
            .position(|(rotation, _)| *rotation == chosen.rotation);
        ui.combo("rotation", 232.0, 291.0, 127.0, names, at);
        ui.enable(true);
    }

    fn drawing_page(&self, ui: &mut Ui, cx: &Cx) {
        ui.group(15.0, 14.0, 354.0, 192.0, cx.t("screen.drawing"));
        let mut y = 36.0;
        for (index, (render, name, note)) in RENDERS.into_iter().enumerate() {
            let on = self.render.value == render;
            ui.radio(Id("render", index as u32), 27.0, y, cx.t(name), on);
            ui.paragraph(46.0, y + 17.0, 311.0, 2, cx.t(note));
            y += 55.0;
        }
        let Some(now) = cx.data.render.ready() else {
            return;
        };
        ui.text(15.0, 218.0, 354.0, cx.t("screen.now"));
        let who = cx.t(if now.software { "screen.cpu" } else { "screen.gpu" });
        ui.text(27.0, 235.0, 342.0, who);
        ui.paragraph(27.0, 250.0, 342.0, 2, &now.driver);
        if self.needs_login(cx) {
            let icon = ui.icons.find(&["dialog-information"], None, 32, ui.scale);
            ui.image(Rect::new(15.0, 292.0, 32.0, 32.0), icon);
            ui.paragraph(57.0, 293.0, 312.0, 2, cx.t("screen.login"));
        }
    }

    /// Lo elegido no es con lo que arrancó esta sesión.
    fn needs_login(&self, cx: &Cx) -> bool {
        let now = cx.data.render.ready();
        now.is_none_or(|now| now.mode != self.render.value.name())
    }

    fn screen_event(&mut self, id: Id, value: &Value, cx: &Cx) {
        let outputs = self.outputs(cx);
        let index = id.1 as usize;
        if index >= outputs.len() || self.selected >= outputs.len() {
            return;
        }
        match *value {
            Value::Down(x, y) => {
                self.selected = index;
                let areas = screens::areas(&self.screens.value, outputs);
                if self.screens.value[index].enabled {
                    self.drag = Some(Drag {
                        map: Map::new(&areas),
                        start: (x, y),
                        from: areas[index],
                        to: areas[index],
                        moved: false,
                    });
                }
            }
            Value::Drag(x, y) => {
                if let Some(drag) = &mut self.drag {
                    // `x` e `y` son relativos al monitor, que se mueve con el puntero.
                    let at = drag.map.rect(drag.to);
                    let from = drag.map.rect(drag.from);
                    let (across, down) = (at.x + x - from.x - drag.start.0, at.y + y - from.y - drag.start.1);
                    drag.moved |= across.abs() > 3.0 || down.abs() > 3.0;
                    if drag.moved {
                        drag.to.x = drag.from.x + (across / drag.map.factor) as i32;
                        drag.to.y = drag.from.y + (down / drag.map.factor) as i32;
                    }
                }
            }
            Value::Up => {
                if let Some(drag) = self.drag.take().filter(|drag| drag.moved) {
                    self.arrange(outputs, Some((self.selected, drag.to)));
                }
            }
            // Con las flechas pasa al otro lado del vecino.
            Value::Step(x, y) if self.screens.value[index].enabled => {
                self.selected = index;
                let areas = screens::areas(&self.screens.value, outputs);
                let mut area = areas[index];
                let most = areas.iter().map(|area| area.right().max(area.bottom())).max();
                let far = 2 * most.unwrap_or_default();
                area.x += x * far;
                area.y += y * far;
                self.arrange(outputs, Some((index, area)));
            }
            _ => {}
        }
    }
}

impl Pages for Display {
    fn applet(&self) -> Applet {
        Applet::Display
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Outputs, Need::Wallpapers, Need::Render]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec![
            "screen.desktop",
            "screen.saver",
            "screen.settings",
            "screen.acceleration",
        ]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        match tab {
            "screen.desktop" => self.desktop_page(ui, cx),
            "screen.saver" => self.saver_page(ui, cx),
            "screen.acceleration" => self.drawing_page(ui, cx),
            _ => self.settings_page(ui, cx),
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        if id.0 == "screen" {
            return self.screen_event(id, &value, cx);
        }
        if id.0 == "render" {
            if let Some((render, ..)) = RENDERS.get(id.1 as usize) {
                self.render.value = *render;
            }
            return;
        }
        let outputs = self.outputs(cx);
        let desktop = &mut self.desktop.value;
        let lock = &mut self.lock.value;
        match (id.0, &value) {
            ("wallpapers", Value::Pick(row)) => {
                if let Some(path) = wallpapers(cx, &desktop.wallpaper).get(*row) {
                    desktop.wallpaper.clone_from(path);
                    self.ask_preview(cx);
                }
                return;
            }
            ("fit", Value::Pick(row)) => {
                if let Some((fit, _)) = FITS.get(*row) {
                    desktop.fit = *fit;
                    self.ask_preview(cx);
                }
                return;
            }
            ("icons", _) => {
                let dialog = DesktopIcons::new(cx);
                cx.act(Action::Show(Box::new(dialog)));
                return;
            }
            ("saver", Value::Pick(row)) => {
                if let Some((saver, _)) = SAVERS.get(*row) {
                    lock.saver = *saver;
                }
                return;
            }
            ("wait", Value::Pick(row)) => {
                if let Some(time) = waits(lock.wait).get(*row) {
                    lock.wait = *time;
                }
                return;
            }
            ("password", Value::On(on)) => {
                lock.password = *on;
                return;
            }
            ("on_suspend", Value::On(on)) => {
                lock.on_suspend = *on;
                return;
            }
            ("browse", _) => {
                let current = desktop
                    .wallpaper
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty());
                let folder = current.unwrap_or(&cx.data.pictures).to_owned();
                let chooser = Chooser::new(folder, cx);
                cx.act(Action::Show(chooser));
                return;
            }
            ("monitor", Value::Pick(row)) => {
                self.selected = *row;
                return;
            }
            _ => {}
        }
        let (Some(output), Some(settings)) = (
            outputs.get(self.selected),
            self.screens.value.get_mut(self.selected),
        ) else {
            return;
        };
        match (id.0, value) {
            ("enabled", Value::On(on)) => {
                settings.enabled = on;
                if on && settings.position.is_none() {
                    // Aparece a la derecha de los demás.
                    settings.position = Some([65_000, 0]);
                }
            }
            ("resolution", Value::Pick(row)) => {
                let resolution = screens::resolutions(output).get(row).copied();
                let rates = resolution.map(|resolution| screens::rates(output, resolution));
                // La frecuencia más alta que admite.
                if let Some((_, mode)) = rates.and_then(|rates| rates.first().copied()) {
                    settings.mode = Some(mode.to_owned());
                }
            }
            ("rate", Value::Pick(row)) => {
                let now = screens::mode(settings.mode.as_deref()).map(|mode| (mode.width, mode.height));
                let rates = now.map(|now| screens::rates(output, now));
                if let Some((_, mode)) = rates.and_then(|rates| rates.get(row).copied()) {
                    settings.mode = Some(mode.to_owned());
                }
            }
            ("scale", Value::Pick(row)) => {
                if let Some(scale) = scales(settings.scale).get(row) {
                    settings.scale = f64::from(*scale) / 100.0;
                }
            }
            ("rotation", Value::Pick(row)) => {
                if let Some((rotation, _)) = ROTATIONS.get(row) {
                    settings.rotation = *rotation;
                }
            }
            _ => return,
        }
        // Cambió su tamaño: los demás se corren para seguir pegados.
        self.arrange(outputs, None);
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        self.desktop.is_dirty() || self.lock.is_dirty() || self.render.is_dirty() || self.screens.is_dirty()
    }

    fn apply(&mut self, cx: &mut Cx) {
        let desktop = self.desktop.value.clone();
        let lock = self.lock.value.clone();
        let render = self.render.value;
        cx.configure(|config| {
            // Los íconos los guarda su propio cuadro.
            config.desktop.wallpaper = desktop.wallpaper;
            config.desktop.fit = desktop.fit;
            config.lock = lock;
            config.render = render;
        });
        if self.render.is_dirty() && self.needs_login(cx) {
            let notice = Message::notice(cx.t("applets.display"), cx.t("screen.login"));
            cx.act(Action::Show(notice));
        }
        if self.screens.is_dirty() {
            // Se guarda recién cuando el usuario confirma que se ve bien.
            let outputs = self.screens.value.clone();
            cx.act(Action::Compositor(IpcRequest::TryOutputs(outputs)));
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.desktop.sync(&cx.config.desktop);
        self.lock.sync(&cx.config.lock);
        self.render.sync(&cx.config.render);
        if let Some(outputs) = cx.data.outputs.ready() {
            let now: Vec<OutputSettings> = outputs.iter().map(|output| output.settings.clone()).collect();
            // Si cambió cuáles hay, lo que se estaba editando ya no sirve.
            let same = now.len() == self.screens.value.len()
                && now.iter().zip(&self.screens.value).all(|(a, b)| a.name == b.name);
            if same {
                self.screens.sync(&now);
            } else {
                self.screens = Draft::new(now);
                self.drag = None;
            }
            self.selected = self.selected.min(outputs.len().saturating_sub(1));
        }
    }

    fn answered(&mut self, answer: &Answer, cx: &mut Cx) {
        if let Answer::Picture(path) = answer {
            self.desktop.value.wallpaper.clone_from(path);
            self.ask_preview(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_scale_is_always_offered() {
        assert_eq!(scales(1.0), SCALES);
        assert_eq!(scales(1.33)[..3], [100, 125, 133]);
    }
}
