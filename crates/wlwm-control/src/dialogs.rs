//! Cuadros que comparten los applets: propiedades con pestañas, avisos y elección de archivos.

use std::{path::PathBuf, time::Duration};

use wlwm_ui::{Label, Node, Rect};

use crate::{
    applets::Applet,
    art::{self, color},
    control::{Id, Kind, List, Row, Ui, Value, label},
    data::{Found, Need},
    i18n::Texts,
    view::{Action, Answer, Cx, View},
    worker::{Listing, Request},
};

/// Contenido de un cuadro de propiedades.
pub trait Pages {
    fn applet(&self) -> Applet;
    fn needs(&self) -> &'static [Need] {
        &[]
    }
    fn height(&self) -> u32 {
        455
    }
    /// Nombres de los textos de sus pestañas.
    fn tabs(&self, cx: &Cx) -> Vec<&'static str>;
    /// Agrega los controles de una pestaña, desde la esquina de la página, de 383 de ancho.
    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx);
    /// Se eligió una pestaña.
    fn opened(&mut self, _tab: &str, _: &mut Cx) {}
    fn event(&mut self, id: Id, value: Value, cx: &mut Cx);
    /// Hay cambios sin aplicar.
    fn is_dirty(&self, cx: &Cx) -> bool;
    fn apply(&mut self, cx: &mut Cx);
    fn changed(&mut self, _: &mut Cx) {}
    fn answered(&mut self, _: &Answer, _: &mut Cx) {}
    fn wakes(&self) -> Option<Duration> {
        None
    }
    fn tick(&mut self, _: &mut Cx) {}
}

pub struct Properties {
    pages: Box<dyn Pages>,
    tab: usize,
}

impl Properties {
    pub fn new(pages: Box<dyn Pages>) -> Self {
        Self { pages, tab: 0 }
    }
}

/// Esquina de la página en la ventana.
const PAGE: (f32, f32) = (9.0, 56.0);
pub const PAGE_WIDTH: f32 = 384.0;

/// Una página con sus pestañas arriba. Cada una es un control `tab` con su número.
pub fn tabs(ui: &mut Ui, names: Vec<String>, tab: usize, page: Rect) {
    ui.draw(page, art::page(page.width, page.height));
    let mut x = page.x + 2.0;
    let mut chosen = None;
    for (index, text) in names.into_iter().enumerate() {
        let wide = ui.text_width(&text, false) + 12.0;
        let selected = index == tab;
        let kind = Kind::Tab { text, selected };
        let id = Id("tab", index as u32);
        if selected {
            // Va al final: tapa a las de al lado y al borde de la página.
            chosen = Some((id, Rect::new(x - 2.0, page.y - 20.0, wide + 3.0, 21.0), kind));
        } else {
            ui.add(id, Rect::new(x, page.y - 18.0, wide, 18.0), kind);
        }
        x += wide + 1.0;
    }
    if let Some((id, rect, kind)) = chosen {
        ui.add(id, rect, kind);
    }
}

impl View for Properties {
    fn title(&self, texts: &Texts) -> String {
        let name = texts.get(self.pages.applet().text()).to_owned();
        texts.with("dialog.properties", &name)
    }

    fn size(&self) -> (u32, u32) {
        (404, self.pages.height())
    }

