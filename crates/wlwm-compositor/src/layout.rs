//! Manejo de ventanas: acomodar, minimizar, activar y escritorios virtuales.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State,
    utils::{IsAlive, Logical, Point, Size},
};

use crate::{
    Wlwm,
    geometry::{
        Direction, Layout, Rect, Step, Trim, Zone, cascade, centered, content_rect, frame_rect,
        keep_reachable, snap_step, zone_rect,
    },
    state::Switcher,
    window::{self, data},
};

/// Máximo de escritorios virtuales.
const MAX_DESKTOPS: usize = 32;

impl Wlwm {
    /// Rectángulo del contenido, esté o no a la vista.
    pub(crate) fn content(&self, window: &Window) -> Rect {
        self.space
            .element_geometry(window)
            .unwrap_or_else(|| Rect::new(data(window).loc.get(), window.geometry().size))
    }

    pub(crate) fn is_shown(&self, window: &Window) -> bool {
        self.space.elements().any(|w| w == window)
    }

    /// Mueve una ventana sin cambiar su orden.
    pub(crate) fn place(&mut self, window: &Window, loc: Point<i32, Logical>) {
        data(window).loc.set(loc);
        self.space.relocate_element(window, loc);
        self.queue_redraw();
    }

    /// Monitor de una ventana: donde está acomodada, o el que contiene su centro.
    pub(crate) fn output_of(&self, window: &Window) -> Option<Output> {
        let assigned = data(window).output.borrow().clone();
        if data(window).layout.get() != Layout::Floating
            && let Some(output) = assigned
            && self.screens.iter().any(|screen| screen.output == output)
        {
            return Some(output);
        }
        let content = self.content(window);
        let center = content.loc.to_f64() + content.size.to_f64().downscale(2.0).to_point();
        self.output_at(center)
    }

    /// Cambia cómo se acomoda una ventana; `None` la deja en su monitor.
    pub(crate) fn set_layout(&mut self, window: &Window, layout: Layout, output: Option<Output>) {
        let saved = data(window);
        let output = output.or_else(|| self.output_of(window));
        let previous = saved.layout.get();
        let mapped = self.recent.contains(window);
        if previous == Layout::Floating && layout != Layout::Floating && mapped {
            saved.restore.set(Some(self.content(window)));
        }
        saved.resize.set(None);
        if layout != Layout::Floating {
            saved.layout.set(layout);
            *saved.output.borrow_mut() = output;
            self.arrange(window);
        } else if previous != Layout::Floating {
            let area = self.usable(output.as_ref());
            saved.layout.set(Layout::Floating);
            let restore = saved.restore.take();
            self.configure(window, restore.map(|rect| rect.size));
            if mapped {
                let trim = window::shape(window).trim;
                let rect = restore.unwrap_or_else(|| {
                    let size = window.geometry().size;
                    Rect::new(cascade(size, trim, area, self.opened), size)
                });
                self.place(window, keep_reachable(rect, trim, area));
            }
        }
        self.refresh_pointer();
    }

    /// Lleva una ventana acomodada a su lugar en el monitor.
    pub(crate) fn arrange(&mut self, window: &Window) {
        let output = self.output_of(window);
        let Some(rect) = output.as_ref().and_then(|output| self.target(window, output)) else {
            return;
        };
        *data(window).output.borrow_mut() = output;
        self.configure(window, Some(rect.size));
        self.place(window, rect.loc);
    }

    /// Contenido que le toca según cómo está acomodada.
    fn target(&self, window: &Window, output: &Output) -> Option<Rect> {
        let area = self.usable(Some(output));
        let frame = match data(window).layout.get() {
            Layout::Floating => return None,
            Layout::Fullscreen => return Some(self.output_rect(output)),
            Layout::Maximized => area,
            Layout::Snapped(zone) => zone_rect(area, zone),
        };
        Some(content_rect(frame, window::shape(window).trim))
    }

