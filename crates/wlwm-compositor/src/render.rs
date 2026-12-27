//! Arma la lista de lo que se ve en un monitor.

use std::sync::Mutex;

use smithay::{
    backend::renderer::{
        element::{
            AsRenderElements, Kind,
            memory::MemoryRenderBufferRenderElement,
            render_elements,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
        gles::{GlesError, GlesRenderer},
    },
    desktop::layer_map_for_output,
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Physical, Point, Scale},
    wayland::{compositor::with_states, shell::wlr_layer::Layer},
};

use crate::{
    Wlwm,
    frame::Look,
    geometry::{FramePart, Layout, Rect, zone_rect},
    paint::Fonts,
    theme::SNAP_PREVIEW,
    window,
};

render_elements! {
    pub Element<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
}

/// Dibuja un cursor con nombre. Lo implementa el backend que no tiene un escritorio debajo.
pub trait NamedCursor {
    fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        icon: smithay::input::pointer::CursorIcon,
        position: Point<f64, Physical>,
        scale: f64,
    ) -> Result<Vec<Element>, GlesError>;
}

struct View<'a> {
    renderer: &'a mut GlesRenderer,
    fonts: &'a mut Fonts,
    output: &'a Output,
    /// Rectángulo del monitor en el espacio de todos.
    rect: Rect,
    scale: f64,
    elements: Vec<Element>,
}

/// Todo lo visible en `output`, de adelante hacia atrás.
pub fn elements(
    renderer: &mut GlesRenderer,
    state: &mut Wlwm,
    output: &Output,
    cursor: Option<&mut dyn NamedCursor>,
) -> Result<Vec<Element>, GlesError> {
    let mut fonts = state.fonts.take().unwrap_or_default();
    let mut view = View {
        renderer,
        fonts: &mut fonts,
        output,
        rect: state.output_rect(output),
        scale: output.current_scale().fractional_scale(),
        elements: Vec::new(),
    };
    let result = view.collect(state, cursor);
    let elements = view.elements;
    state.fonts = Some(fonts);
    result.map(|()| elements)
}

impl View<'_> {
    fn collect(&mut self, state: &mut Wlwm, cursor: Option<&mut dyn NamedCursor>) -> Result<(), GlesError> {
        self.pointer(state, cursor)?;
        self.menu(state)?;
        self.layers(Layer::Overlay);
        let covered = state.is_covered(self.output);
        if !covered {
            self.layers(Layer::Top);
        }
        self.windows(state)?;
        if covered {
            self.layers(Layer::Top);
        }
        self.layers(Layer::Bottom);
        self.layers(Layer::Background);
        Ok(())
    }

    fn physical(&self, loc: Point<i32, Logical>) -> Point<i32, Physical> {
        (loc - self.rect.loc).to_physical_precise_round(self.scale)
    }

    fn pointer(&mut self, state: &Wlwm, cursor: Option<&mut dyn NamedCursor>) -> Result<(), GlesError> {
        let Some(pointer) = state.seat.get_pointer() else {
            return Ok(());
        };
        let position = pointer.current_location() - self.rect.loc.to_f64();
        match state.cursor() {
            CursorImageStatus::Surface(surface) if surface.alive() => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<Mutex<CursorImageAttributes>>()
                        .and_then(|attributes| attributes.lock().ok().map(|a| a.hotspot))
                        .unwrap_or_default()
                });
                self.surface(&surface, position - hotspot.to_f64(), Kind::Cursor);
            }
            CursorImageStatus::Named(icon) => {
                if let Some(cursor) = cursor {
                    let position = position.to_physical(self.scale);
                    self.elements
                        .extend(cursor.elements(self.renderer, icon, position, self.scale)?);
                }
            }
            _ => {}
        }
        if let Some(icon) = state.drag_icon.as_ref().filter(|icon| icon.alive()) {
            self.surface(icon, position, Kind::Unspecified);
        }
        Ok(())
    }

    fn surface(&mut self, surface: &WlSurface, position: Point<f64, Logical>, kind: Kind) {
        let scale = Scale::from(self.scale);
        let loc: Point<i32, Physical> = position.to_physical(scale).to_i32_round();
        let elements = render_elements_from_surface_tree(self.renderer, surface, loc, scale, 1.0, kind);
        self.elements.extend(elements.into_iter().map(Element::Surface));
    }

    fn menu(&mut self, state: &mut Wlwm) -> Result<(), GlesError> {
        let Some(menu) = &mut state.menu else {
            return Ok(());
        };
        let rect = menu.rect;
        if !rect.overlaps(self.rect) {
            return Ok(());
        }
        let loc = self.physical(rect.loc).to_f64();
        if let Some(buffer) = menu.buffer(self.fonts, self.scale) {
            self.elements
                .push(Element::Memory(MemoryRenderBufferRenderElement::from_buffer(
                    self.renderer,
                    loc,
                    buffer,
                    None,
                    None,
                    Some(rect.size),
                    Kind::Unspecified,
                )?));
        }
        Ok(())
    }

    fn layers(&mut self, layer: Layer) {
        let map = layer_map_for_output(self.output);
        for surface in map.layers_on(layer).rev() {
            let Some(rect) = map.layer_geometry(surface) else {
                continue;
            };
            let loc = rect.loc.to_physical_precise_round(self.scale);
            self.elements
                .extend(AsRenderElements::<GlesRenderer>::render_elements::<Element>(
                    surface,
                    self.renderer,
                    loc,
                    Scale::from(self.scale),
                    1.0,
                ));
        }
    }

    fn windows(&mut self, state: &Wlwm) -> Result<(), GlesError> {
        let focused = state.focused();
        let mut snap = state.snap.as_ref().filter(|(output, _)| output == self.output);
        for window in state.space.elements().rev() {
            let Some(content) = state.space.element_geometry(window) else {
                continue;
            };
            let origin = content.loc - window.geometry().loc;
            let loc = self.physical(origin);
            self.elements
                .extend(AsRenderElements::<GlesRenderer>::render_elements::<Element>(
                    window,
                    self.renderer,
                    loc,
                    Scale::from(self.scale),
                    1.0,
                ));

            let shape = window::shape(window);
            let hovered = match &state.hovered {
                Some((w, FramePart::Button(button))) if w == window => Some(*button),
                _ => None,
            };
            let look = Look {
                title: window::names(window).0,
                active: focused == Some(window),
                hovered,
                shape,
                maximized: window::data(window).layout.get() == Layout::Maximized,
            };
            let frame = window::data(window).frame.borrow_mut().elements(
                self.renderer,
                self.fonts,
                content,
                self.rect.loc,
                self.scale,
                look,
            )?;
            self.elements.extend(frame);

            // La vista previa va justo detrás de la ventana que se arrastra, la de adelante.
            if let Some((_, layout)) = snap.take() {
                self.snap_preview(state, *layout);
            }
        }
        Ok(())
    }

    fn snap_preview(&mut self, state: &Wlwm, layout: Layout) {
        let area = state.usable(Some(self.output));
        let rect = match layout {
            Layout::Snapped(zone) => zone_rect(area, zone),
            _ => area,
        };
        let buffer = SolidColorBuffer::new(rect.size, SNAP_PREVIEW);
        self.elements
            .push(Element::Solid(SolidColorRenderElement::from_buffer(
                &buffer,
                self.physical(rect.loc),
                self.scale,
                1.0,
                Kind::Unspecified,
            )));
    }
}
