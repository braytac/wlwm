//! Ventana principal: menús, barras, panel azul y las dos vistas de los applets.

use wlwm_ui::{Label, Node, Rect};

use crate::{
    applets::{Applet, Category},
    art::{self, color},
    control::{BAR, Face, Id, Kind, MenuItem, Ui, Value, label},
    data::{Data, Need},
    dialogs::Message,
    frame::line,
    i18n::Texts,
    view::{Action, Cx, View},
    worker::Request,
};

/// Ícono propio de la ventana.
const ICON: &str = include_str!("../icons/control.svg");
const VIEWS: &str = include_str!("../icons/views.svg");

/// Medidas de las capturas.
const MENU: f32 = 23.0;
const TOOLS: f32 = 39.0;
const ADDRESS: f32 = 24.0;
const SIDEBAR: f32 = 211.0;
const BOX: f32 = 185.0;
const HEADER: f32 = 25.0;
/// Una categoría y un ícono de la vista clásica.
const CATEGORY: (f32, f32) = (217.0, 62.0);
const CELL: f32 = 75.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Home,
    Category(Category),
}

impl Place {
    fn all() -> impl Iterator<Item = Self> {
        let inside = Category::ALL
            .into_iter()
            .filter(|category| category.only().is_none());
        std::iter::once(Self::Home).chain(inside.map(Self::Category))
    }

    fn name(self, texts: &Texts) -> String {
        match self {
            Self::Home => texts.get("panel.title").to_owned(),
            Self::Category(category) => texts.get(category.text()).to_owned(),
        }
    }
}

pub struct Panel {
    classic: bool,
    history: Vec<Place>,
    at: usize,
    /// Cajas plegadas del panel azul.
    folded: [bool; 2],
    address: String,
    offset: f32,
}

/// Qué abre cada enlace del panel azul.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Switch,
    Store,
    Home,
    Applet(Applet),
}

impl Panel {
    pub fn new(classic: bool, texts: &Texts) -> Self {
        Self {
            classic,
            history: vec![Place::Home],
            at: 0,
            folded: [false; 2],
            address: Place::Home.name(texts),
            offset: 0.0,
        }
    }

    fn place(&self) -> Place {
        self.history.get(self.at).copied().unwrap_or(Place::Home)
    }

    fn go(&mut self, place: Place, texts: &Texts) {
        if place != self.place() {
            self.history.truncate(self.at + 1);
            self.history.push(place);
            self.at = self.history.len() - 1;
        }
        self.arrived(texts);
    }

    fn arrived(&mut self, texts: &Texts) {
        self.offset = 0.0;
        self.address = self.place().name(texts);
    }

    fn show(&mut self, classic: bool, cx: &mut Cx) {
        if self.classic != classic {
            self.classic = classic;
            self.offset = 0.0;
            cx.act(Action::Ask(Request::Remember(classic)));
        }
        if classic {
            self.go(Place::Home, cx.texts);
        }
    }

    fn links(&self, cx: &Cx) -> [Vec<Link>; 2] {
        let mut also = Vec::new();
        if cx
            .data
            .programs
            .ready()
            .is_some_and(|programs| programs.store.is_some())
        {
            also.push(Link::Store);
        }
        also.push(Link::Home);
        if let Place::Category(category) = self.place() {
            let near = match category {
                Category::Look => [Applet::System, Applet::Mouse],
                Category::Programs => [Applet::System, Applet::Taskbar],
                Category::Hardware => [Applet::Display, Applet::Sound],
                _ => [Applet::Display, Applet::Startup],
            };
            also.extend(near.map(Link::Applet));
        } else {
            also.push(Link::Applet(Applet::System));
        }
        [vec![Link::Switch], also]
    }

    fn follow(&mut self, link: Link, cx: &mut Cx) {
        match link {
            Link::Switch => self.show(!self.classic, cx),
            Link::Store => {
                let programs = cx.data.programs.ready();
                if let Some(store) = programs.and_then(|programs| programs.store.clone()) {
                    cx.act(Action::Launch(store));
                }
            }
            Link::Home => cx.act(Action::Typed("~".into())),
            Link::Applet(applet) => cx.act(Action::Open(applet)),
        }
    }

