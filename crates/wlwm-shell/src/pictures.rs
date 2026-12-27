//! Compara la barra y los menús con imágenes guardadas, en claro y oscuro.
//!
//! Van sin textos, que cambian con las fuentes instaladas, y con un cuadrado como ícono. Si el
//! cambio es a propósito, `WLWM_UPDATE_IMAGES=1 cargo test -p wlwm-shell` las vuelve a guardar.

use std::path::Path;

use wlwm_config::Taskbar;
use wlwm_theme::{Color, Mode, Skin};
use wlwm_ui::{Fonts, Image, Node, Region, Scene};

use crate::{
    bar,
    catalog::Catalog,
    i18n::Texts,
    images::{Images, Symbol},
    menu::{Item, Menu},
    recent::Recent,
    start,
    store::{Group, Store, Tile, TileSize},
    system::System,
    tasks::{Task, Window},
    testing::catalog,
    view::{Ctx, Msg, User},
};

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
            system: System::default(),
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
const LOOKS: [(&str, Mode, &str); 4] = [
    ("win10", Mode::Light, "light"),
    ("win10", Mode::Dark, "dark"),
    ("win11", Mode::Light, "win11-light"),
    ("win11", Mode::Dark, "win11-dark"),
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
            let size = (800, stage.skin.taskbar.height);
            stage.check(&format!("taskbar-{name}{suffix}"), size, |ctx, _| {
                bar::view(size.0, &state, ctx)
            });
        }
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
        menu.insert("pp", &stage.ctx());
        stage.check(&format!("search-{name}"), size, |ctx, fonts| {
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
