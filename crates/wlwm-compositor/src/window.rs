//! Datos que el compositor guarda por ventana.

use std::cell::{Cell, RefCell};

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Serial, Size},
    wayland::{
        compositor::with_states,
        seat::WaylandFocus,
        shell::xdg::{SurfaceCachedState, XdgToplevelSurfaceData},
    },
    xwayland::{X11Surface, xwm::WmWindowType},
};

use crate::{
    frame::Frame,
    geometry::{Caption, Edges, Layout, Rect, Shape, Trim},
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
pub struct Data {
    pub frame: RefCell<Frame>,
    pub resize: Cell<Option<Resize>>,
    pub layout: Cell<Layout>,
    /// Contenido al que vuelve cuando deja de estar acomodada.
    pub restore: Cell<Option<Rect>>,
    /// Cómo estaba antes de pasar a pantalla completa.
    pub before_fullscreen: Cell<Layout>,
    /// Monitor en el que está acomodada.
    pub output: RefCell<Option<Output>>,
    pub minimized: Cell<bool>,
    /// Queda por encima de las comunes, aunque se use otra.
    pub on_top: Cell<bool>,
    pub desktop: Cell<usize>,
    /// Posición mientras no está a la vista.
    pub loc: Cell<Point<i32, Logical>>,
    /// Ventana madre de un diálogo de X11.
    pub x11_parent: RefCell<Option<X11Surface>>,
}

pub fn data(window: &Window) -> &Data {
    window.user_data().get_or_insert(Data::default)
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

fn is_server_decorated(window: &Window) -> bool {
    if let Some(x11) = window.x11_surface() {
        // Los menús, las pantallas de bienvenida y los que dibujan su marco van sin el nuestro.
        return !x11.is_override_redirect()
            && !x11.is_decorated()
            && x11.window_type() != Some(WmWindowType::Splash);
    }
    window.toplevel().is_some_and(|toplevel| {
        with_states(toplevel.wl_surface(), |states| {
            states
                .data_map
                .get::<ServerDecorated>()
                .is_some_and(|flag| flag.0.get())
        })
    })
}

/// Marco que le corresponde en su estado actual.
pub fn shape(window: &Window, metrics: &wlwm_theme::Window) -> Shape {
    let layout = data(window).layout.get();
    let title = metrics.titlebar_height;
    let trim = match layout {
        Layout::Fullscreen => Trim::NONE,
        _ if !is_server_decorated(window) => Trim::NONE,
        Layout::Maximized => Trim { title, border: 0 },
        Layout::Floating | Layout::Snapped(_) => Trim {
            title,
            border: metrics.border_width,
        },
    };
    // Los diálogos llevan solo el botón de cerrar, salvo los del panel de control que se agrandan.
    let dialog = parent(window).is_some();
    let resizable = is_resizable(window);
    Shape {
        trim,
        caption: Caption::new(metrics),
        minimizable: !dialog,
        maximizable: resizable && (!dialog || names(window).1 == "wlwm-control"),
        resizable: resizable && matches!(layout, Layout::Floating | Layout::Snapped(_)),
    }
}

pub fn owns(window: &Window, surface: &WlSurface) -> bool {
    window.wl_surface().is_some_and(|own| *own == *surface)
}

/// Verdadero si es un menú o un globo de X11, que se ubica solo y no se maneja.
pub fn is_popup(window: &Window) -> bool {
    window.x11_surface().is_some_and(X11Surface::is_override_redirect)
}

pub fn has_content(surface: &WlSurface) -> bool {
    with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false)
}

pub fn parent(window: &Window) -> Option<WlSurface> {
    if window.is_x11() {
        return data(window).x11_parent.borrow().as_ref()?.wl_surface();
    }
    window.toplevel()?.parent()
}

/// Le pide al programa que cierre la ventana.
pub fn close(window: &Window) {
    if let Some(toplevel) = window.toplevel() {
        toplevel.send_close();
    } else if let Some(x11) = window.x11_surface()
        && let Err(error) = x11.close()
    {
        tracing::debug!(%error, "no se pudo cerrar una ventana de X11");
    }
}

/// Tamaños mínimo y máximo que declaró el cliente; 0 significa sin límite.
pub fn size_limits(window: &Window) -> (Size<i32, Logical>, Size<i32, Logical>) {
    if let Some(x11) = window.x11_surface() {
        return (
            x11.min_size().unwrap_or_default(),
            x11.max_size().unwrap_or_default(),
        );
    }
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

/// Título y `app_id` que declaró el cliente.
pub fn names(window: &Window) -> (String, String) {
    if let Some(x11) = window.x11_surface() {
        return (x11.title(), x11.class());
    }
    let Some(toplevel) = window.toplevel() else {
        return Default::default();
    };
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().ok())
            .map(|data| {
                (
                    data.title.clone().unwrap_or_default(),
                    data.app_id.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default()
    })
}