    /// Abre lo que dice la barra de dirección: un lugar, un applet, o un archivo o página.
    fn typed(&mut self, cx: &mut Cx) {
        let text = self.address.trim().to_owned();
        let same = |name: &str| name.to_lowercase() == text.to_lowercase();
        if text.is_empty() {
            self.arrived(cx.texts);
        } else if let Some(place) = Place::all().find(|place| same(&place.name(cx.texts))) {
            self.go(place, cx.texts);
        } else if let Some(applet) = Applet::ALL
            .into_iter()
            .find(|applet| applet.is_available(cx.data) && same(cx.texts.get(applet.text())))
        {
            cx.act(Action::Open(applet));
            self.arrived(cx.texts);
        } else {
            cx.act(Action::Typed(text));
        }
    }

    fn view_items(&self, texts: &Texts) -> Vec<MenuItem> {
        let item = |name: &str, mark| MenuItem {
            text: texts.get(name).to_owned(),
            mark,
            disabled: false,
        };
        vec![
            item("panel.by_category", !self.classic),
            item("panel.classic", self.classic),
        ]
    }

    fn build_bars(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        let (x, y, width) = (area.x, area.y, area.width);
        let chrome = Rect::new(x, y, width, MENU + TOOLS + ADDRESS);
        ui.draw(chrome, art::chrome(chrome.width, chrome.height));
        line(ui, x, y + MENU - 1.0, width, color::LINE);
        line(ui, x, y + MENU + TOOLS, width, color::LINE);

        let item = |name: &str, disabled| MenuItem {
            text: cx.texts.get(name).to_owned(),
            mark: false,
            disabled,
        };
        let mut view = self.view_items(cx.texts);
        view.extend([
            item("panel.back", self.at == 0),
            item("panel.forward", self.at + 1 >= self.history.len()),
            item("panel.up", self.place() == Place::Home),
        ]);
        let menus = [
            ("menu-file", "panel.file", vec![item("panel.close", false)]),
            ("menu-view", "panel.view", view),
            ("menu-help", "panel.help", vec![item("panel.about", false)]),
        ];
        let mut left = x + 2.0;
        for (id, name, items) in menus {
            let title = cx.texts.get(name).to_owned();
            let wide = ui.text_width(&title, false) + 14.0;
            let rect = Rect::new(left, y + 1.0, wide, MENU - 3.0);
            ui.menu(id, rect, Face::Title(title), items);
            left += wide;
        }
        // En XP acá va su logotipo.
        let corner = Rect::new(x + width - 39.0, y, 39.0, MENU - 1.0);
        ui.fill(corner, color::WHITE);
        ui.fill(Rect::new(corner.x - 1.0, y, 1.0, MENU - 1.0), color::LINE);
        let icon = ui.icons.find(&[], Some(ICON), 16, ui.scale);
        ui.image(Rect::new(corner.x + 11.0, y + 3.0, 16.0, 16.0), icon);

        let top = y + MENU + 3.0;
        let scale = ui.scale;
        let back = self.at > 0;
        let forward = self.at + 1 < self.history.len();
        let text = cx.texts.get("panel.back").to_owned();
        let wide = 38.0 + ui.text_width(&text, false);
        let icon = ui
            .icons
            .drawing((24.0, 24.0), scale, art::travel(true, back, false));
        ui.enable(back);
        ui.add(
            "back",
            Rect::new(x + 5.0, top, wide, 34.0),
            Kind::Tool { icon, text },
        );
        let left = x + 5.0 + wide + 8.0;
        let icon = ui
            .icons
            .drawing((24.0, 24.0), scale, art::travel(false, forward, false));
        ui.enable(forward);
        let text = String::new();
        ui.add(
            "forward",
            Rect::new(left, top, 32.0, 34.0),
            Kind::Tool { icon, text },
        );
        ui.enable(self.place() != Place::Home);
        let icon = ui.icons.find(&["go-up"], None, 24, scale);
        let text = String::new();
        ui.add(
            "up",
            Rect::new(left + 42.0, top, 32.0, 34.0),
            Kind::Tool { icon, text },
        );
        ui.enable(true);
        ui.fill(Rect::new(left + 80.0, top, 1.0, 34.0), color::TOOLBAR_LINE);
        ui.fill(Rect::new(left + 81.0, top, 1.0, 34.0), color::WHITE);
        let icon = ui.icons.find(&[], Some(VIEWS), 24, scale);
        let items = self.view_items(cx.texts);
        let rect = Rect::new(left + 88.0, top, 42.0, 34.0);
        ui.menu("views", rect, Face::Tool(icon), items);

        let top = y + MENU + TOOLS + 2.0;
        let name = cx.texts.get("panel.address").to_owned();
        let wide = ui.text_width(&name, false);
        ui.label(
            Rect::new(x + 5.0, top + 3.0, wide + 2.0, 15.0),
            label(name, color::DISABLED),
        );
        let go = cx.texts.get("panel.go").to_owned();
        let go_width = ui.text_width(&go, false) + 34.0;
        let left = x + wide + 11.0;
        let field = Rect::new(left, top, x + width - go_width - left - 4.0, 22.0);
        ui.fill(field, color::FIELD_BORDER);
        let inner = Rect::new(field.x + 1.0, top + 1.0, field.width - 2.0, 20.0);
        ui.fill(inner, color::WHITE);
        let icon = ui.icons.find(&[], Some(ICON), 16, scale);
        ui.image(Rect::new(field.x + 3.0, top + 3.0, 16.0, 16.0), icon);
        let kind = Kind::Field {
            text: self.address.clone(),
            password: false,
            bare: true,
        };
        ui.add(
            "address",
            Rect::new(field.x + 19.0, top, field.width - 38.0, 22.0),
            kind,
        );
        let places = Place::all().map(|place| MenuItem {
            text: place.name(cx.texts),
            mark: place == self.place(),
            disabled: false,
        });
        let arrow = Rect::new(field.x + field.width - 18.0, top + 1.0, 17.0, 20.0);
        ui.menu("places", arrow, Face::Drop, places.collect());
        let button = Rect::new(field.x + field.width + 5.0, top + 1.0, go_width - 2.0, 19.0);
        ui.draw(Rect::new(button.x, button.y, 19.0, 19.0), art::go());
        ui.add(
            "go",
            button,
            Kind::Link {
                icon: None,
                text: String::new(),
                color: color::BLACK,
            },
        );
        ui.label(
            Rect::new(button.x + 24.0, top + 3.0, go_width - 26.0, 15.0),
            label(go, color::BLACK),
        );
    }

