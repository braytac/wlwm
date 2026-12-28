//! Compositor y gestor de ventanas de wlwm.
//!
//! El binario `wlwm` usa esta biblioteca; las pruebas la corren sin pantalla.

mod blur;
mod capture;
mod cursor;
pub mod drm;
mod engine;
mod focus;
mod foreign;
mod frame;
pub mod geometry;
mod grab;
mod handlers;
mod i18n;
mod icons;
mod input;
mod input_method;
mod ipc;
mod layers;
mod layout;
mod lock;
mod menu;
mod output_management;
mod outputs;
mod overview;
mod paint;
mod preview;
mod protocols;
mod render;
mod settings;
mod shapes;
mod snap;
mod state;
mod window;
#[cfg(feature = "dev-winit")]
pub mod winit;
mod xwayland;

pub use layout::WindowInfo;
pub use settings::Connected;
pub use state::{Backend, Rendered, Under, Wlwm};
