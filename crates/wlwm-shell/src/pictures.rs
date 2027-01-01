//! Compara la barra y los menús con imágenes guardadas, en claro y oscuro.
//!
//! Van sin textos, que cambian con las fuentes instaladas, y con un cuadrado como ícono. Si el
//! cambio es a propósito, `WLWM_UPDATE_IMAGES=1 cargo test -p wlwm-shell` las vuelve a guardar.

use std::path::Path;

use wlwm_config::{ProgramList, Taskbar};
use wlwm_theme::{Color, Mode, Skin, TrayLayout};
use wlwm_ui::{Fonts, Image, Node, Region, Scene};

use crate::{
    audio::{Audio, Output, Stream},
    bar,
    bus::{
        battery::{self, Battery},
        bluetooth::{Bluetooth, Device},
        network::{Link, Network, Point, Security, Wifi},
        power::Power,
        tray::Icon,
    },
    catalog::{Catalog, Category},
    flyout::{Flyout, Kind, Page},
    i18n::Texts,
    images::{Images, LOGO, Symbol},
    menu::{Item, Menu},
    notices::{self, Display},
    recent::Recent,
    start::{self, StartMsg},
    store::{Group, Store, Tile, TileSize},
    system::{Keyboard, Saved, System},
    tasks::{Task, Window},
    testing::{catalog, notice, tray_item},
    view::{Ctx, Msg, User},
};

/// Un equipo con todo, y con programas en la bandeja.
fn full_system() -> System {
    let point = |name: &str, strength, link| Point::sample(name, strength, Security::Password, link);
    let device = |name: &str, connected| Device {
        id: name.into(),
        name: name.into(),
        connected,
        battery: connected.then_some(80),
    };
    let output = |name: &str, in_use| Output {
        id: name.into(),
        name: name.into(),
        in_use,
    };
    let mut notices = vec![notice(3, "Con botones"), notice(2, "Con foto"), notice(1, "Sola")];
    notices[0].actions = vec![("a".into(), "Sí".into()), ("b".into(), "No".into())];
    notices[1].body = "Texto".into();
    notices[1].picture = Icon::Name {
        name: "foto".into(),
        folder: None,
    };
    System {
        audio: Some(Audio {
            percent: 40,
            muted: false,
            outputs: vec![output("Parlantes", true), output("Monitor", false)],
            streams: vec![Stream {
                id: 1,
                name: "Música".into(),
                icon: None,
                percent: 75,
            }],
        }),
        network: Some(Network {
            wired: None,
            wifi: Some(Wifi {
                enabled: true,
                points: vec![
                    point("Casa", 90, Link::Up),
                    point("Bar", 50, Link::Down),
                    point("Plaza", 20, Link::Down),
                ],
            }),
            limited: false,
        }),
        bluetooth: Some(Bluetooth {
            adapter: String::new(),
            enabled: true,
            devices: vec![device("Auriculares", true), device("Mouse", false)],
        }),
        battery: Some(Battery {
            percent: 60,
            state: battery::State::Discharging,
            minutes: Some(90),
        }),
        brightness: Some(70),
        keyboard: Keyboard {
            layouts: vec!["Spanish".into(), "English".into()],
            active: 0,
        },
        tray: ["uno", "dos", "tres"].map(tray_item).to_vec(),
        notices: notices
            .into_iter()
            .map(|notice| Saved { notice, time: 0 })
            .collect(),
        unread: true,
        power: vec![Power::SignOut, Power::ShutDown],
    }
}

/// Diferencia aceptada por canal: el redondeo de la CPU puede cambiar.
const TOLERANCE: u8 = 2;

struct Stage {
    skin: Skin,
    texts: Texts,
    catalog: Catalog,
    store: Store,
    images: Images,
    user: User,
    recent: Vec<Recent>,
    system: System,
    programs: ProgramList,
    show_recent: bool,
    /// El tema de íconos trae logotipo.
    logo: bool,
}