    fn build_sidebar(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        ui.fill(Rect::new(area.x, area.y, 1.0, area.height), color::WHITE);
        let back = Rect::new(area.x + 1.0, area.y, area.width - 1.0, area.height);
        ui.draw(back, art::sidebar(back.width, back.height));
        ui.clip(Some(area));
        let x = area.x + 13.0;
        let mut y = area.y + 19.0;
        let titles = ["panel.title", "panel.see_also"];
        for (index, (links, title)) in self.links(cx).into_iter().zip(titles).enumerate() {
            let main = index == 0;
            let open = !self.folded[index];
            let kind = Kind::Fold {
                text: cx.texts.get(title).to_owned(),
                open,
                main,
            };
            ui.add(Id("fold", index as u32), Rect::new(x, y, BOX, HEADER), kind);
            if main {
                let icon = ui.icons.find(&[], Some(ICON), 32, ui.scale);
                ui.image(Rect::new(x - 1.0, y - 8.0, 32.0, 32.0), icon);
            }
            y += HEADER;
            if open {
                let links: Vec<_> = links
                    .into_iter()
                    .map(|link| {
                        let (names, own, text): (&[&str], _, _) = match link {
                            Link::Switch => {
                                let name = if self.classic {
                                    "panel.to_category"
                                } else {
                                    "panel.to_classic"
                                };
                                (&[], Some(ICON), name)
                            }
                            Link::Store => (&["system-software-install"], None, "panel.store"),
                            Link::Home => (&["user-home", "folder"], None, "panel.home"),
                            Link::Applet(applet) => (applet.icons(), None, applet.text()),
                        };
                        let icon = ui.icons.find(names, own, 16, ui.scale);
                        let text = cx.t(text);
                        let height = ui.link_height(BOX - 16.0, icon.is_some(), text);
                        (icon, text, height)
                    })
                    .collect();
                let height = 17.0 + links.iter().map(|(_, _, height)| height + 4.0).sum::<f32>();
                ui.fill(Rect::new(x, y, BOX, height), color::WHITE);
                let paper = if main { color::BOX } else { color::BOX_SECOND };
                ui.fill(Rect::new(x + 1.0, y, BOX - 2.0, height - 1.0), paper);
                let mut top = y + 10.0;
                for (row, (icon, text, height)) in links.into_iter().enumerate() {
                    let id = Id(if main { "switch" } else { "also" }, row as u32);
                    ui.link(id, x + 12.0, top, BOX - 16.0, icon, text);
                    top += height + 4.0;
                }
                y += height;
            }
            y += 15.0;
        }
        ui.clip(None);
    }

