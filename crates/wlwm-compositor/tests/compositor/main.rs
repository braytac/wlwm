//! Pruebas del compositor completo, sin pantalla.

// Las funciones auxiliares no llevan `#[test]`, así que `allow-unwrap-in-tests` no las alcanza.
#![allow(clippy::unwrap_used)]

mod capture;
mod common;
mod hostile;
mod input_method;
mod ipc;
mod lock;
mod monitors;
mod output_management;
mod shell;
mod snapping;
mod windows;
mod x11;
