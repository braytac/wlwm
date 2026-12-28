//! Interfaz propia de wlwm: dibujo por CPU, ubicación de elementos y superficies Wayland.
//!
//! Un componente describe lo que muestra con [`Node`]. [`Scene`] lo ubica y dice qué parte cambió
//! respecto de la anterior, y `Surface` dibuja solo esa parte.
//!
//! Las medidas son lógicas; la escala se aplica al dibujar.

mod draw;
pub mod field;
#[cfg(feature = "images")]
pub mod image;
pub mod memory;
pub mod menu;
mod node;
#[cfg(feature = "client")]
mod surface;

pub use draw::{Align, Canvas, Fonts, Image, Label, Region};
pub use node::{Border, Length, Node, Rect, Scene, Style};
#[cfg(feature = "client")]
pub use surface::{Globals, ScaleData, ScaleHandler, Silent, Surface};
pub use wlwm_theme::{Color, Fill};
