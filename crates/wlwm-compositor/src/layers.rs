//! `wlr-layer-shell`: barras, paneles, menús del shell y fondo de pantalla.

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{LayerSurface, PopupKind, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    wayland::{
        compositor::{get_parent, with_states},
        shell::{
            wlr_layer::{
                Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};
use tracing::debug;

use crate::Wlwm;

impl WlrLayerShellHandler for Wlwm {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.protocols.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .filter(|output| self.screens.iter().any(|screen| screen.output == *output))
            .or_else(|| self.current_output());
        let Some(output) = output else {
            surface.send_close();
            return;
        };
        let layer = LayerSurface::new(surface, namespace);
        if let Err(error) = layer_map_for_output(&output).map_layer(&layer) {
            debug!(%error, "se ignoró un panel");
        }
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        // Al crearse todavía no tenía superficie madre, así que recién ahora se puede ubicar.
        self.unconstrain_popup(&popup);
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(popup)) {
            debug!(%error, "se ignoró un menú de un panel");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        if self
            .focused_layer
            .as_ref()
            .is_some_and(|layer| *layer.layer_surface() == surface)
        {
            self.focused_layer = None;
        }
        for screen in &self.screens {
            let mut map = layer_map_for_output(&screen.output);
            let found = map
                .layers()
                .find(|layer| *layer.layer_surface() == surface)
                .cloned();
            if let Some(layer) = found {
                map.unmap_layer(&layer);
            }
        }
        self.arrange_all();
        self.refresh_keyboard_focus();
        self.refresh_pointer();
    }
}

impl Wlwm {
    /// Monitor y panel al que pertenece una superficie.
    pub(crate) fn layer_for(&self, surface: &WlSurface) -> Option<(Output, LayerSurface)> {
        self.screens.iter().find_map(|screen| {
            let map = layer_map_for_output(&screen.output);
            let layer = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)?;
            Some((screen.output.clone(), layer.clone()))
        })
    }

    /// Verdadero si `surface` es un panel.
    pub(crate) fn commit_layer(&mut self, surface: &WlSurface) -> bool {
        let Some((output, layer)) = self.layer_for(surface) else {
            return false;
        };
        let usable = self.usable(Some(&output));
        layer_map_for_output(&output).arrange();
        let configured = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .and_then(|data| data.lock().ok())
                .is_some_and(|data| data.initial_configure_sent)
        });
        if !configured {
            layer.layer_surface().send_configure();
        }
        if self.usable(Some(&output)) != usable {
            self.arrange_all();
        }
        // El teclado puede cambiar de dueño al aparecer, ocultarse o cambiar de modo.
        self.refresh_keyboard_focus();
        let shown = with_renderer_surface_state(surface, |state| state.buffer().is_some());
        if self.focused_layer.as_ref() == Some(&layer) && shown != Some(true) {
            self.focused_layer = None;
            self.refresh_keyboard_focus();
        }
        if shown == Some(true) && self.is_newly_under_pointer(&output, &layer) {
            self.refresh_pointer();
        }
        true
    }

    /// El panel apareció o creció debajo de un puntero quieto, que sigue en otra cosa.
    fn is_newly_under_pointer(&self, output: &Output, layer: &LayerSurface) -> bool {
        let Some(pointer) = self.seat.get_pointer().filter(|pointer| !pointer.is_grabbed()) else {
            return false;
        };
        let focus = pointer.current_focus();
        let ours = |surface: &WlSurface| {
            let root = std::iter::successors(Some(surface.clone()), get_parent).last();
            root.as_ref() == Some(layer.wl_surface())
        };
        if focus.as_ref().is_some_and(ours) {
            return false;
        }
        let origin = self.space.output_geometry(output).map(|area| area.loc);
        let place = layer_map_for_output(output).layer_geometry(layer);
        place.zip(origin).is_some_and(|(mut place, origin)| {
            place.loc += origin;
            place.to_f64().contains(pointer.current_location())
        })
    }
}
