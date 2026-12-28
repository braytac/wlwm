//! Monitores: ubicación, escala y área útil.

use std::time::Duration;

use smithay::{
    desktop::{PopupManager, layer_map_for_output},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{backend::GlobalId, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Physical, Point, Size, Transform},
    wayland::{
        compositor::{SurfaceData, send_surface_state, with_surface_tree_downward},
        fractional_scale::with_fractional_scale,
    },
};
use tracing::warn;

use crate::{
    Wlwm,
    geometry::{Layout, Rect, keep_reachable, nearest},
    state::Screen,
    window,
};

/// Cuánto se conserva el global de un monitor desconectado.
const GLOBAL_GRACE: Duration = Duration::from_secs(5);

impl Wlwm {
    /// Suma un monitor. Su modo ya tiene que estar definido.
    pub fn add_output(&mut self, output: &Output) {
        let global = output.create_global::<Self>(&self.display);
        self.screens.push(Screen::new(output.clone(), global));
        self.place_outputs();
    }

    /// Crea y suma un monitor que no es de hardware: la ventana anidada, o uno de prueba.
    pub fn add_virtual_output(
        &mut self,
        name: &str,
        size: Size<i32, Physical>,
        transform: Transform,
    ) -> Output {
        let output = Output::new(
            name.to_owned(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "wlwm".into(),
                model: name.to_owned(),
                serial_number: String::new(),
            },
        );
        let mode = virtual_mode(size);
        output.change_current_state(Some(mode), Some(transform), None, None);
        output.set_preferred(mode);
        self.add_output(&output);
        output
    }

    /// Quita un monitor. Sus ventanas pasan a otro.
    pub fn remove_output(&mut self, output: &Output) {
        for layer in layer_map_for_output(output).layers() {
            layer.layer_surface().send_close();
        }
        self.space.unmap_output(output);
        self.cover(output, true);
        if let Some(index) = self.screens.iter().position(|screen| screen.output == *output) {
            let screen = self.screens.remove(index);
            self.retire_global(screen.global);
        }
        if self.snap.as_ref().is_some_and(|(o, _)| o == output) {
            self.snap = None;
        }
        self.place_outputs();
    }

    pub fn resize_output(&mut self, output: &Output, size: Size<i32, Physical>) {
        let mode = virtual_mode(size);
        output.set_preferred(mode);
        self.set_output_mode(output, mode);
    }

    pub(crate) fn set_output_mode(&mut self, output: &Output, mode: Mode) {
        output.change_current_state(Some(mode), None, None, None);
        self.place_outputs();
    }

    /// Deja de anunciar un monitor. Lo borra más tarde, porque un cliente que todavía no se
    /// enteró puede estar pidiéndolo, y para él sería un error fatal.
    fn retire_global(&mut self, global: GlobalId) {
        self.display.disable_global::<Self>(global.clone());
        let timer = Timer::from_duration(GLOBAL_GRACE);
        let removed = self.loop_handle.insert_source(timer, move |_, _, state| {
            state.display.remove_global::<Self>(global.clone());
            TimeoutAction::Drop
        });
        if let Err(error) = removed {
            warn!(%error, "no se pudo programar el retiro de un monitor");
        }
    }

    /// Ubica los monitores según la configuración; los que no figuran van en fila, a la derecha.
    pub(crate) fn place_outputs(&mut self) {
        let mut right = 0;
        for screen in &mut self.screens {
            let output = &screen.output;
            let config = self.config.output(&output.name());
            let scale = config.map_or(1.0, |c| c.scale);
            if output.current_scale().fractional_scale() != scale {
                output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
            }
            screen.turn = turn(config.map_or(0, |c| c.rotation));
            // Con la imagen espejada, el giro va para el otro lado.
            let turn = match screen.upright.flipped() {
                true => screen.turn.invert(),
                false => screen.turn,
            };
            let transform = turn + screen.upright;
            if output.current_transform() != transform {
                output.change_current_state(None, Some(transform), None, None);
            }
            let position: Point<i32, Logical> = config
                .and_then(|c| c.position)
                .map_or((right, 0).into(), |[x, y]| (x, y).into());
            output.change_current_state(None, None, None, Some(position));
            self.space.map_output(output, position);
            let width = self.space.output_geometry(output).map_or(0, |rect| rect.size.w);
            right = right.max(position.x + width);
        }
        self.arrange_all();
        self.refresh_pointer();
        self.notice_outputs();
    }

