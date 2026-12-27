//! `wlwm-preview-v1`: ventanas en vivo sobre los paneles de la barra.

use smithay::{
    desktop::Window,
    reexports::wayland_server::{
        Client, DataInit, DisplayHandle, New, backend::ClientId, protocol::wl_surface::WlSurface,
    },
    utils::IsAlive,
    wayland::{Dispatch2, GlobalDispatch2},
};
use wlwm_protocols::preview::server::{
    wlwm_preview_manager_v1::{self as manager, WlwmPreviewManagerV1 as Manager},
    wlwm_preview_v1::{self as preview, WlwmPreviewV1 as Preview},
};

use crate::{Wlwm, geometry::Rect};

/// Miniaturas por objeto. Más que esto no entra en ninguna pantalla.
const MAX: usize = 256;

pub struct ManagerData;
pub struct PreviewData;

#[derive(Default)]
pub struct PreviewState(Vec<Entry>);

struct Entry {
    object: Preview,
    surface: WlSurface,
    pending: Vec<(Window, Rect)>,
    shown: Vec<(Window, Rect)>,
}

impl PreviewState {
    pub fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Wlwm, Manager, _>(1, ManagerData);
        Self::default()
    }

    /// Ventanas que van sobre `surface`, en sus coordenadas.
    pub fn on<'a>(&'a self, surface: &'a WlSurface) -> impl Iterator<Item = &'a (Window, Rect)> {
        self.0
            .iter()
            .filter(move |entry| entry.surface == *surface)
            .flat_map(|entry| &entry.shown)
            .filter(|(window, _)| window.alive())
    }

    fn entry(&mut self, object: &Preview) -> Option<&mut Entry> {
        self.0.iter_mut().find(|entry| entry.object == *object)
    }
}

impl GlobalDispatch2<Manager, Wlwm> for ManagerData {
    fn bind(
        &self,
        _: &mut Wlwm,
        _: &DisplayHandle,
        _: &Client,
        resource: New<Manager>,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        data_init.init(resource, Self);
    }
}

impl Dispatch2<Manager, Wlwm> for ManagerData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        _: &Manager,
        request: manager::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        if let manager::Request::GetPreview { id, surface } = request {
            state.protocols.previews.0.push(Entry {
                object: data_init.init(id, PreviewData),
                surface,
                pending: Vec::new(),
                shown: Vec::new(),
            });
        }
    }
}

impl Dispatch2<Preview, Wlwm> for PreviewData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        resource: &Preview,
        request: preview::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Wlwm>,
    ) {
        match request {
            preview::Request::Add {
                toplevel,
                x,
                y,
                width,
                height,
            } => {
                // La ventana pudo cerrarse mientras el pedido venía en camino.
                let window = state.protocols.foreign.window(&toplevel);
                let Some(entry) = state.protocols.previews.entry(resource) else {
                    return;
                };
                // Fuera de estos límites no se vería nada, y se evitan desbordes.
                let sane = [x, y].iter().all(|v| (-32_768..32_768).contains(v))
                    && [width, height].iter().all(|v| (1..32_768).contains(v));
                if let Some(window) = window.filter(|_| sane && entry.pending.len() < MAX) {
                    let rect = Rect::new((x, y).into(), (width, height).into());
                    entry.pending.push((window, rect));
                }
            }
            preview::Request::Apply => {
                if let Some(entry) = state.protocols.previews.entry(resource) {
                    entry.shown = std::mem::take(&mut entry.pending);
                    state.queue_redraw();
                }
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Wlwm, _: ClientId, resource: &Preview) {
        state
            .protocols
            .previews
            .0
            .retain(|entry| entry.object != *resource);
        state.queue_redraw();
    }
}

/// Lado de `size` achicado para entrar en `rect`, sin deformarlo ni agrandarlo, y centrado.
/// Devuelve la escala y el lugar que ocupa.
pub fn fit(size: (i32, i32), rect: Rect) -> (f64, Rect) {
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let scale = (f64::from(rect.size.w) / width)
        .min(f64::from(rect.size.h) / height)
        .min(1.0);
    let side = |length: f64| ((length * scale).round() as i32).max(1);
    let (width, height) = (side(width), side(height));
    let loc = (
        rect.loc.x + (rect.size.w - width) / 2,
        rect.loc.y + (rect.size.h - height) / 2,
    );
    (scale, Rect::new(loc.into(), (width, height).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_shrink_without_distortion() {
        let rect = Rect::new((10, 20).into(), (200, 120).into());
        let at = |x: i32, y: i32, w: i32, h: i32| Rect::new((x, y).into(), (w, h).into());
        assert_eq!(fit((800, 240), rect), (0.25, at(10, 50, 200, 60)));
        assert_eq!(fit((100, 240), rect), (0.5, at(85, 20, 50, 120)));
        assert_eq!(fit((100, 60), rect), (1.0, at(60, 50, 100, 60)));
        assert_eq!(fit((0, 0), rect), (1.0, at(109, 79, 1, 1)));
    }
}
