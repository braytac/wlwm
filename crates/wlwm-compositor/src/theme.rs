//! Aspecto del marco y del menú de sistema.
//!
//! Son los valores de `skins/win10`. La Fase 3 los reemplaza por la skin que se carga del disco.

use smithay::backend::renderer::Color32F;
use tiny_skia::Color;

pub const TITLEBAR: i32 = 34;
pub const BUTTON_WIDTH: i32 = 46;
pub const BORDER: i32 = 1;
/// Tamaño de letra del título y del menú: 9 puntos.
pub const FONT_SIZE: f32 = 12.0;
/// Familias en orden de preferencia; la primera instalada gana.
pub const FONTS: &[&str] = &["Selawik", "Inter", "Noto Sans", "DejaVu Sans"];

pub const MENU_ROW: i32 = 24;
pub const MENU_PADDING: i32 = 5;
pub const MENU_SEPARATOR: i32 = 9;

const fn solid(r: u8, g: u8, b: u8, a: f32) -> Color32F {
    // El renderizador espera el color multiplicado por su opacidad.
    Color32F::new(
        r as f32 / 255.0 * a,
        g as f32 / 255.0 * a,
        b as f32 / 255.0 * a,
        a,
    )
}

pub const BORDER_ACTIVE: Color32F = solid(0x00, 0x63, 0xb1, 1.0);
pub const BORDER_INACTIVE: Color32F = solid(0x99, 0x99, 0x99, 1.0);
pub const SNAP_PREVIEW: Color32F = solid(0xff, 0xff, 0xff, 0.35);
/// Fondo mientras no hay fondo de pantalla.
pub const BACKGROUND: Color32F = solid(0x00, 0x4f, 0x8c, 1.0);

/// Colores que usa tiny-skia.
#[derive(Clone, Copy)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn color(self) -> Color {
        Color::from_rgba8(self.0, self.1, self.2, 255)
    }
}

pub const TITLE_BACKGROUND: Rgb = Rgb(0xff, 0xff, 0xff);
pub const TITLE_ACTIVE: Rgb = Rgb(0x00, 0x00, 0x00);
pub const TITLE_INACTIVE: Rgb = Rgb(0x99, 0x99, 0x99);
pub const BUTTON_HOVER: Rgb = Rgb(0xee, 0xee, 0xee);
pub const CLOSE_HOVER: Rgb = Rgb(0xff, 0x00, 0x00);
pub const CLOSE_GLYPH_HOVER: Rgb = Rgb(0xff, 0xff, 0xff);

pub const MENU_BACKGROUND: Rgb = Rgb(0xe9, 0xe9, 0xe9);
pub const MENU_HOVER: Rgb = Rgb(0xff, 0xff, 0xff);
pub const MENU_TEXT: Rgb = Rgb(0x00, 0x00, 0x00);
pub const MENU_DISABLED: Rgb = Rgb(0x99, 0x99, 0x99);
pub const MENU_BORDER: Rgb = Rgb(0xa0, 0xa0, 0xa0);