    /// Manda al cliente su tamaño y su estado; `None` lo deja elegir el tamaño.
    pub(crate) fn configure(&mut self, window: &Window, size: Option<Size<i32, Logical>>) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let layout = data(window).layout.get();
        // Un estado acoplado hace que el cliente ocupe justo el tamaño pedido.
        let (left, right, top, bottom) = match layout {
            Layout::Snapped(zone) => (
                !matches!(zone, Zone::Right | Zone::TopRight | Zone::BottomRight),
                !matches!(zone, Zone::Left | Zone::TopLeft | Zone::BottomLeft),
                !matches!(zone, Zone::BottomLeft | Zone::BottomRight),
                !matches!(zone, Zone::TopLeft | Zone::TopRight),
            ),
            _ => (false, false, false, false),
        };
        toplevel.with_pending_state(|pending| {
            pending.size = size;
            for (state, set) in [
                (State::Maximized, layout == Layout::Maximized),
                (State::Fullscreen, layout == Layout::Fullscreen),
                (State::TiledLeft, left),
                (State::TiledRight, right),
                (State::TiledTop, top),
                (State::TiledBottom, bottom),
            ] {
                if set {
                    pending.states.set(state);
                } else {
                    pending.states.unset(state);
                }
            }
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    /// Muestra una ventana que acaba de adjuntar su primer contenido.
    pub(crate) fn map_window(&mut self, window: Window) {
        let size = window.geometry().size;
        let trim = window::shape(&window).trim;
        let parent = window::parent(&window)
            .and_then(|surface| self.window_for(&surface))
            .cloned();
        let output = parent
            .as_ref()
            .and_then(|parent| self.output_of(parent))
            .or_else(|| self.current_output());
        let area = self.usable(output.as_ref());
        let loc = match &parent {
            Some(parent) => {
                let loc = centered(size, self.content(parent));
                keep_reachable(Rect::new(loc, size), trim, area)
            }
            None => {
                self.opened += 1;
                cascade(size, trim, area, self.opened - 1)
            }
        };
        let saved = data(&window);
        saved.loc.set(loc);
        saved.minimized.set(false);
        saved.desktop.set(
            parent
                .as_ref()
                .map_or(self.desktop, |parent| data(parent).desktop.get()),
        );
        self.recent.insert(0, window.clone());
        self.cleared.clear();
        if saved.layout.get() != Layout::Floating {
            // Pidió abrirse maximizada: el tamaño que trae no es el que quiere al restaurarse.
            saved.restore.set(None);
            self.arrange(&window);
        }
        self.sync_visibility(&window);
        self.focus(Some(&window));
        self.refresh_pointer();
    }

    /// Quita una ventana que se cerró o dejó de tener contenido.
    pub(crate) fn unmap_window(&mut self, window: &Window) {
        self.space.unmap_elem(window);
        self.recent.retain(|w| w != window);
        self.cleared.retain(|w| w != window);
        self.last_title_click = None;
        data(window).resize.set(None);
        if self.menu.as_ref().is_some_and(|menu| menu.window == *window) {
            self.menu = None;
        }
        if self.active.as_ref() == Some(window) {
            self.focus_next();
        }
        self.queue_redraw();
        self.refresh_pointer();
    }

    /// Muestra u oculta según el escritorio y si está minimizada.
    fn sync_visibility(&mut self, window: &Window) {
        let saved = data(window);
        let visible = !saved.minimized.get() && saved.desktop.get() == self.desktop;
        if visible == self.is_shown(window) {
            return;
        }
        if visible {
            self.space.map_element(window.clone(), saved.loc.get(), false);
        } else {
            saved.loc.set(self.content(window).loc);
            saved.resize.set(None);
            self.space.unmap_elem(window);
        }
        self.queue_redraw();
    }

    /// Ventanas que cuelgan de `window`, a cualquier profundidad.
    fn descendants(&self, window: &Window) -> Vec<Window> {
        let mut found = vec![window.clone()];
        let mut index = 0;
        while index < found.len() {
            let current = found[index].clone();
            for candidate in self.recent.iter().rev() {
                let is_child = window::parent(candidate).is_some_and(|p| window::owns(&current, &p));
                if is_child && !found.contains(candidate) {
                    found.push(candidate.clone());
                }
            }
            index += 1;
        }
        found.remove(0);
        found
    }

    /// Enfoca una ventana y la trae al frente con sus diálogos; `None` quita el foco.
    pub(crate) fn focus(&mut self, window: Option<&Window>) {
        self.focused_layer = None;
        self.active = window.cloned();
        if let Some(window) = window {
            self.space.raise_element(window, false);
            for child in self.descendants(window) {
                self.space.raise_element(&child, false);
            }
            if self.switcher.is_none() {
                self.mark_recent(window);
            }
        }
        for other in self.recent.clone() {
            other.set_activated(Some(&other) == window);
            if let Some(toplevel) = other.toplevel()
                && toplevel.is_initial_configure_sent()
            {
                toplevel.send_pending_configure();
            }
        }
        self.refresh_keyboard_focus();
        self.queue_redraw();
    }

    fn mark_recent(&mut self, window: &Window) {
        if let Some(index) = self.recent.iter().position(|w| w == window) {
            let window = self.recent.remove(index);
            self.recent.insert(0, window);
        }
    }

    /// Pasa el foco a la última ventana usada que siga a la vista.
    fn focus_next(&mut self) {
        let next = self.recent.iter().find(|w| self.is_shown(w)).cloned();
        self.focus(next.as_ref());
    }

    /// Trae una ventana a la vista, esté minimizada o en otro escritorio, y la enfoca.
    pub(crate) fn activate(&mut self, window: &Window) {
        if !self.recent.contains(window) {
            return;
        }
        let desktop = data(window).desktop.get();
        if desktop != self.desktop {
            self.show_desktop(desktop);
        }
        if data(window).minimized.get() {
            self.cleared.clear();
            self.set_minimized(window, false);
        }
        self.focus(Some(window));
        self.refresh_pointer();
    }

    fn set_minimized(&mut self, window: &Window, minimized: bool) {
        for window in std::iter::once(window.clone()).chain(self.descendants(window)) {
            data(&window).minimized.set(minimized);
            self.sync_visibility(&window);
            if !minimized && data(&window).layout.get() != Layout::Floating {
                self.arrange(&window);
            }
        }
    }

    pub(crate) fn minimize(&mut self, window: &Window) {
        // Un diálogo se minimiza junto con su ventana.
        let mut root = window.clone();
        for _ in 0..self.recent.len() {
            match window::parent(&root).and_then(|parent| self.window_for(&parent)) {
                Some(parent) => root = parent.clone(),
                None => break,
            }
        }
        self.set_minimized(&root, true);
        if self.active.as_ref().is_some_and(|active| !self.is_shown(active)) {
            self.focus_next();
        }
        self.refresh_pointer();
    }

    pub(crate) fn toggle_maximized(&mut self, window: &Window) {
        let layout = match data(window).layout.get() {
            Layout::Maximized => Layout::Floating,
            _ if window::shape(window).maximizable => Layout::Maximized,
            _ => return,
        };
        self.set_layout(window, layout, None);
    }

    /// Entra o sale de pantalla completa. Al salir vuelve a como estaba.
    pub(crate) fn set_fullscreen(&mut self, window: &Window, fullscreen: bool, output: Option<Output>) {
        let current = data(window).layout.get() == Layout::Fullscreen;
        if fullscreen && (!current || output.is_some()) {
            if !current {
                data(window).before_fullscreen.set(data(window).layout.get());
            }
            self.set_layout(window, Layout::Fullscreen, output);
        } else if !fullscreen && current {
            self.set_layout(window, data(window).before_fullscreen.get(), None);
        }
    }

    /// Super y una flecha.
    pub(crate) fn snap_window(&mut self, window: &Window, direction: Direction) {
        match snap_step(data(window).layout.get(), direction) {
            Step::Keep => {}
            Step::Minimize => self.minimize(window),
            Step::Layout(Layout::Floating) => self.set_layout(window, Layout::Floating, None),
            Step::Layout(layout) if window::shape(window).maximizable => {
                self.set_layout(window, layout, None)
            }
            Step::Layout(_) => {}
        }
    }

    /// Lleva una ventana al monitor de al lado, a la misma altura relativa.
    pub(crate) fn move_to_monitor(&mut self, window: &Window, direction: Direction) {
        let Some(current) = self.output_of(window) else {
            return;
        };
        let from = self.output_rect(&current);
        let next = self
            .screens
            .iter()
            .map(|screen| (self.output_rect(&screen.output), screen.output.clone()))
            .filter(|(rect, _)| match direction {
                Direction::Left => rect.loc.x < from.loc.x,
                _ => rect.loc.x > from.loc.x,
            })
            .min_by_key(|(rect, _)| (rect.loc.x - from.loc.x).abs());
        let Some((to, output)) = next else {
            return;
        };
        if data(window).layout.get() == Layout::Floating {
            let mut content = self.content(window);
            content.loc += to.loc - from.loc;
            let area = self.usable(Some(&output));
            let trim = window::shape(window).trim;
            let loc = keep_reachable(content, trim, area);
            self.place(window, loc);
        } else {
            if let Some(mut restore) = data(window).restore.get() {
                restore.loc += to.loc - from.loc;
                data(window).restore.set(Some(restore));
            }
            *data(window).output.borrow_mut() = Some(output);
            self.arrange(window);
        }
        self.refresh_pointer();
    }

    /// Super+D: minimiza todo, o deshace la vez anterior.
    pub(crate) fn toggle_show_desktop(&mut self) {
        let cleared = std::mem::take(&mut self.cleared);
        if cleared.is_empty() {
            let shown: Vec<_> = self.space.elements().cloned().collect();
            for window in &shown {
                data(window).minimized.set(true);
                self.sync_visibility(window);
            }
            self.cleared = shown;
            self.focus(None);
        } else {
            for window in cleared.iter().filter(|w| w.alive()) {
                data(window).minimized.set(false);
                self.sync_visibility(window);
            }
            self.focus_next();
        }
        self.refresh_pointer();
    }

    /// Alt+Tab. La elección queda firme al soltar Alt.
    pub(crate) fn switch_window(&mut self, forward: bool) {
        let mut switcher = self.switcher.take().unwrap_or_else(|| Switcher {
            order: self
                .recent
                .iter()
                .filter(|w| data(w).desktop.get() == self.desktop && window::parent(w).is_none())
                .cloned()
                .collect(),
            // Sin ventana activa, la primera es la última que se usó.
            index: 0,
            was_minimized: false,
        });
        let first = self.active.is_none() && !switcher.was_minimized;
        switcher.order.retain(|w| w.alive());
        let count = switcher.order.len();
        if count == 0 {
            return;
        }
        switcher.index = switcher.index.min(count - 1);
        if switcher.was_minimized {
            let current = switcher.order[switcher.index].clone();
            self.set_minimized(&current, true);
        }
        if !first {
            switcher.index = (switcher.index + if forward { 1 } else { count - 1 }) % count;
        }
        let next = switcher.order[switcher.index].clone();
        switcher.was_minimized = data(&next).minimized.get();
        self.switcher = Some(switcher);
        self.activate(&next);
    }

    /// Se soltó Alt: la ventana elegida pasa a ser la última usada.
    pub(crate) fn finish_switch(&mut self) {
        if self.switcher.take().is_some()
            && let Some(active) = self.active.clone()
        {
            self.mark_recent(&active);
        }
    }

    pub(crate) fn show_desktop(&mut self, desktop: usize) {
        if desktop >= self.desktop_count || desktop == self.desktop {
            return;
        }
        self.desktop = desktop;
        self.cleared.clear();
        self.menu = None;
        // De la menos usada a la más usada, para que esta quede adelante.
        for window in self.recent.clone().iter().rev() {
            self.sync_visibility(window);
        }
        self.focus_next();
        self.refresh_pointer();
    }

    pub(crate) fn new_desktop(&mut self) {
        if self.desktop_count < MAX_DESKTOPS {
            self.desktop_count += 1;
            self.show_desktop(self.desktop_count - 1);
        }
    }

    /// Cierra el escritorio actual. Sus ventanas pasan al anterior.
    pub(crate) fn close_desktop(&mut self) {
        if self.desktop_count == 1 {
            return;
        }
        let closed = self.desktop;
        self.desktop = closed.saturating_sub(1);
        self.desktop_count -= 1;
        for window in self.recent.clone().iter().rev() {
            let desktop = data(window).desktop.get();
            if desktop > closed || (desktop == closed && closed > 0) {
                data(window).desktop.set(desktop - 1);
            }
            self.sync_visibility(window);
        }
        self.focus_next();
        self.refresh_pointer();
    }

    /// Estado de cada ventana, de la última usada a la primera. Para las pruebas.
    pub fn describe(&self) -> Vec<WindowInfo> {
        self.recent
            .iter()
            .map(|window| WindowInfo {
                content: self.content(window),
                frame: frame_rect(self.content(window), window::shape(window).trim),
                trim: window::shape(window).trim,
                layout: data(window).layout.get(),
                minimized: data(window).minimized.get(),
                desktop: data(window).desktop.get(),
                shown: self.is_shown(window),
                active: self.active.as_ref() == Some(window),
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub content: Rect,
    pub frame: Rect,
    pub trim: Trim,
    pub layout: Layout,
    pub minimized: bool,
    pub desktop: usize,
    pub shown: bool,
    pub active: bool,
}
