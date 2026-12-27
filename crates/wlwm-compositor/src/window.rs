//! Datos que el compositor guarda por ventana.

use std::cell::{Cell, RefCell};

use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Serial, Size},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};

use crate::{
    frame::Frame,
    geometry::{Edges, Rect},
};

/// Redimensionado en curso o a la espera de que el cliente confirme el último tamaño.
#[derive(Debug, Clone, Copy)]
pub struct Resize {
    pub edges: Edges,
    pub initial: Rect,
    /// Último configure enviado al soltar el botón. `None` mientras se arrastra.
    pub last_configure: Option<Serial>,
}

#[derive(Default)]
struct Data {
    frame: RefCell<Frame>,
    resize: Cell<Option<Resize>>,
}

fn data(window: &Window) -> &Data {
    window.user_data().get_or_insert(Data::default)
}

pub fn frame(window: &Window) -> &RefCell<Frame> {
    &data(window).frame
}

pub fn resize(window: &Window) -> &Cell<Option<Resize>> {
    &data(window).resize
}

/// Marca en la superficie si el marco lo dibuja el servidor.
///
/// Va en la superficie y no en la ventana porque el cliente puede pedir la decoración
/// antes de crear el toplevel.
#[derive(Default)]
struct ServerDecorated(Cell<bool>);

pub fn set_server_decorated(surface: &WlSurface, value: bool) {
    with_states(surface, |states| {
        states
            .data_map
            .get_or_insert(ServerDecorated::default)
            .0
            .set(value);
    });
}

pub fn has_frame(window: &Window) -> bool {
    window.toplevel().is_some_and(|toplevel| {
        with_states(toplevel.wl_surface(), |states| {
            states
                .data_map
                .get::<ServerDecorated>()
                .is_some_and(|flag| flag.0.get())
        })
    })
}

pub fn owns(window: &Window, surface: &WlSurface) -> bool {
    window.toplevel().is_some_and(|t| t.wl_surface() == surface)
}

/// Tamaños mínimo y máximo que declaró el cliente; 0 significa sin límite.
pub fn size_limits(window: &Window) -> (Size<i32, Logical>, Size<i32, Logical>) {
    let Some(toplevel) = window.toplevel() else {
        return Default::default();
    };
    with_states(toplevel.wl_surface(), |states| {
        let mut cached = states.cached_state.get::<SurfaceCachedState>();
        let current = cached.current();
        (current.min_size, current.max_size)
    })
}

pub fn is_resizable(window: &Window) -> bool {
    let (min, max) = size_limits(window);
    min != max || max.w == 0 || max.h == 0
}
