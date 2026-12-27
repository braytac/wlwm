//! Compositor y gestor de ventanas de wlwm.
//!
//! El binario `wlwm` usa esta biblioteca; las pruebas la corren sin pantalla.

// Sin backend no hay quién dibuje; el de hardware real llega en la Fase 2.
#![cfg_attr(not(feature = "dev-winit"), allow(dead_code))]

mod frame;
pub mod geometry;
mod grab;
mod handlers;
mod input;
mod state;
mod window;
#[cfg(feature = "dev-winit")]
pub mod winit;

pub use state::{Backend, Wlwm};