impl Stage {
    fn new(skin: &str, mode: Mode) -> Self {
        let mut skin = Skin::load(skin, mode, &[]).unwrap();
        // Transparentes: tampoco se ven los símbolos, que ya tienen su prueba.
        for color in [
            &mut skin.colors.taskbar_text,
            &mut skin.colors.taskbar_start,
            &mut skin.colors.panel_text,
            &mut skin.colors.panel_text_secondary,
            &mut skin.colors.tile_text,
            &mut skin.colors.menu_text,
            &mut skin.colors.panel_link,
            &mut skin.colors.accent_text,
            &mut skin.colors.menu_text_hover,
            &mut skin.colors.window_title_shadow,
            &mut skin.colors.start_places_text,
            &mut skin.colors.start_places_text_hover,
            &mut skin.colors.start_row_text_hover,
            &mut skin.colors.start_power_text,
        ] {
            *color = Color {
                a: 0,
                ..Color::rgb(0, 0, 0)
            };
        }
        let files: Vec<_> = ('a'..='l')
            .map(|c| (format!("{c}.desktop"), format!("Name={c}pp\nExec={c}\nIcon={c}")))
            .collect();
        let files: Vec<_> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let tile = |app: &str, size| Tile {
            app: format!("{app}.desktop"),
            size,
        };
        use TileSize::{Medium, Small, Wide};
        let group = |name: &str, tiles| Group {
            name: name.into(),
            tiles,
        };
        let store = Store {
            groups: vec![
                group(
                    "Uno",
                    vec![
                        tile("a", Medium),
                        tile("b", Wide),
                        tile("c", Medium),
                        tile("d", Medium),
                    ],
                ),
                group(
                    "Dos",
                    vec![
                        tile("e", Medium),
                        tile("f", Small),
                        tile("g", Small),
                        tile("h", Small),
                    ],
                ),
            ],
            ..Store::default()
        };
        // El ancho de estos botones sale de su texto.
        let mut texts = Texts::new("es", "es_AR");
        texts.start.all.clear();
        texts.start.more.clear();
        texts.notices.clear.clear();
        texts.notices.clear_long.clear();
        let mut images = Images::default();
        images.set_scale(1.0);
        Self {
            skin,
            texts,
            catalog: catalog(&files),
            store,
            images,
            user: User::default(),
            recent: vec![Recent {
                path: "/nota.txt".into(),
                icon: "text-plain".into(),
                used: 0,
            }],
            logo: false,
            system: System::default(),
            programs: ProgramList::All,
            show_recent: true,
        }
    }

    fn ctx(&mut self) -> Ctx<'_> {
        Ctx {
            skin: &self.skin,
            texts: &self.texts,
            catalog: &self.catalog,
            store: &self.store,
            images: &mut self.images,
            user: &self.user,
            recent: &self.recent,
            programs: self.programs,
            show_recent: self.show_recent,
            system: &self.system,
            now: 0,
            pointer: None,
        }
    }

    /// Dibuja `view` cuando ya tiene los íconos que pidió.
    fn check(
        &mut self,
        name: &str,
        size: (i32, i32),
        mut view: impl FnMut(&mut Ctx, &mut Fonts) -> Node<Msg>,
    ) {
        let mut fonts = Fonts::new(&self.skin.fonts);
        view(&mut self.ctx(), &mut fonts);
        for key in self.images.take_wanted() {
            if key.name == LOGO && !self.logo {
                continue;
            }
            let count = (key.pixels * key.pixels) as usize;
            let square = [0xe0, 0x70, 0x20, 0xff].repeat(count);
            let image = Image::from_rgba(square, key.pixels, key.pixels).unwrap();
            self.images.insert(key, image);
        }
        let node = view(&mut self.ctx(), &mut fonts);
        let scene = Scene::new(node, (size.0 as f32, size.1 as f32), &mut fonts, None);
        let canvas = scene
            .draw(Region::new(0, 0, size.0, size.1), 1.0, &mut fonts)
            .unwrap();
        // `wl_shm` lleva los canales al revés.
        let pixels: Vec<u8> = canvas
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        compare(name, size, &pixels);
    }
}