    fn needs(&self) -> &'static [Need] {
        self.pages.needs()
    }

    fn applet(&self) -> Option<Applet> {
        Some(self.pages.applet())
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let tabs = self.pages.tabs(cx);
        self.tab = self.tab.min(tabs.len().saturating_sub(1));
        let page = Rect::new(PAGE.0, PAGE.1, PAGE_WIDTH + 2.0, height - PAGE.1 - 40.0);
        let names = tabs.iter().map(|name| cx.texts.get(name).to_owned()).collect();
        self::tabs(ui, names, self.tab, page);
        if let Some(tab) = tabs.get(self.tab) {
            ui.at(PAGE);
            self.pages.page(tab, ui, cx);
            ui.at((0.0, 0.0));
            ui.enable(true);
        }
        let y = height - 33.0;
        ui.default_button("ok", width - 246.0, y, 75.0, cx.t("dialog.ok"));
        ui.button("cancel", width - 165.0, y, 75.0, cx.t("dialog.cancel"));
        ui.enable(self.pages.is_dirty(cx));
        ui.button("apply", width - 84.0, y, 75.0, cx.t("dialog.apply"));
        ui.enable(true);
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match id.0 {
            "tab" => {
                self.tab = id.1 as usize;
                if let Some(tab) = self.pages.tabs(cx).get(self.tab) {
                    self.pages.opened(tab, cx);
                }
            }
            "ok" => {
                if self.pages.is_dirty(cx) {
                    self.pages.apply(cx);
                }
                cx.act(Action::Close);
            }
            "cancel" => cx.act(Action::Close),
            "apply" => self.pages.apply(cx),
            _ => self.pages.event(id, value, cx),
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.pages.changed(cx);
    }

    fn answered(&mut self, answer: &Answer, cx: &mut Cx) {
        self.pages.answered(answer, cx);
    }

    fn wakes(&self) -> Option<Duration> {
        self.pages.wakes()
    }

    fn tick(&mut self, cx: &mut Cx) {
        self.pages.tick(cx);
    }
}

/// Aviso con un botón.
pub struct Message {
    pub title: String,
    pub text: String,
    /// Nombre estándar de su ícono.
    pub icon: &'static str,
    /// Sigue abierto aunque se cierre la ventana que lo abrió.
    pub stays: bool,
}

impl Message {
    pub fn error(cx: &Cx, text: String) -> Box<Self> {
        Box::new(Self {
            title: cx.t("dialog.error").to_owned(),
            text,
            icon: "dialog-warning",
            stays: false,
        })
    }

    /// Algo que conviene leer aunque se haya aceptado y cerrado el applet.
    pub fn notice(title: &str, text: &str) -> Box<Self> {
        Box::new(Self {
            title: title.to_owned(),
            text: text.to_owned(),
            icon: "dialog-information",
            stays: true,
        })
    }
}

impl View for Message {
    fn title(&self, _: &Texts) -> String {
        self.title.clone()
    }