    fn build_categories(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        ui.fill(area, color::CATEGORY);
        // Marca de agua, como la de XP pero con el ícono propio.
        let faded = ICON.replacen("<defs>", r#"<g opacity=".07"><defs>"#, 1);
        let faded = faded.replacen("</svg>", "</g>", 1);
        let faded = faded.split_once('>').map_or(String::new(), |(_, body)| {
            format!(r#"<g transform="scale(6)">{body}</g>"#)
        });
        let mark = Rect::new(
            area.x + area.width - 270.0,
            area.y + area.height - 290.0,
            288.0,
            288.0,
        );
        ui.clip(Some(area));
        ui.draw(mark, faded);

        let title = |text: &str, size| {
            let mut title = Label::new(text, color::CATEGORY_TITLE).size(size);
            title.bold = true;
            title
        };
        let mut tiles: Vec<(Id, &[&str], &str)> = Vec::new();
        let mut top = area.y + 69.0 - self.offset;
        match self.place() {
            Place::Home => {
                ui.label(
                    Rect::new(
                        area.x + 24.0,
                        area.y + 22.0 - self.offset,
                        area.width - 30.0,
                        32.0,
                    ),
                    title(cx.t("panel.pick"), 23),
                );
                for (index, category) in Category::ALL.into_iter().enumerate() {
                    tiles.push((Id("category", index as u32), category.icons(), category.text()));
                }
            }
            Place::Category(category) => {
                let name = cx.texts.get(category.text());
                let icon = ui.icons.find(category.icons(), None, 48, ui.scale);
                ui.image(
                    Rect::new(area.x + 21.0, area.y + 12.0 - self.offset, 48.0, 48.0),
                    icon,
                );
                ui.label(
                    Rect::new(
                        area.x + 78.0,
                        area.y + 20.0 - self.offset,
                        area.width - 84.0,
                        32.0,
                    ),
                    title(name, 23),
                );
                ui.label(
                    Rect::new(
                        area.x + 24.0,
                        area.y + 74.0 - self.offset,
                        area.width - 30.0,
                        20.0,
                    ),
                    title(cx.t("panel.pick_icon"), 15),
                );
                top += 36.0;
                for applet in category
                    .applets()
                    .iter()
                    .filter(|applet| applet.is_available(cx.data))
                {
                    tiles.push((applet.id(), applet.icons(), applet.text()));
                }
            }
        }
        let columns = ((area.width - 21.0) / CATEGORY.0).max(1.0) as usize;
        for (index, (id, names, text)) in tiles.into_iter().enumerate() {
            let x = area.x + 21.0 + CATEGORY.0 * (index % columns) as f32;
            let y = top + CATEGORY.1 * (index / columns) as f32;
            let icon = ui.icons.find(names, None, 48, ui.scale);
            let text = cx.texts.get(text).to_owned();
            ui.add(
                id,
                Rect::new(x, y, CATEGORY.0 - 8.0, 48.0),
                Kind::Category { icon, text },
            );
        }
        ui.clip(None);
    }

    fn build_classic(&self, ui: &mut Ui, area: Rect, cx: &Cx) {
        ui.fill(area, color::WHITE);
        ui.clip(Some(area));
        let columns = (area.width / CELL).max(1.0) as usize;
        for (index, applet) in sorted(cx).into_iter().enumerate() {
            let x = area.x + CELL * (index % columns) as f32;
            let y = area.y + 5.0 + CELL * (index / columns) as f32 - self.offset;
            let icon = ui.icons.find(applet.icons(), None, 32, ui.scale);
            let text = cx.texts.get(applet.text()).to_owned();
            ui.add(
                applet.id(),
                Rect::new(x + 1.0, y, CELL - 2.0, 68.0),
                Kind::Icon { icon, text },
            );
        }
        ui.clip(None);
    }

    /// Alto de lo que muestra la vista con `width` de lugar.
    fn content(&self, width: f32, data: &Data) -> f32 {
        let available = |applets: &[Applet]| {
            let found = applets.iter().filter(|applet| applet.is_available(data));
            found.count()
        };
        let rows = |count: usize, columns: f32| count.div_ceil(columns.max(1.0) as usize) as f32;
        if self.classic {
            return 10.0 + CELL * rows(available(&Applet::ALL), (width / CELL).floor());
        }
        let columns = ((width - 21.0) / CATEGORY.0).floor();
        match self.place() {
            Place::Home => 69.0 + CATEGORY.1 * rows(Category::ALL.len(), columns),
            Place::Category(category) => 105.0 + CATEGORY.1 * rows(available(category.applets()), columns),
        }
    }
}

/// En la vista clásica van por orden alfabético.
fn sorted(cx: &Cx) -> Vec<Applet> {
    let mut all = Applet::ALL.to_vec();
    all.retain(|applet| applet.is_available(cx.data));
    all.sort_by_key(|applet| cx.texts.get(applet.text()).to_lowercase());
    all
}

impl View for Panel {
    fn title(&self, texts: &Texts) -> String {
        self.place().name(texts)
    }

    fn size(&self) -> (u32, u32) {
        (676, 479)
    }

    fn is_main(&self) -> bool {
        true
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Programs]
    }

    fn build(&mut self, ui: &mut Ui, size: (f32, f32), cx: &Cx) {
        let area = Rect::new(0.0, 0.0, size.0, size.1);
        self.build_bars(ui, area, cx);
        let top = area.y + MENU + TOOLS + ADDRESS;
        let height = area.y + area.height - top;
        self.build_sidebar(ui, Rect::new(area.x, top, SIDEBAR, height), cx);
        let mut view = Rect::new(area.x + SIDEBAR, top, area.width - SIDEBAR, height);
        let mut content = self.content(view.width, cx.data);
        if content > view.height {
            view.width -= BAR;
            content = self.content(view.width, cx.data);
        }
        self.offset = self.offset.clamp(0.0, (content - view.height).max(0.0));
        if self.classic {
            self.build_classic(ui, view, cx);
        } else {
            self.build_categories(ui, view, cx);
        }
        if content > view.height {
            let bar = Rect::new(view.x + view.width, view.y, BAR, view.height);
            let kind = Kind::Scroll {
                offset: self.offset,
                content,
            };
            ui.add("scroll", bar, kind);
        } else if view.width + SIDEBAR < area.width {
            // Sin la barra ya entra todo: queda su lugar.
            let rest = Rect::new(view.x + view.width, view.y, BAR, view.height);
            ui.add("", rest, Kind::Element(Node::space(0.0, 0.0)));
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let texts = cx.texts;
        let up = Place::Home;
        match (id.0, value) {
            ("menu-file", Value::Pick(_)) => cx.act(Action::Close),
            ("menu-view", Value::Pick(row)) => match row {
                0 | 1 => self.show(row == 1, cx),
                2 => self.event("back".into(), Value::Press, cx),
                3 => self.event("forward".into(), Value::Press, cx),
                _ => self.go(up, texts),
            },
            ("menu-help", Value::Pick(_)) => cx.act(Action::Show(Box::new(Message {
                stays: false,
                title: cx.t("panel.about").to_owned(),
                text: texts.with("panel.about_text", env!("CARGO_PKG_VERSION")),
                icon: "dialog-information",
            }))),
            ("views", Value::Pick(row)) => self.show(row == 1, cx),
            ("back", _) if self.at > 0 => {
                self.at -= 1;
                self.arrived(texts);
            }
            ("forward", _) if self.at + 1 < self.history.len() => {
                self.at += 1;
                self.arrived(texts);
            }
            ("up", _) => self.go(up, texts),
            ("places", Value::Pick(row)) => {
                if let Some(place) = Place::all().nth(row) {
                    self.go(place, texts);
                }
            }
            ("address", Value::Text(text)) => self.address = text,
            ("address" | "go", _) => self.typed(cx),
            ("fold", _) => {
                if let Some(folded) = self.folded.get_mut(id.1 as usize) {
                    *folded = !*folded;
                }
            }
            ("switch" | "also", _) => {
                let [first, second] = self.links(cx);
                let links = if id.0 == "switch" { first } else { second };
                if let Some(link) = links.get(id.1 as usize) {
                    self.follow(*link, cx);
                }
            }
            ("category", _) => {
                if let Some(category) = Category::ALL.get(id.1 as usize) {
                    match category.only() {
                        Some(applet) => cx.act(Action::Open(applet)),
                        None => self.go(Place::Category(*category), texts),
                    }
                }
            }
            ("applet", _) => {
                if let Some(applet) = Applet::ALL.get(id.1 as usize) {
                    cx.act(Action::Open(*applet));
                }
            }
            ("scroll", Value::Number(offset)) => self.offset = offset as f32,
            _ => {}
        }
    }
}