fn compare(name: &str, (width, height): (i32, i32), pixels: &[u8]) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let path = folder.join(format!("{name}.png"));
    let size = (width as u32, height as u32);
    if std::env::var_os("WLWM_UPDATE_IMAGES").is_some() {
        std::fs::create_dir_all(&folder).unwrap();
        image::save_buffer(&path, pixels, size.0, size.1, image::ColorType::Rgba8).unwrap();
        return;
    }
    let saved = image::open(&path).unwrap().into_rgba8();
    assert_eq!(saved.dimensions(), size, "{name}");
    let wrong = saved
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(pixels.as_chunks::<4>().0.iter())
        .position(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > TOLERANCE));
    if let Some(index) = wrong {
        let actual = std::env::temp_dir().join(format!("wlwm-{name}.png"));
        image::save_buffer(&actual, pixels, size.0, size.1, image::ColorType::Rgba8).unwrap();
        let (x, y) = (index % width as usize, index / width as usize);
        panic!("{name} cambió en ({x}, {y}); quedó en {}", actual.display());
    }
}

/// Cada skin en cada modo, y el final del nombre de sus imágenes.
const LOOKS: [(&str, Mode, &str); 6] = [
    ("win10", Mode::Light, "light"),
    ("win10", Mode::Dark, "dark"),
    ("win11", Mode::Light, "win11-light"),
    ("win11", Mode::Dark, "win11-dark"),
    ("win7", Mode::Light, "win7"),
    ("winxp", Mode::Light, "winxp"),
];

#[test]
fn taskbar() {
    let window = |id, active| Window {
        id,
        active,
        app_id: String::new(),
        minimized: false,
        title: String::new(),
    };
    let task = |app: &str, pinned, windows| Task {
        id: app.into(),
        key: format!("{app}.desktop"),
        known: true,
        pinned,
        windows,
    };
    let tasks = [
        task("a", true, Vec::new()),
        task("b", true, vec![window(1, false)]),
        task("c", false, vec![window(2, true)]),
        task("d", false, vec![window(3, false), window(4, false)]),
    ];
    let clock = ("15:04".to_owned(), "02/01/2026".to_owned());
    for (skin, mode, name) in LOOKS {
        for (start_open, suffix) in [(false, ""), (true, "-start-open")] {
            let state = bar::State {
                tasks: &tasks,
                clock: &clock,
                start_open,
                open: None,
                config: &Taskbar::default(),
                dragged: None,
            };
            let mut stage = Stage::new(skin, mode);
            if start_open {
                stage.system = full_system();
                stage.store.tray_shown = vec!["dos".into()];
            }
            let size = (800, stage.skin.taskbar.height);
            stage.check(&format!("taskbar-{name}{suffix}"), size, |ctx, _| {
                bar::view(size.0, &state, ctx)
            });
        }
    }
}

#[test]
fn theme_logo() {
    for (skin, mode, name) in LOOKS {
        let state = bar::State {
            tasks: &[],
            clock: &Default::default(),
            start_open: false,
            open: None,
            config: &Taskbar::default(),
            dragged: None,
        };
        let mut stage = Stage::new(skin, mode);
        stage.logo = true;
        let size = (300, stage.skin.taskbar.height);
        stage.check(&format!("logo-{name}"), size, |ctx, _| {
            bar::view(size.0, &state, ctx)
        });
    }
}

#[test]
fn start_menu() {
    for (skin, mode, name) in LOOKS {
        let mut stage = Stage::new(skin, mode);
        let mut menu = start::layout(&stage.skin.start_menu).unwrap();
        menu.open();
        let size = menu.size(None, (1280, 760));
        stage.check(&format!("start-{name}"), size, |ctx, fonts| {
            menu.view(size, ctx, fonts)
        });
        if skin == "win11" {
            // Sin lo recomendado, que es lo de fábrica.
            stage.show_recent = false;
            stage.check(&format!("start-plain-{name}"), size, |ctx, fonts| {
                menu.view(size, ctx, fonts)
            });
            stage.show_recent = true;
        }
        menu.insert("pp", &stage.ctx());
        stage.check(&format!("search-{name}"), size, |ctx, fonts| {
            menu.view(size, ctx, fonts)
        });
    }
}

