//! Piezas de la decoración Luna de Windows XP, dibujadas acá con las medidas de las capturas.
//!
//! Cada pieza es un SVG que se genera con su tamaño exacto. El resultado se guarda, porque casi
//! todos los cuadros repiten las mismas.

use std::{collections::HashMap, fmt::Write};

use wlwm_ui::{Color, Image, image};

/// Colores planos, medidos en `docs/visual-reference.md`.
pub mod color {
    use wlwm_ui::Color;

    const fn rgb(value: u32) -> Color {
        Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    pub const BLACK: Color = rgb(0x00_0000);
    pub const WHITE: Color = rgb(0xff_ffff);
    pub const FACE: Color = rgb(0xec_e9d8);
    pub const LINE: Color = rgb(0xd8_d2bd);
    pub const FIELD_BORDER: Color = rgb(0x7f_9db9);
    pub const SELECTION: Color = rgb(0x31_6ac5);
    /// Lo elegido en una lista que no tiene el teclado.
    pub const SELECTION_IDLE: Color = rgb(0xec_e9d8);
    pub const DISABLED: Color = rgb(0xa1_a192);
    pub const GROUP_TITLE: Color = rgb(0x00_46d5);
    pub const GROUP_BORDER: Color = rgb(0xd0_d0bf);
    pub const TITLE_SHADOW: Color = rgb(0x0a_1883);
    pub const TITLE_IDLE: Color = rgb(0xd8_e4f8);
    pub const LINK: Color = rgb(0x21_5dc6);
    pub const LINK_HOVER: Color = rgb(0x42_8eff);
    pub const CATEGORY: Color = rgb(0x63_75d6);
    pub const CATEGORY_TITLE: Color = rgb(0xd6_dff5);
    pub const BOX: Color = rgb(0xef_f3ff);
    pub const BOX_SECOND: Color = rgb(0xd6_dff7);
    pub const TOOLBAR_LINE: Color = rgb(0xc5_c2b0);
    pub const TOOL_HOVER: Color = rgb(0xce_cbb8);
    pub const MENU_BORDER: Color = rgb(0xac_a899);
    /// Bloques de una barra de avance.
    pub const PROGRESS: Color = rgb(0x2f_cf2f);
    /// Un monitor encendido, en el dibujo de los monitores.
    pub const SCREEN: Color = rgb(0x3a_6ea5);
    /// Días de la semana de un calendario.
    pub const CALENDAR: Color = rgb(0x7a_96df);
}

/// Estado de una pieza que responde al puntero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Look {
    #[default]
    Normal,
    Hover,
    Pressed,
    Disabled,
    /// El que se activa con Intro.
    Default,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arrow {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Caption {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Piezas ya dibujadas.
#[derive(Default)]
pub struct Art {
    drawn: HashMap<(String, u32, u32), Option<Image>>,
}

/// Dibujos que se guardan; al pasarse se empieza de nuevo.
const MOST: usize = 400;

impl Art {
    /// `body` es el contenido de un SVG de `width` por `height`.
    pub fn draw(&mut self, (width, height): (f32, f32), scale: f64, body: String) -> Option<Image> {
        let side = |value: f32| (f64::from(value) * scale).round().clamp(1.0, 8192.0) as u32;
        let key = (body, side(width), side(height));
        if let Some(image) = self.drawn.get(&key) {
            return image.clone();
        }
        if self.drawn.len() >= MOST {
            self.drawn.clear();
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{}</svg>"#,
            key.0
        );
        let image = image::decode(svg.as_bytes(), key.1, key.2, image::Fit::Stretch)
            .inspect_err(|error| tracing::warn!(%error, "no se pudo dibujar una pieza"))
            .ok();
        self.drawn.insert(key, image.clone());
        image
    }
}

/// Degradado vertical, con los colores en píxeles desde `top` hasta `bottom`.
fn vertical(id: &str, (top, bottom): (f32, f32), stops: &[(f32, &str)]) -> String {
    let mut text = format!(
        r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{bottom}">"#
    );
    for (at, color) in stops {
        let offset = (at / (bottom - top)).clamp(0.0, 1.0);
        let _ = write!(text, r#"<stop offset="{offset:.4}" stop-color="{color}"/>"#);
    }
    text + "</linearGradient>"
}

fn horizontal(id: &str, width: f32, from: &str, to: &str) -> String {
    format!(
        r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="{width}" y2="0"><stop offset="0" stop-color="{from}"/><stop offset="1" stop-color="{to}"/></linearGradient>"#
    )
}

fn rect((x, y, width, height): (f32, f32, f32, f32), radius: f32, paint: &str) -> String {
    format!(r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="{radius}" {paint}/>"#)
}

/// Intensidad de una red inalámbrica: `bars` de 4 barras. Mide 16 de lado.
pub fn signal(bars: u8) -> String {
    let mut body = String::new();
    for bar in 0..4_u8 {
        let paint = if bar < bars.max(1) {
            r##"fill="#35a035" stroke="#1d6b1d""##
        } else {
            r##"fill="#e4e4dc" stroke="#a1a192""##
        };
        let height = 3.0 + 3.0 * f32::from(bar);
        body += &rect(
            (1.5 + 3.5 * f32::from(bar), 14.5 - height, 2.5, height),
            0.0,
            paint,
        );
    }
    body
}

/// Barra de título con las esquinas de arriba redondeadas. Una ventana agrandada no las tiene.
pub fn title(width: f32, height: f32, active: bool, round: bool) -> String {
    const ACTIVE: [(f32, &str); 17] = [
        (0.5, "#0058ee"),
        (1.5, "#3f97ff"),
        (2.5, "#2b90ff"),
        (3.5, "#0372ff"),
        (4.5, "#0365f1"),
        (5.5, "#005ce9"),
        (6.5, "#0058e6"),
        (8.5, "#0054e3"),
        (12.5, "#0055e5"),
        (15.5, "#0055ea"),
        (18.5, "#005bf2"),
        (20.5, "#0060f9"),
        (22.5, "#026afe"),
        (26.0, "#0065fd"),
        (27.5, "#0060fc"),
        (28.5, "#004de3"),
        (29.5, "#0043cf"),
    ];
    const IDLE: [(f32, &str); 8] = [
        (0.5, "#7697e7"),
        (1.5, "#9db9ef"),
        (2.5, "#94b1ec"),
        (4.5, "#82a4e8"),
        (8.5, "#7996de"),
        (15.5, "#7b99e1"),
        (24.5, "#82a6ea"),
        (29.5, "#7a93df"),
    ];
    let stops: &[_] = if active { &ACTIVE } else { &IDLE };
    // La de los diálogos es un píxel más baja: pierde uno de la parte lisa.
    let cut = 30.0 - height;
    let stops: Vec<_> = stops
        .iter()
        .map(|(at, color)| (if *at > 8.5 { at - cut } else { *at }, *color))
        .collect();
    let edge = if active { "#0831d9" } else { "#6575dc" };
    let radius = if round { 7.0 } else { 0.0 };
    let bottom = height + radius;
    let outline = format!(
        "M0 {bottom}V{radius}A{radius} {radius} 0 0 1 {radius} 0H{}A{radius} {radius} 0 0 1 {width} {radius}V{bottom}Z",
        width - radius
    );
    let sides = if round {
        format!(
            r#"<path d="M.5 {bottom}V7A6.5 6.5 0 0 1 7 .5" fill="none" stroke="{edge}" stroke-opacity=".7"/><path d="M{} {bottom}V7A6.5 6.5 0 0 0 {} .5" fill="none" stroke="{edge}" stroke-opacity=".9"/>"#,
            width - 0.5,
            width - 7.0
        )
    } else {
        String::new()
    };
    vertical("a", (0.0, height), &stops) + &format!(r#"<path d="{outline}" fill="url(#a)"/>{sides}"#)
}

/// Colores de los bordes de la ventana, de afuera hacia adentro: izquierda, y derecha o abajo.
pub fn edges(active: bool, wide: bool) -> (Vec<Color>, Vec<Color>) {
    let parse = |colors: &[&str]| colors.iter().filter_map(|color| color.parse().ok()).collect();
    match (active, wide) {
        (true, true) => (
            parse(&["#0019cf", "#0831d9", "#166aee", "#0855dd"]),
            parse(&["#00138c", "#001ea0", "#003ddd", "#0048f1"]),
        ),
        (true, false) => (
            parse(&["#0831d9", "#166aee", "#0855dd"]),
            parse(&["#00138c", "#001ea0", "#003ddc"]),
        ),
        (false, true) => (
            parse(&["#5b68cd", "#6575dc", "#8aa4ea", "#7a93df"]),
            parse(&["#4f5bb8", "#6575dc", "#7a93df", "#8aa4ea"]),
        ),
        (false, false) => (
            parse(&["#6575dc", "#8aa4ea", "#7a93df"]),
            parse(&["#4f5bb8", "#6575dc", "#7a93df"]),
        ),
    }
}

/// Botón de la barra de título, de 21 por 21.
pub fn caption(button: Caption, look: Look, active: bool) -> String {
    let red = button == Caption::Close;
    let (light, middle, dark) = match (red, look) {
        (true, Look::Hover) => ("#ffb9a6", "#f4714e", "#d0421c"),
        (true, Look::Pressed) => ("#a8371b", "#b1401f", "#c2532f"),
        (true, _) => ("#e97c62", "#e35c3a", "#c8421c"),
        (false, Look::Hover) => ("#9ec2ff", "#4b8bff", "#2266e6"),
        (false, Look::Pressed) => ("#0f3fb5", "#1550cc", "#2a68dd"),
        (false, _) => ("#628ef7", "#3a71f5", "#1e5ee2"),
    };
    let opacity = if active { "1" } else { ".55" };
    let glyph = match button {
        Caption::Minimize => rect((5.0, 13.0, 7.0, 3.0), 0.0, r##"fill="#fff""##),
        Caption::Maximize => {
            r##"<path d="M5 5h11v11H5zM6 8v7h9V8z" fill="#fff" fill-rule="evenodd"/>"##.into()
        }
        Caption::Restore => {
            r##"<path d="M8 4h8v8h-3v4H5V8h3zM9 6v2h4v3h2V6zM6 10v5h6v-5z" fill="#fff" fill-rule="evenodd"/>"##.into()
        }
        Caption::Close => {
            r##"<path d="M5.7 5.7l9.6 9.6M15.3 5.7l-9.6 9.6" stroke="#fff" stroke-width="2.2"/>"##.into()
        }
    };
    format!(
        r##"<radialGradient id="a" cx="0.15" cy="0.12" r="1.1"><stop offset="0" stop-color="{light}"/><stop offset=".45" stop-color="{middle}"/><stop offset="1" stop-color="{dark}"/></radialGradient><g opacity="{opacity}">{}{glyph}</g>"##,
        rect((0.5, 0.5, 20.0, 20.0), 3.0, r##"fill="url(#a)" stroke="#fff""##)
    )
}

/// Botón de un diálogo. Lo que se ve deja un píxel libre alrededor.
pub fn button(width: f32, height: f32, look: Look) -> String {
    let area = (1.5, 1.5, width - 3.0, height - 3.0);
    let inner = (2.0, height - 2.0);
    let size = height - 4.0;
    let (border, fill) = match look {
        Look::Disabled => {
            return rect(area, 2.5, r##"fill="#f5f4ea" stroke="#c9c7ba""##);
        }
        Look::Pressed => (
            "#003c74",
            vertical(
                "a",
                inner,
                &[(0.0, "#d1ccc1"), (3.0, "#e3e2da"), (size, "#f2f1ee")],
            ),
        ),
        _ => (
            "#003c74",
            vertical(
                "a",
                inner,
                &[
                    (0.5, "#ffffff"),
                    (4.5, "#f8f8f6"),
                    (9.5, "#f3f3ef"),
                    (15.5, "#f0f0ea"),
                    (16.5, "#ecebe6"),
                    (17.5, "#e2dfd6"),
                    (18.5, "#d6d0c5"),
                ],
            ),
        ),
    };
    let halo = match look {
        Look::Default => vertical(
            "b",
            inner,
            &[
                (0.5, "#cee7ff"),
                (1.5, "#bcd4f6"),
                (17.5, "#89ade4"),
                (18.5, "#6982ee"),
            ],
        ),
        Look::Hover => vertical(
            "b",
            inner,
            &[
                (0.5, "#fff0cf"),
                (1.5, "#fdd889"),
                (17.5, "#f8b330"),
                (18.5, "#e59700"),
            ],
        ),
        _ => String::new(),
    };
    let halo = if halo.is_empty() {
        halo
    } else {
        halo + &rect(
            (3.0, 3.0, width - 6.0, height - 6.0),
            1.5,
            r#"fill="none" stroke="url(#b)" stroke-width="2""#,
        )
    };
    fill + &rect(area, 2.5, &format!(r#"fill="url(#a)" stroke="{border}""#)) + &halo
}

fn mark_colors(look: Look) -> (&'static str, &'static str, &'static str) {
    match look {
        Look::Disabled => ("#cac8bb", "#ffffff", "#ffffff"),
        Look::Pressed => ("#1c5180", "#b0b0a7", "#f1efdf"),
        _ => ("#1c5180", "#dcdcd7", "#ffffff"),
    }
}

/// Casilla de 13 por 13.
pub fn check(on: bool, look: Look) -> String {
    let (border, from, to) = mark_colors(look);
    let halo = if look == Look::Hover {
        rect(
            (2.0, 2.0, 9.0, 9.0),
            0.0,
            r##"fill="none" stroke="#f9c23c" stroke-width="2""##,
        )
    } else {
        String::new()
    };
    let color = if look == Look::Disabled {
        "#cac8bb"
    } else {
        "#21a121"
    };
    let mark = if on {
        format!(r#"<path d="M3 5v3l2 2 5-5V2L5 7z" fill="{color}"/>"#)
    } else {
        String::new()
    };
    format!(
        r#"<linearGradient id="a" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{from}"/><stop offset="1" stop-color="{to}"/></linearGradient>{}{halo}{mark}"#,
        rect(
            (0.5, 0.5, 12.0, 12.0),
            0.0,
            &format!(r#"fill="url(#a)" stroke="{border}""#)
        )
    )
}

/// Botón de opción de 13 por 13.
pub fn radio(on: bool, look: Look) -> String {
    let (border, from, to) = mark_colors(look);
    let halo = if look == Look::Hover {
        r##"<circle cx="6.5" cy="6.5" r="4.6" fill="none" stroke="#f9c23c" stroke-width="1.8"/>"##
    } else {
        ""
    };
    let color = if look == Look::Disabled {
        "#cac8bb"
    } else {
        "#21a121"
    };
    let mark = if on {
        format!(r#"<circle cx="6.5" cy="6.5" r="2.7" fill="{color}"/>"#)
    } else {
        String::new()
    };
    format!(
        r#"<linearGradient id="a" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{from}"/><stop offset="1" stop-color="{to}"/></linearGradient><circle cx="6.5" cy="6.5" r="6" fill="url(#a)" stroke="{border}"/>{halo}{mark}"#
    )
}

/// Botón celeste de una lista desplegable, una barra de desplazamiento o un contador.
pub fn arrow(width: f32, height: f32, arrow: Arrow, look: Look) -> String {
    let (top, bottom, glyph) = match look {
        Look::Disabled => ("#f3f1ec", "#e8e6dc", "#c9c7ba"),
        Look::Pressed => ("#6e8ef1", "#d2deeb", "#4d6185"),
        Look::Hover => ("#fdffff", "#b9dafb", "#4d6185"),
        _ => ("#cedbfd", "#b8c9f2", "#4d6185"),
    };
    let (x, y) = (width / 2.0, height / 2.0);
    // En un contador casi no hay alto.
    let reach = (height.min(width) / 4.0).clamp(1.5, 3.5);
    let half = reach / 2.0;
    let path = match arrow {
        Arrow::Up => format!("M{} {}l{reach} -{reach}l{reach} {reach}", x - reach, y + half),
        Arrow::Down => format!("M{} {}l{reach} {reach}l{reach} -{reach}", x - reach, y - half),
    };
    vertical("a", (0.0, height), &[(0.0, top), (height, bottom)])
        + &rect(
            (0.5, 0.5, width - 1.0, height - 1.0),
            1.5,
            r##"fill="url(#a)" stroke="#fff""##,
        )
        + &format!(r#"<path d="{path}" fill="none" stroke="{glyph}" stroke-width="2"/>"#)
}

/// Parte móvil de una barra de desplazamiento vertical.
pub fn thumb(width: f32, height: f32, look: Look) -> String {
    let (left, right) = match look {
        Look::Pressed => ("#a8bef5", "#8ba4e0"),
        Look::Hover => ("#dae9ff", "#bdd3fb"),
        _ => ("#d0ddfc", "#b9c9f3"),
    };
    let mut grip = String::new();
    if height > 16.0 {
        for line in 0..4 {
            let y = (height / 2.0).floor() - 4.0 + 2.0 * line as f32;
            let _ = write!(
                grip,
                r##"<path d="M5 {}h{}" stroke="#eef4fe"/><path d="M6 {}h{}" stroke="#8cb0f8"/>"##,
                y + 0.5,
                width - 11.0,
                y + 1.5,
                width - 11.0
            );
        }
    }
    horizontal("a", width, left, right)
        + &rect(
            (1.0, 0.5, width - 2.0, height - 1.0),
            1.5,
            r##"fill="url(#a)" stroke="#fff""##,
        )
        + &grip
}

/// Fondo de una barra de desplazamiento.
pub fn track(width: f32, height: f32) -> String {
    horizontal("a", width, "#f3f1ec", "#fefefb") + &rect((0.0, 0.0, width, height), 0.0, r#"fill="url(#a)""#)
}

/// Marca de un control deslizante, de 11 por 21, con la punta hacia abajo.
pub fn slider(look: Look) -> String {
    let (top, side) = match look {
        Look::Disabled => ("#dcdcd4", "#d7d7d4"),
        Look::Hover | Look::Pressed => ("#fdd889", "#e59700"),
        _ => ("#66ce64", "#21b81f"),
    };
    format!(
        r##"<path d="M1.5 .5h8a1 1 0 0 1 1 1v13.7l-5 5-5-5V1.5a1 1 0 0 1 1-1z" fill="#f3f3ef" stroke="#91a6b2"/><path d="M1 1h9v2H1z" fill="{top}"/><path d="M1.2 15l4.3 4.3L9.8 15" fill="none" stroke="{side}" stroke-width="1.6"/><path d="M9.5 3v12" stroke="#c3c3c0"/>"##
    )
}

/// Página de un diálogo con pestañas, con su sombra de dos píxeles.
pub fn page(width: f32, height: f32) -> String {
    let (right, bottom) = (width - 2.0, height - 2.0);
    vertical(
        "a",
        (0.0, bottom),
        &[(0.0, "#fcfcfe"), (bottom * 0.4, "#f8f8f6"), (bottom, "#f4f3ee")],
    ) + &rect((1.0, 1.0, width - 1.0, height - 1.0), 0.0, r##"fill="#e3e0d0""##)
        + &rect((1.0, 1.0, width - 2.0, height - 2.0), 0.0, r##"fill="#d0cebf""##)
        + &rect(
            (0.5, 0.5, right - 1.0, bottom - 1.0),
            0.0,
            r##"fill="url(#a)" stroke="#919b9c""##,
        )
}

/// Pestaña. La elegida tapa el borde de la página.
pub fn tab(width: f32, height: f32, selected: bool, hover: bool) -> String {
    let outline = format!(
        "M.5 {height}V2.5a2 2 0 0 1 2 -2H{}a2 2 0 0 1 2 2V{height}",
        width - 2.5
    );
    let band =
        r##"<path d="M2 .5h{W}" stroke="#e68b2c"/><path d="M1 1.5h{V}M.6 2.5h{U}" stroke="#ffc73c"/>"##
            .replace("{W}", &(width - 4.0).to_string())
            .replace("{V}", &(width - 2.0).to_string())
            .replace("{U}", &(width - 1.2).to_string());
    if selected {
        return format!(r##"<path d="{outline}" fill="#fcfcfe" stroke="#919b9c"/>{band}"##);
    }
    vertical(
        "a",
        (0.0, height),
        &[
            (1.0, "#ffffff"),
            (6.0, "#f6f6f3"),
            (height - 2.0, "#f0f0ea"),
            (height, "#ecebe6"),
        ],
    ) + &format!(r##"<path d="{outline}" fill="url(#a)" stroke="#91a7b4"/>"##)
        + if hover { &band } else { "" }
}

/// Cabecera de una caja del panel azul. La primera es la destacada.
pub fn header(width: f32, height: f32, main: bool) -> String {
    let (from, to) = if main {
        ("#0049b5", "#2a5dcf")
    } else {
        ("#ffffff", "#c7d4f7")
    };
    horizontal("a", width, from, to)
        + &format!(
            r#"<path d="M0 {height}V2L2 0H{}L{width} 2V{height}Z" fill="url(#a)"/>"#,
            width - 2.0
        )
}

/// Botón redondo que pliega una caja, de 19 por 19.
pub fn fold(open: bool, main: bool, hover: bool) -> String {
    let (fill, ring, glyph) = match (main, hover) {
        (true, false) => ("#3067d8", "#86a7ea", "#ffffff"),
        (true, true) => ("#3b75ea", "#a9c3f5", "#c5d9ff"),
        (false, false) => ("#ffffff", "#b7c5e6", "#00309c"),
        (false, true) => ("#ffffff", "#9db4e8", "#4f86f0"),
    };
    let points = if open {
        "M6.5 9l3-3 3 3M6.5 13l3-3 3 3"
    } else {
        "M6.5 6l3 3 3-3M6.5 10l3 3 3-3"
    };
    format!(
        r#"<circle cx="9.5" cy="9.5" r="8.5" fill="{fill}" stroke="{ring}"/><path d="{points}" fill="none" stroke="{glyph}" stroke-width="1.5"/>"#
    )
}

/// Fondo del panel azul.
pub fn sidebar(width: f32, height: f32) -> String {
    vertical("a", (0.0, height), &[(0.0, "#7ba2e7"), (height, "#6375d6")])
        + &rect((0.0, 0.0, width, height), 0.0, r#"fill="url(#a)""#)
}

/// Fondo de las barras de menús y herramientas.
pub fn chrome(width: f32, height: f32) -> String {
    horizontal("a", width, "#f3f2ec", "#ebe7d5") + &rect((0.0, 0.0, width, height), 0.0, r#"fill="url(#a)""#)
}

/// Flecha redonda de Atrás o Adelante, de 24 por 24.
pub fn travel(back: bool, enabled: bool, hover: bool) -> String {
    let (light, dark) = match (enabled, hover) {
        (false, _) => ("#e4e4e0", "#a5a5a0"),
        (true, false) => ("#8fe07e", "#1d8c12"),
        (true, true) => ("#b4f3a4", "#2aa81d"),
    };
    let flip = if back {
        ""
    } else {
        r#" transform="matrix(-1 0 0 1 24 0)""#
    };
    format!(
        r##"<radialGradient id="a" cx=".35" cy=".25" r=".9"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="{dark}"/></radialGradient><circle cx="12" cy="12" r="11" fill="url(#a)" stroke="{dark}"/><path{flip} d="M11.5 6L5.8 12l5.7 6v-4H18v-4h-6.5z" fill="#fff"/>"##
    )
}

/// Botón verde «Ir», de 19 por 19.
pub fn go() -> String {
    r##"<linearGradient id="a" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#6fbf6e"/><stop offset=".5" stop-color="#2c952c"/><stop offset="1" stop-color="#137d14"/></linearGradient><rect x=".5" y=".5" width="18" height="18" rx="1.5" fill="url(#a)" stroke="#fff"/><path d="M4 9.5h10.5M10 5l4.7 4.5L10 14" fill="none" stroke="#fff" stroke-width="2"/>"##.into()
}

/// Encabezado de una columna.
pub fn column(width: f32, height: f32) -> String {
    vertical(
        "a",
        (0.0, height),
        &[
            (0.0, "#ebeadb"),
            (height - 4.0, "#ebeadb"),
            (height - 3.0, "#e2decd"),
            (height - 1.0, "#cbc7b8"),
        ],
    ) + &rect((0.0, 0.0, width, height), 0.0, r#"fill="url(#a)""#)
        + &format!(
            r##"<path d="M{x} 3v{h}" stroke="#c7c5b2"/><path d="M{y} 3v{h}" stroke="#fff"/>"##,
            x = width - 1.5,
            y = width - 0.5,
            h = height - 7.0
        )
}

/// Borde de un grupo, abierto donde va el título.
pub fn group(width: f32, height: f32, title: f32) -> String {
    let (right, bottom) = (width - 0.5, height - 0.5);
    let gap = if title > 0.0 {
        (7.0, 11.0 + title)
    } else {
        (8.0, 8.0)
    };
    format!(
        r##"<path d="M{} .5H{}q3 0 3 3V{}q0 3 -3 3H3.5q-3 0 -3 -3V3.5q0 -3 3 -3H{}" fill="none" stroke="#d0d0bf"/>"##,
        gap.1,
        right - 3.0,
        bottom - 3.0,
        gap.0
    )
}

/// Monitor de los diálogos de pantalla, de 196 por 172. La imagen va aparte.
pub fn monitor() -> String {
    r##"<linearGradient id="a" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f4f4f6"/><stop offset="1" stop-color="#b9bac4"/></linearGradient><linearGradient id="b" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#8f909c"/><stop offset=".5" stop-color="#d8d9e0"/><stop offset="1" stop-color="#8f909c"/></linearGradient><ellipse cx="98" cy="164" rx="46" ry="6" fill="#55565e"/><path d="M62 146h72l6 14H56z" fill="url(#b)"/><rect x=".5" y=".5" width="195" height="149" rx="6" fill="url(#a)" stroke="#7d7e88"/><rect x="11.5" y="11.5" width="173" height="121" fill="#000" stroke="#6b6c76"/><circle cx="168" cy="141" r="2.2" fill="#4bb04a"/><path d="M174 141h9" stroke="#8f909c" stroke-width="2"/>"##.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_is_drawn() {
        let mut art = Art::default();
        let looks = [
            Look::Normal,
            Look::Hover,
            Look::Pressed,
            Look::Disabled,
            Look::Default,
        ];
        let mut pieces = vec![
            title(684.0, 30.0, true, true),
            title(404.0, 29.0, false, false),
            page(385.0, 357.0),
            tab(50.0, 21.0, true, false),
            tab(50.0, 19.0, false, true),
            header(185.0, 25.0, true),
            header(185.0, 25.0, false),
            fold(true, true, true),
            fold(false, false, false),
            sidebar(211.0, 400.0),
            chrome(676.0, 85.0),
            go(),
            column(90.0, 20.0),
            group(300.0, 90.0, 40.0),
            track(17.0, 90.0),
            monitor(),
            travel(true, true, false),
            travel(false, false, false),
        ];
        for look in looks {
            pieces.push(button(75.0, 23.0, look));
            pieces.push(thumb(17.0, 40.0, look));
            pieces.push(slider(look));
            for on in [false, true] {
                pieces.push(check(on, look));
                pieces.push(radio(on, look));
            }
            for direction in [Arrow::Up, Arrow::Down] {
                pieces.push(arrow(17.0, 17.0, direction, look));
            }
            for button in [
                Caption::Minimize,
                Caption::Maximize,
                Caption::Restore,
                Caption::Close,
            ] {
                pieces.push(caption(button, look, true));
            }
        }
        for piece in pieces {
            let image = art.draw((40.0, 40.0), 1.5, piece.clone());
            assert_eq!(image.map(|image| image.size()), Some((60, 60)), "{piece}");
        }
    }
}
