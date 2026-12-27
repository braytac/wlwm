//! Superficies de la barra, los menús y los cuadros: dónde van y cuándo se dibujan.

use smithay_client_toolkit::{
    reexports::client::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerSurface},
    },
};
use tracing::warn;
use wlwm_protocols::preview::client::wlwm_preview_v1::WlwmPreviewV1;
use wlwm_theme::Alignment;
use wlwm_ui::{Node, Scene, Surface};

use super::{App, wanted};
use crate::{
    bar,
    menu::Menu,
    preview::Hover,
    run::{self, Run},
    view::Msg,
    worker::Request,
};

/// Lo que queda a la vista de una barra escondida, para poder traerla.
const EDGE: i32 = 2;

pub struct Panel {
    // Va antes que `layer`: se suelta primero, como pide el protocolo de escala.
    pub surface: Surface<Msg>,
    pub layer: LayerSurface,
    pub dirty: bool,
}

pub struct Bar {
    pub output: WlOutput,
    pub panel: Panel,
    pub hidden: bool,
}

pub enum Content {
    /// Lo dibuja el diseño que eligió la skin.
    Start,
    Run(Run),
    Menu(Menu),
    Hover(Hover),
}

pub struct Popup {
    pub content: Content,
    pub output: WlOutput,
    // También va antes que la superficie que usa.
    pub preview: Option<Preview>,
    pub panel: Panel,
    /// Esquina en el monitor.
    pub origin: (i32, i32),
    pub size: (i32, i32),
}

/// Miniaturas que dibuja el compositor sobre un panel.
pub struct Preview(pub WlwmPreviewV1);

impl Drop for Preview {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

impl App {
    /// Monitor principal: el que está en el origen, o el de más a la izquierda.
    pub fn primary(&self) -> Option<WlOutput> {
        self.outputs.outputs().min_by_key(|output| {
            let position = self
                .outputs
                .info(output)
                .map(|info| info.logical_position.unwrap_or(info.location));
            let (x, y) = position.unwrap_or((i32::MAX, i32::MAX));
            ((x, y) != (0, 0), x, y)
        })
    }

    pub fn output_named(&self, name: &str) -> Option<WlOutput> {
        self.outputs.outputs().find(|output| {
            let info = self.outputs.info(output);
            info.is_some_and(|info| info.name.as_deref() == Some(name))
        })
    }

    fn output_size(&self, output: &WlOutput) -> (i32, i32) {
        self.outputs
            .info(output)
            .and_then(|info| info.logical_size)
            .unwrap_or((0, 0))
    }

    /// Lugar libre arriba de la barra.
    pub fn room(&self, output: &WlOutput) -> (i32, i32) {
        let (width, height) = self.output_size(output);
        (width, (height - self.model.skin.taskbar.height).max(0))
    }

    /// Monitor en el que se está usando la barra.
    pub fn current_output(&self) -> Option<WlOutput> {
        let popup = self.popups.first().map(|popup| popup.output.clone());
        popup.or_else(|| self.pointer_output()).or_else(|| self.primary())
    }

    fn panel(&self, output: &WlOutput, layer: Layer, name: &str) -> Panel {
        let surface = self.compositor.create_surface(&self.qh);
        Panel {
            surface: Surface::new(surface.clone(), &self.ui, &self.qh),
            layer: self
                .layer_shell
                .create_layer_surface(&self.qh, surface, layer, Some(name), Some(output)),
            dirty: true,
        }
    }

    /// Crea las barras que faltan y quita las que sobran.
    pub fn sync_bars(&mut self) {
        let all: Vec<WlOutput> = self.outputs.outputs().collect();
        self.popups.retain(|popup| all.contains(&popup.output));
        let wanted = wanted(self.config.taskbar.monitors, all, self.primary());
        self.bars.retain(|bar| wanted.contains(&bar.output));
        for output in wanted {
            if self.bars.iter().any(|bar| bar.output == output) {
                continue;
            }
            let height = self.model.skin.taskbar.height;
            let panel = self.panel(&output, Layer::Top, "wlwm-taskbar");
            panel
                .layer
                .set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            panel.layer.set_size(0, height as u32);
            let reserved = if self.config.taskbar.autohide { 0 } else { height };
            panel.layer.set_exclusive_zone(reserved);
            panel.layer.commit();
            self.bars.push(Bar {
                output,
                panel,
                hidden: false,
            });
        }
    }

    fn show(&mut self, content: Content, output: &WlOutput, origin: (i32, i32), size: (i32, i32)) {
        let (_, height) = self.output_size(output);
        // El compositor le pone a cada uno la sombra de su forma.
        let name = match content {
            Content::Menu(_) => "wlwm-menu",
            Content::Hover(Hover::Tip(_)) => "wlwm-tip",
            _ => "wlwm-panel",
        };
        let panel = self.panel(output, Layer::Top, name);
        // Anclado abajo, el menú inicio puede crecer sin moverse.
        panel.layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT);
        panel.layer.set_margin(0, 0, height - origin.1 - size.1, origin.0);
        panel.layer.set_size(size.0 as u32, size.1 as u32);
        // Se ubica en el monitor entero, sin contar lo que reserva la barra.
        panel.layer.set_exclusive_zone(-1);
        if !matches!(content, Content::Hover(_)) {
            panel
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        }
        panel.layer.commit();
        self.popups.push(Popup {
            content,
            output: output.clone(),
            preview: None,
            panel,
            origin,
            size,
        });
    }