#[test]
fn program_categories() {
    // En la de XP son menús desplegables, que tienen su prueba.
    for (skin, mode, name) in LOOKS.into_iter().filter(|(skin, ..)| *skin != "winxp") {
        let mut stage = Stage::new(skin, mode);
        stage.programs = ProgramList::Categories;
        stage.catalog = catalog(&[
            ("a.desktop", "Name=a\nExec=a\nIcon=a\nCategories=Office;"),
            ("b.desktop", "Name=b\nExec=b\nIcon=b\nCategories=Office;Game;"),
            ("c.desktop", "Name=c\nExec=c\nIcon=c"),
        ]);
        let mut menu = start::layout(&stage.skin.start_menu).unwrap();
        let size = menu.size(None, (1280, 760));
        menu.open();
        menu.handle(StartMsg::AllApps, size, &stage.ctx());
        menu.handle(StartMsg::Category(Category::Office), size, &stage.ctx());
        stage.check(&format!("categories-{name}"), size, |ctx, fonts| {
            menu.view(size, ctx, fonts)
        });
    }
}

#[test]
fn context_menu() {
    for (skin, mode, name) in LOOKS {
        let mut menu = Menu::new(vec![
            Item::new("Uno", Msg::Nothing).symbol(Symbol::Pin),
            Item::new("Dos", Msg::Nothing),
            Item::new("Tres", Msg::Nothing).separated(),
        ]);
        menu.list.step(true);
        let mut stage = Stage::new(skin, mode);
        let metrics = stage.skin.panel_menu;
        let size = menu.list.size(&metrics, &mut Fonts::new(&stage.skin.fonts));
        stage.check(&format!("menu-{name}"), size, |ctx, _| menu.view(0, size, ctx));
    }
}

#[test]
fn flyouts() {
    let now = "2026-01-15T15:04:00[UTC]".parse().unwrap();
    for (skin, mode, name) in LOOKS {
        let mut stage = Stage::new(skin, mode);
        stage.system = full_system();
        let main = |kind| (kind, Page::Main);
        let shared = [main(Kind::Hidden), main(Kind::Calendar)];
        let own: &[(Kind, Page)] = if stage.skin.tray.layout == TrayLayout::Separate {
            &[
                main(Kind::Volume),
                (Kind::Volume, Page::Outputs),
                main(Kind::Network),
                main(Kind::Bluetooth),
                main(Kind::Battery),
                main(Kind::Center),
            ]
        } else {
            &[
                main(Kind::Quick),
                (Kind::Quick, Page::Network),
                (Kind::Quick, Page::Bluetooth),
                (Kind::Quick, Page::Outputs),
                main(Kind::Notices),
            ]
        };
        for (kind, page) in shared.iter().chain(own) {
            let mut flyout = Flyout::new(*kind, *page);
            // La red elegida muestra sus botones.
            flyout.network = Some("Casa".into());
            let mut fonts = Fonts::new(&stage.skin.fonts);
            let size = flyout.size((1280, 640), &stage.ctx(), &mut fonts);
            let page = match page {
                Page::Main => String::new(),
                page => format!("-{page:?}"),
            };
            let name = format!("{kind:?}{page}-{name}").to_lowercase();
            stage.check(&name, size, |ctx, fonts| flyout.view_at(&now, size, ctx, fonts));
        }
    }
}

#[test]
fn toasts_and_displays() {
    for (skin, mode, name) in LOOKS {
        let mut stage = Stage::new(skin, mode);
        let [with_buttons, with_picture, _] = full_system().notices.try_into().unwrap();
        for (saved, kind) in [(with_buttons, "buttons"), (with_picture, "picture")] {
            let mut fonts = Fonts::new(&stage.skin.fonts);
            let (height, _) = notices::toast(&saved.notice, &mut stage.ctx(), &mut fonts);
            let size = (stage.skin.notification.width, height);
            stage.check(&format!("toast-{kind}-{name}"), size, |ctx, fonts| {
                notices::toast(&saved.notice, ctx, fonts).1
            });
        }
        let metrics = stage.skin.on_screen_display;
        let display = Display {
            symbol: Symbol::Volume2,
            percent: 40,
        };
        let size = (metrics.width, metrics.height);
        stage.check(&format!("display-{name}"), size, |ctx, _| display.view(ctx));
    }
}