    fn size(&self) -> (u32, u32) {
        (380, 150)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&[self.icon], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        ui.paragraph(62.0, 42.0, width - 80.0, 4, &self.text);
        let x = ((width - 75.0) / 2.0).floor();
        ui.default_button("cancel", x, height - 35.0, 75.0, cx.t("dialog.ok"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        if id.0 == "cancel" {
            cx.act(Action::Close);
        }
    }

    fn outlives_parent(&self) -> bool {
        self.stays
    }
}

/// Pregunta si los monitores quedan como se probaron. Si nadie contesta, vuelven solos: el
/// compositor cuenta el mismo tiempo, así que también pasa si este programa se corta.
pub struct KeepScreens {
    left: u64,
}

impl KeepScreens {
    pub fn new() -> Self {
        Self {
            left: wlwm_ipc::TRIAL,
        }
    }
}

impl View for KeepScreens {
    fn title(&self, texts: &Texts) -> String {
        texts.get("screens.keep_title").to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (380, 158)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&["dialog-question"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        ui.paragraph(62.0, 42.0, width - 80.0, 3, cx.t("screens.keep"));
        let left = cx.texts.with("screens.back_in", &self.left.to_string());
        ui.text(62.0, 92.0, width - 80.0, &left);
        let (y, middle) = (height - 35.0, width / 2.0);
        ui.button("keep", middle - 80.0, y, 75.0, cx.t("dialog.yes"));
        // Volver es lo seguro: es lo que hace Intro.
        ui.default_button("cancel", middle + 5.0, y, 75.0, cx.t("dialog.no"));
    }

    fn event(&mut self, id: Id, _: Value, cx: &mut Cx) {
        let keep = match id.0 {
            "keep" => true,
            "cancel" => false,
            _ => return,
        };
        cx.act(Action::Answer(Answer::KeepScreens(keep)));
        cx.act(Action::Close);
    }

    /// Con Aceptar se cierra el applet, y la pregunta queda.
    fn outlives_parent(&self) -> bool {
        true
    }

    fn wakes(&self) -> Option<Duration> {
        Some(Duration::from_secs(1))
    }

    fn tick(&mut self, cx: &mut Cx) {
        self.left = self.left.saturating_sub(1);
        if self.left == 0 {
            self.event("cancel".into(), Value::Press, cx);
        }
    }
}

/// Pide la contraseña de una red inalámbrica.
pub struct Password {
    pub network: String,
    pub name: String,
    pub text: String,
    /// La anterior no sirvió.
    pub failed: bool,
}

/// Mínimo que admite WPA.
const SHORTEST: usize = 8;

impl View for Password {
    fn title(&self, _: &Texts) -> String {
        self.name.clone()
    }

    fn size(&self) -> (u32, u32) {
        (380, 168)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        let icon = ui.icons.find(&["network-wireless"], None, 32, ui.scale);
        ui.image(Rect::new(16.0, 42.0, 32.0, 32.0), icon);
        let text = if self.failed {
            cx.t("network.wrong_password")
        } else {
            cx.t("network.needs_password")
        };
        ui.paragraph(62.0, 40.0, width - 80.0, 2, text);
        ui.text(62.0, 78.0, 90.0, cx.t("network.password"));
        ui.field("password", 62.0, 94.0, width - 80.0, &self.text, true);
        let y = height - 35.0;
        ui.enable(self.text.chars().count() >= SHORTEST);
        ui.default_button("connect", width - 172.0, y, 75.0, cx.t("network.connect"));
        ui.enable(true);
        ui.button("cancel", width - 91.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("password", Value::Text(text)) => self.text = text,
            ("connect", _) => {
                let password = std::mem::take(&mut self.text);
                cx.act(Action::Answer(Answer::Password(self.network.clone(), password)));
                cx.act(Action::Close);
            }
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }
}

/// Elige una imagen, un archivo o una carpeta recorriendo las carpetas.
pub struct Chooser {
    wanted: Listing,
    folder: PathBuf,
    selected: Option<usize>,
}

impl Chooser {
    /// De imágenes.
    pub fn new(folder: PathBuf, cx: &mut Cx) -> Box<Self> {
        Self::listing(Listing::Pictures, folder, cx)
    }

    pub fn listing(wanted: Listing, folder: PathBuf, cx: &mut Cx) -> Box<Self> {
        cx.act(Action::Ask(Request::Folder(folder.clone(), wanted)));
        Box::new(Self {
            wanted,
            folder,
            selected: None,
        })
    }

    /// Lo elegido: una carpeta o un archivo, y si es una carpeta.
    fn pick(&self, index: usize, cx: &Cx) -> Option<(PathBuf, bool)> {
        let folder = cx.data.folder.ready()?;
        let folders = folder.folders.len();
        let name = folder
            .folders
            .get(index)
            .or_else(|| folder.files.get(index.checked_sub(folders)?))?;
        Some((folder.path.join(name), index < folders))
    }

    fn enter(&mut self, folder: PathBuf, cx: &mut Cx) {
        self.selected = None;
        self.folder.clone_from(&folder);
        cx.act(Action::Ask(Request::Folder(folder, self.wanted)));
        cx.act(Action::Reveal("files".into(), 0));
    }

    fn accept(&mut self, index: Option<usize>, cx: &mut Cx) {
        match index.and_then(|index| self.pick(index, cx)) {
            Some((path, true)) => self.enter(path, cx),
            Some((path, false)) => {
                cx.act(Action::Answer(Answer::Path(path)));
                cx.act(Action::Close);
            }
            None => {}
        }
    }
}

impl View for Chooser {
    fn title(&self, texts: &Texts) -> String {
        let title = match self.wanted {
            Listing::Pictures => "chooser.title",
            Listing::Everything => "chooser.any_title",
            Listing::Folders => "chooser.folder_title",
        };
        texts.get(title).to_owned()
    }

    fn size(&self) -> (u32, u32) {
        (460, 360)
    }

    fn build(&mut self, ui: &mut Ui, (width, height): (f32, f32), cx: &Cx) {
        ui.text(14.0, 43.0, 60.0, cx.t("chooser.look_in"));
        let path = self.folder.to_string_lossy();
        let area = Rect::new(76.0, 40.0, width - 190.0, 21.0);
        ui.fill(area, color::FIELD_BORDER);
        let inner = Rect::new(area.x + 1.0, area.y + 1.0, area.width - 2.0, area.height - 2.0);
        ui.fill(inner, color::WHITE);
        ui.label(
            Rect::new(area.x + 5.0, area.y + 1.0, area.width - 10.0, 19.0),
            label(path, color::BLACK),
        );
        ui.enable(self.folder.parent().is_some());
        ui.button("parent", width - 104.0, 39.0, 90.0, cx.t("chooser.up"));
        ui.enable(true);
        let mut rows = Vec::new();
        if let Found::Ready(folder) = &cx.data.folder {
            let file = match self.wanted {
                Listing::Pictures => "image-x-generic",
                _ => "text-x-generic",
            };
            let names = [(&folder.folders, "folder"), (&folder.files, file)];
            for (names, icon) in names {
                let icon = ui.icons.find(&[icon], None, 16, ui.scale);
                rows.extend(names.iter().map(|name| Row {
                    icon: icon.clone(),
                    ..Row::new(name)
                }));
            }
        }
        let empty = rows.is_empty();
        let list = List {
            rows: rows.into(),
            selected: self.selected,
            ..List::default()
        };
        let area = Rect::new(14.0, 70.0, width - 28.0, height - 116.0);
        ui.list("files", area, list);
        if empty {
            let text = match self.wanted {
                Listing::Pictures => "chooser.empty",
                _ => "chooser.nothing",
            };
            let text = label(cx.t(text), color::DISABLED);
            ui.label(Rect::new(area.x + 8.0, area.y + 6.0, 300.0, 15.0), text);
        }
        let y = height - 35.0;
        if self.wanted != Listing::Pictures {
            ui.button("this", 14.0, y, 130.0, cx.t("chooser.this_folder"));
        }
        ui.enable(self.selected.is_some());
        ui.default_button("open", width - 170.0, y, 75.0, cx.t("chooser.open"));
        ui.enable(true);
        ui.button("cancel", width - 89.0, y, 75.0, cx.t("dialog.cancel"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("files", Value::Pick(index)) => self.selected = Some(index),
            ("files", Value::Open(index)) => self.accept(Some(index), cx),
            ("open", _) => self.accept(self.selected, cx),
            ("this", _) => {
                // La que se ve, que no es la pedida si esa no existe.
                let shown = cx.data.folder.ready().map(|folder| folder.path.clone());
                let folder = shown.unwrap_or_else(|| self.folder.clone());
                cx.act(Action::Answer(Answer::Path(folder)));
                cx.act(Action::Close);
            }
            ("parent", _) => {
                if let Some(parent) = self.folder.parent().map(PathBuf::from) {
                    self.enter(parent, cx);
                }
            }
            ("cancel", _) => cx.act(Action::Close),
            _ => {}
        }
    }

    fn changed(&mut self, cx: &mut Cx) {
        if let Some(folder) = cx.data.folder.ready() {
            self.folder.clone_from(&folder.path);
        }
    }
}

/// Monitor con una vista previa adentro, centrado en la página. `screen` es de 173 por 121.
pub fn monitor(ui: &mut Ui, y: f32, screen: crate::control::Element) {
    let x = ((PAGE_WIDTH - 196.0) / 2.0).floor();
    ui.draw(Rect::new(x, y, 196.0, 172.0), art::monitor());
    ui.add(
        "",
        Rect::new(x + 11.5, y + 11.5, 173.0, 121.0),
        Kind::Element(Node::scroll(screen, 0.0)),
    );
}

/// Aviso en medio de una página cuando falta un servicio o todavía no contestó.
pub fn missing<T>(ui: &mut Ui, found: &Found<T>, waiting: &str, missing: &str) {
    let text = match found {
        Found::Ready(_) => return,
        Found::Missing => missing,
        _ => waiting,
    };
    let icon = ui.icons.find(&["dialog-information"], None, 32, ui.scale);
    ui.image(Rect::new(20.0, 24.0, 32.0, 32.0), icon);
    let label = Label::new(text, color::BLACK).lines(4);
    ui.label(Rect::new(66.0, 24.0, PAGE_WIDTH - 90.0, 60.0), label);
}