    pub fn close_popups(&mut self) {
        let started = self.start_size().is_some();
        self.popups.clear();
        self.stop_hovering();
        if started {
            self.redraw_bars();
        }
    }

    pub fn close_menu(&mut self) {
        self.popups
            .retain(|popup| !matches!(popup.content, Content::Menu(_)));
    }

    pub fn menu(&self) -> Option<&Menu> {
        self.popups.iter().find_map(|popup| match &popup.content {
            Content::Menu(menu) => Some(menu),
            _ => None,
        })
    }

    pub fn start_size(&self) -> Option<(i32, i32)> {
        self.popups
            .iter()
            .find(|popup| matches!(popup.content, Content::Start))
            .map(|popup| popup.size)
    }

    pub fn toggle_start(&mut self, output: &WlOutput, search: bool) {
        let open = self.start_size().is_some();
        self.close_popups();
        if open {
            return;
        }
        if search {
            self.start.search();
        } else {
            self.start.open();
        }
        let room = self.room(output);
        let margin = self.start.traits().margin;
        let free = (room.0 - 2 * margin, room.1 - 2 * margin);
        let size = self.start.size(self.model.store.start_size, free);
        let left = match self.model.skin.taskbar.alignment {
            Alignment::Left => margin,
            Alignment::Center => ((room.0 - size.0) / 2).max(0),
        };
        let top = (room.1 - margin - size.1).max(0);
        self.show(Content::Start, output, (left, top), size);
        self.redraw_bars();
    }

    /// Cambia el tamaño del menú inicio mientras se arrastra su borde.
    pub fn resize_start(&mut self, wanted: (i32, i32)) {
        let Some(output) = self.popups.first().map(|popup| popup.output.clone()) else {
            return;
        };
        let room = self.room(&output);
        let size = self.start.size(Some(wanted), room);
        for popup in &mut self.popups {
            if matches!(popup.content, Content::Start) && popup.size != size {
                popup.size = size;
                popup.origin.1 = room.1 - size.1;
                popup.panel.layer.set_size(size.0 as u32, size.1 as u32);
                popup.panel.layer.commit();
            }
        }
    }

    /// Abre un menú con una esquina en `at`: hacia arriba y centrado si sale de la barra o de un
    /// botón, hacia abajo si no.
    pub fn open_menu(&mut self, menu: Menu, output: &WlOutput, at: (i32, i32), above: bool) {
        self.close_menu();
        self.stop_hovering();
        let size = menu.list.size(&self.model.skin.panel_menu, &mut self.fonts);
        let room = self.room(output);
        let y = if above { at.1.min(room.1) - size.1 } else { at.1 };
        let x = at.0.min(room.0 - size.0).max(0);
        let y = y.min(room.1 - size.1).max(0);
        self.show(Content::Menu(menu), output, (x, y), size);
    }

    pub fn show_run(&mut self, run: Run, output: &WlOutput) {
        let room = self.room(output);
        let margin = 8;
        let origin = (margin, (room.1 - run::SIZE.1 - margin).max(0));
        self.show(Content::Run(run), output, origin, run::SIZE);
    }

    /// Muestra `hover` centrado sobre `center`, en lugar del anterior.
    pub fn show_hover_popup(&mut self, hover: Hover, output: &WlOutput, center: f32) {
        self.close_hover_popup();
        let room = self.room(output);
        let ctx = self.model.ctx();
        let size = hover.size(room, &ctx, &mut self.fonts);
        let slots = hover.slots(room.0, &ctx);
        let x = (center as i32 - size.0 / 2).min(room.0 - size.0).max(0);
        let gap = match hover {
            Hover::Tip(_) => 8,
            Hover::Task(_) => self.model.skin.taskbar.preview.gap,
        };
        self.show(Content::Hover(hover), output, (x, room.1 - size.1 - gap), size);
        if let (Some(manager), Some(popup)) = (&self.previews, self.popups.last_mut())
            && !slots.is_empty()
        {
            let surface = popup.panel.surface.wl_surface();
            let preview = manager.get_preview(surface, &self.qh, super::Previews);
            for (window, [x, y, width, height]) in slots {
                if let Some(handle) = self.toplevels.handle(window) {
                    preview.add(handle, x, y, width, height);
                }
            }
            preview.apply();
            popup.preview = Some(Preview(preview));
        }
    }

    pub fn close_hover_popup(&mut self) {
        self.popups
            .retain(|popup| !matches!(popup.content, Content::Hover(_)));
    }

    pub fn redraw_bars(&mut self) {
        self.bars.iter_mut().for_each(|bar| bar.panel.dirty = true);
    }