    /// Reacomoda paneles y ventanas después de un cambio de monitores o de área útil.
    pub(crate) fn arrange_all(&mut self) {
        for screen in &self.screens {
            layer_map_for_output(&screen.output).arrange();
        }
        if self.screens.is_empty() {
            return;
        }
        self.size_lock();
        for window in self.recent.clone() {
            if window::data(&window).layout.get() == Layout::Floating {
                self.bring_into_view(&window);
            } else {
                self.arrange(&window);
            }
        }
        self.queue_redraw();
    }

    /// Corre una ventana libre si quedó fuera de todos los monitores.
    fn bring_into_view(&mut self, window: &smithay::desktop::Window) {
        let content = self.content(window);
        let area = self.usable(self.output_of(window).as_ref());
        let loc = keep_reachable(content, self.shape(window).trim, area);
        self.place(window, loc);
    }

    pub fn output_rect(&self, output: &Output) -> Rect {
        self.space.output_geometry(output).unwrap_or_default()
    }

    /// Lo que dejan libre las barras y paneles.
    pub(crate) fn usable(&self, output: Option<&Output>) -> Rect {
        let Some(output) = output else {
            return Rect::default();
        };
        let mut zone = layer_map_for_output(output).non_exclusive_zone();
        zone.loc += self.output_rect(output).loc;
        zone
    }

    /// Monitor que contiene `point`, o el más cercano.
    pub(crate) fn output_at(&self, point: Point<f64, Logical>) -> Option<Output> {
        let rects = self.output_rects();
        let point = nearest(&rects, point)?;
        let index = rects.iter().position(|rect| rect.to_f64().contains(point))?;
        Some(self.screens[index].output.clone())
    }

    /// Área útil del monitor que contiene `point`.
    pub(crate) fn bounds(&self, point: Point<f64, Logical>) -> Rect {
        self.usable(self.output_at(point).as_ref())
    }

    pub fn outputs(&self) -> impl Iterator<Item = &Output> {
        self.screens.iter().map(|screen| &screen.output)
    }

    pub(crate) fn output_rects(&self) -> Vec<Rect> {
        self.screens
            .iter()
            .map(|screen| self.output_rect(&screen.output))
            .collect()
    }

    /// Monitor donde está el puntero: ahí se abren las ventanas nuevas.
    pub(crate) fn current_output(&self) -> Option<Output> {
        self.output_at(self.seat.get_pointer()?.current_location())
    }

    /// Dice a cada superficie la escala del monitor en el que está, la mayor si son varios.
    pub(crate) fn update_scales(&self) {
        for window in self.space.elements() {
            let scale = self
                .space
                .outputs_for_element(window)
                .iter()
                .map(|output| output.current_scale().fractional_scale())
                .reduce(f64::max);
            if let (Some(scale), Some(toplevel)) = (scale, window.toplevel()) {
                send_scale(toplevel.wl_surface(), scale);
            }
        }
        for screen in &self.screens {
            let scale = screen.output.current_scale().fractional_scale();
            if let Some(surface) = self.protocols.lock.surface_on(&screen.output) {
                send_scale(surface, scale);
            }
            for layer in layer_map_for_output(&screen.output).layers() {
                send_scale(layer.wl_surface(), scale);
            }
        }
    }
}

/// Un giro de `rotation` grados hacia la derecha. Wayland los nombra hacia la izquierda.
pub(crate) fn turn(rotation: u16) -> Transform {
    match rotation {
        90 => Transform::_270,
        180 => Transform::_180,
        270 => Transform::_90,
        _ => Transform::Normal,
    }
}

fn virtual_mode(size: Size<i32, Physical>) -> Mode {
    Mode {
        size,
        refresh: 60_000,
    }
}

fn send_scale(surface: &WlSurface, scale: f64) {
    let send = |surface: &WlSurface, states: &SurfaceData| {
        send_surface_state(surface, states, scale.ceil() as i32, Transform::Normal);
        with_fractional_scale(states, |fractional| fractional.set_preferred_scale(scale));
    };
    let tree = |surface: &WlSurface| {
        with_surface_tree_downward(
            surface,
            (),
            |_, _, _| smithay::wayland::compositor::TraversalAction::DoChildren(()),
            |surface, states, _| send(surface, states),
            |_, _, _| true,
        );
    };
    tree(surface);
    for (popup, _) in PopupManager::popups_for_surface(surface) {
        tree(popup.wl_surface());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_right_moves_the_top_left_corner_to_the_right() {
        let seen: Size<i32, Physical> = (800, 1280).into();
        let corner = |rotation| turn(rotation).invert().transform_point_in((0, 0).into(), &seen);
        assert_eq!(corner(90), (1280, 0).into());
        assert_eq!(corner(270), (0, 800).into());
    }
}