    pub fn redraw_all(&mut self) {
        self.redraw_bars();
        self.popups.iter_mut().for_each(|popup| popup.panel.dirty = true);
    }

    pub fn redraw_start(&mut self) {
        for popup in &mut self.popups {
            popup.panel.dirty |= matches!(popup.content, Content::Start);
        }
    }

    pub fn panels(&mut self) -> impl Iterator<Item = &mut Panel> {
        let bars = self.bars.iter_mut().map(|bar| &mut bar.panel);
        bars.chain(self.popups.iter_mut().map(|popup| &mut popup.panel))
    }

    pub fn panel_of(&mut self, surface: &WlSurface) -> Option<&mut Panel> {
        self.panels().find(|panel| panel.surface.wl_surface() == surface)
    }

    /// Pide los íconos del menú inicio antes de que se abra.
    pub fn preload(&mut self) {
        let mut scales: Vec<f64> = Vec::new();
        for bar in &self.bars {
            let scale = bar.panel.surface.scale();
            if !scales.contains(&scale) {
                scales.push(scale);
            }
        }
        for scale in scales {
            self.model.images.set_scale(scale);
            self.start.preload(&mut self.model.ctx());
        }
        self.ask_icons();
    }

    fn ask_icons(&mut self) {
        for key in self.model.images.take_wanted() {
            self.worker.ask(Request::Icon(key));
        }
    }

    /// Dibuja lo que cambió, si el compositor está listo.
    pub fn draw(&mut self) {
        self.hide_bars();
        let start_on = self
            .popups
            .iter()
            .find(|popup| matches!(popup.content, Content::Start))
            .map(|popup| popup.output.clone());
        let pointer = self.input.pointer_at.clone();
        let pointer_on = |surface: &WlSurface| {
            let (over, at) = pointer.as_ref()?;
            (over == surface).then_some(*at)
        };
        let dragged = self.input.dragged_task();
        for bar in &mut self.bars {
            let surface = &bar.panel.surface;
            if !bar.panel.dirty || !surface.ready() {
                continue;
            }
            bar.panel.dirty = false;
            self.model.images.set_scale(surface.scale());
            let (width, _) = surface.size();
            let here = pointer_on(surface.wl_surface());
            let state = bar::State {
                tasks: &self.tasks,
                clock: &self.clock,
                start_open: start_on.as_ref() == Some(&bar.output),
                config: &self.config.taskbar,
                dragged: dragged.filter(|_| here.is_some()),
            };
            let node = bar::view(width as i32, &state, &mut self.model.ctx());
            show(&mut bar.panel, node, here, &mut self.fonts, &self.shm, &self.qh);
        }
        for index in 0..self.popups.len() {
            let popup = &self.popups[index];
            let surface = &popup.panel.surface;
            if !popup.panel.dirty || !surface.ready() {
                continue;
            }
            let room = self.room(&popup.output);
            let (width, height) = surface.size();
            let size = (width as i32, height as i32);
            let here = pointer_on(surface.wl_surface());
            self.model.images.set_scale(surface.scale());
            let mut ctx = self.model.ctx();
            ctx.pointer = here;
            let node = match &popup.content {
                Content::Start => self.start.view(size, &mut ctx, &mut self.fonts),
                Content::Run(run) => run.view(&mut ctx, &mut self.fonts),
                Content::Menu(menu) => menu.view(size, &mut ctx),
                Content::Hover(hover) => hover.view(size, room.0, &mut ctx),
            };
            let panel = &mut self.popups[index].panel;
            panel.dirty = false;
            show(panel, node, here, &mut self.fonts, &self.shm, &self.qh);
        }
        self.ask_icons();
    }

    /// Con la ocultación automática, la barra se ve si se la está usando.
    fn hide_bars(&mut self) {
        let height = self.model.skin.taskbar.height;
        let autohide = self.config.taskbar.autohide;
        let over = self.input.pointer_at.as_ref().map(|(surface, _)| surface);
        for bar in &mut self.bars {
            let used = over == Some(bar.panel.surface.wl_surface())
                || self.popups.iter().any(|popup| popup.output == bar.output);
            let hidden = autohide && !used;
            if hidden != bar.hidden {
                bar.hidden = hidden;
                let margin = if hidden { EDGE - height } else { 0 };
                bar.panel.layer.set_margin(0, 0, margin, 0);
                bar.panel.layer.commit();
            }
        }
    }
}

fn show(
    panel: &mut Panel,
    node: Node<Msg>,
    pointer: Option<(f64, f64)>,
    fonts: &mut wlwm_ui::Fonts,
    shm: &smithay_client_toolkit::shm::Shm,
    qh: &smithay_client_toolkit::reexports::client::QueueHandle<App>,
) {
    let (width, height) = panel.surface.size();
    let scene = Scene::new(node, (width as f32, height as f32), fonts, pointer);
    if let Err(error) = panel.surface.show(scene, fonts, shm, qh) {
        warn!(%error, "no se pudo dibujar un panel");
    }
}
