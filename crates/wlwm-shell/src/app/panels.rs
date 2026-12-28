//! Superficies de la barra, los menús y los cuadros: dónde van y cuándo se dibujan.

use std::time::Instant;

use smithay_client_toolkit::{
    reexports::client::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerSurface},
    },
};
use tracing::warn;
use wlwm_protocols::preview::client::wlwm_preview_v1::WlwmPreviewV1;
use wlwm_theme::{Alignment, Color};
use wlwm_ui::{Border, Node, Scene, Surface};

use super::{App, floating::Until, leave, wanted};
use crate::{
    bar,
    bus::{power::Power, tray::Icon},
    flyout::{Flyout, Kind, Page, Slider},
    menu::Menu,
    preview::Hover,
    run::{self, Run},
    setup, tray,
    view::{Msg, area},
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
    /// Lo que se abre junto al reloj.
    Flyout(Flyout),
    /// Notificación en la esquina, por su número.
    Toast(u32, Until),
    /// Volumen o brillo.
    Display(Slider, Instant),
    /// Quedan ventanas abiertas al cerrar sesión.
    Leaving(Power),
    /// Programas que faltan instalar.
    Missing(Vec<String>),
    /// Ícono que se está arrastrando.
    Drag(Icon),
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
    /// Alto del monitor.
    bottom: i32,
}

/// Miniaturas que dibuja el compositor sobre un panel.
pub struct Preview(pub WlwmPreviewV1);

impl Drop for Preview {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

impl Popup {
    /// Cambia el lugar y el tamaño, si hace falta.
    pub fn place(&mut self, origin: (i32, i32), size: (i32, i32)) {
        if (self.origin, self.size) == (origin, size) {
            return;
        }
        // Está anclado abajo: el margen es hasta el borde de la pantalla.
        let bottom = self.bottom - origin.1 - size.1;
        self.panel.layer.set_margin(0, 0, bottom, origin.0);
        self.panel
            .layer
            .set_size(size.0.max(1) as u32, size.1.max(1) as u32);
        self.panel.layer.commit();
        self.panel.dirty = true;
        (self.origin, self.size) = (origin, size);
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
        self.floating.retain(|popup| all.contains(&popup.output));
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
        let keyboard = !matches!(content, Content::Hover(_));
        let popup = self.popup(content, output, origin, size, Layer::Top, keyboard);
        self.popups.push(popup);
    }

    pub fn popup(
        &self,
        content: Content,
        output: &WlOutput,
        origin: (i32, i32),
        size: (i32, i32),
        layer: Layer,
        keyboard: bool,
    ) -> Popup {
        let (_, height) = self.output_size(output);
        // El compositor le pone a cada uno la sombra de su forma.
        let name = match content {
            Content::Menu(_) => "wlwm-menu",
            Content::Hover(Hover::Tip(_)) => "wlwm-tip",
            Content::Drag(_) => "wlwm-drag",
            _ => "wlwm-panel",
        };
        let panel = self.panel(output, layer, name);
        // Anclado abajo, el menú inicio puede crecer sin moverse.
        panel.layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT);
        panel.layer.set_margin(0, 0, height - origin.1 - size.1, origin.0);
        panel.layer.set_size(size.0 as u32, size.1 as u32);
        // Se ubica en el monitor entero, sin contar lo que reserva la barra.
        panel.layer.set_exclusive_zone(-1);
        if keyboard {
            panel
                .layer
                .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        }
        panel.layer.commit();
        Popup {
            content,
            output: output.clone(),
            preview: None,
            panel,
            origin,
            size,
            bottom: height,
        }
    }

    pub fn show_flyout(&mut self, flyout: Flyout, output: &WlOutput) {
        let (origin, size) = self.flyout_place(&flyout, output);
        self.show(Content::Flyout(flyout), output, origin, size);
    }

    /// Lugar y tamaño de un panel de los que están junto al reloj.
    fn flyout_place(&mut self, flyout: &Flyout, output: &WlOutput) -> ((i32, i32), (i32, i32)) {
        let room = self.room(output);
        let margin = self.start.traits().margin;
        let ctx = self.model.ctx();
        let calendar = ctx.skin.calendar.height;
        // Las notificaciones van arriba del calendario.
        let above = ctx.skin.notification_center.map_or(margin, |center| center.gap);
        let above = room.1 - margin - calendar - above;
        let (free, floor) = match flyout.kind {
            Kind::Center => (room.1, room.1),
            Kind::Notices => (above - margin, above),
            _ => (room.1 - 2 * margin, room.1 - margin),
        };
        let size = flyout.size((room.0 - 2 * margin, free.max(1)), &ctx, &mut self.fonts);
        let mut x = room.0 - margin - size.0;
        if flyout.kind == Kind::Hidden {
            let arrow = Msg::Flyout(Kind::Hidden, Page::Main);
            let bar = self.bars.iter().find(|bar| bar.output == *output);
            // Sin íconos ocultos no hay flecha: queda a la izquierda de la bandeja.
            let ctx = self.model.ctx();
            let center = bar
                .and_then(|bar| bar.panel.surface.scene().place_of(&arrow))
                .map_or(room.0 - tray::width(&ctx), |rect| {
                    (rect.x + rect.width / 2.0) as i32
                });
            x = (center - size.0 / 2).min(x);
        }
        ((x.max(0), (floor - size.1).max(0)), size)
    }

    /// Acomoda los paneles a lo que muestran.
    fn fit_flyouts(&mut self) {
        for index in 0..self.popups.len() {
            let popup = &self.popups[index];
            let Content::Flyout(flyout) = &popup.content else {
                continue;
            };
            if popup.panel.dirty {
                let (flyout, output) = (flyout.clone(), popup.output.clone());
                let (mut origin, size) = self.flyout_place(&flyout, &output);
                let popup = &mut self.popups[index];
                if flyout.kind == Kind::Hidden {
                    // La flecha se corre al mover íconos; el panel, no.
                    origin.0 = popup.origin.0;
                }
                popup.place(origin, size);
            }
        }
    }

    pub fn close_popups(&mut self) {
        let marked = self.start_size().is_some() || self.flyout().is_some();
        self.popups.clear();
        self.focus = None;
        self.forget_tray_menu();
        self.stop_hovering();
        if marked {
            self.redraw_bars();
        }
    }

    pub fn close_menu(&mut self) {
        self.popups
            .retain(|popup| !matches!(popup.content, Content::Menu(_)));
        self.forget_tray_menu();
    }

    /// Menús abiertos, desde el primero.
    pub fn menus(&self) -> impl Iterator<Item = &Menu> {
        self.popups.iter().filter_map(|popup| match &popup.content {
            Content::Menu(menu) => Some(menu),
            _ => None,
        })
    }

    /// Menú que sale de un botón de la barra.
    pub fn open_bar_menu(&mut self, menu: Menu, button: &Msg) {
        let Some(output) = self.current_output() else {
            return;
        };
        let bar = self.bars.iter().find(|bar| bar.output == output);
        let place = bar.and_then(|bar| bar.panel.surface.scene().place_of(button));
        let x = place.map_or(i32::MAX, |rect| rect.x as i32);
        self.open_menu(menu, &output, (x, i32::MAX), true);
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
        self.show_menu(menu, output, at, above);
    }

    /// Como [`App::open_menu`], sin cerrar los que ya están.
    pub fn show_menu(&mut self, mut menu: Menu, output: &WlOutput, at: (i32, i32), above: bool) {
        self.stop_hovering();
        let room = self.room(output);
        menu.list.room = room.1;
        let size = menu.list.size(&self.model.skin.panel_menu, &mut self.fonts);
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
        let popups = self.popups.iter_mut().chain(&mut self.floating);
        popups.for_each(|popup| popup.panel.dirty = true);
    }

    pub fn redraw_start(&mut self) {
        for popup in &mut self.popups {
            popup.panel.dirty |= matches!(popup.content, Content::Start);
        }
    }

    pub fn panels(&mut self) -> impl Iterator<Item = &mut Panel> {
        let bars = self.bars.iter_mut().map(|bar| &mut bar.panel);
        let popups = self.popups.iter_mut().chain(&mut self.floating);
        bars.chain(popups.map(|popup| &mut popup.panel))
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
        self.fit_flyouts();
        self.place_toasts();
        let flyout_on = self.popups.iter().find_map(|popup| match &popup.content {
            Content::Flyout(flyout) => Some((flyout.kind, popup.output.clone())),
            _ => None,
        });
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
                open: (flyout_on.as_ref())
                    .filter(|(_, output)| *output == bar.output)
                    .map(|(kind, _)| *kind),
                config: &self.config.taskbar,
                dragged: dragged.filter(|_| here.is_some()),
            };
            let node = bar::view(width as i32, &state, &mut self.model.ctx());
            show(
                &mut bar.panel,
                node,
                here,
                None,
                &mut self.fonts,
                &self.shm,
                &self.qh,
            );
        }
        let mut level = 0;
        for index in 0..self.popups.len() {
            let popup = &self.popups[index];
            let menus = level;
            level += usize::from(matches!(popup.content, Content::Menu(_)));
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
                Content::Menu(menu) => menu.view(menus, size, &mut ctx),
                Content::Hover(hover) => hover.view(size, room.0, &mut ctx),
                Content::Flyout(flyout) => flyout.view(size, &mut ctx, &mut self.fonts),
                Content::Toast(..)
                | Content::Display(..)
                | Content::Leaving(_)
                | Content::Missing(_)
                | Content::Drag(_) => {
                    continue;
                }
            };
            let popup = &mut self.popups[index];
            popup.panel.dirty = false;
            let focus = self
                .focus
                .as_ref()
                .filter(|_| matches!(popup.content, Content::Flyout(_)));
            let ring = focus.map(|focus| (focus, self.model.skin.colors.panel_text));
            show(
                &mut popup.panel,
                node,
                here,
                ring,
                &mut self.fonts,
                &self.shm,
                &self.qh,
            );
            if let Content::Flyout(flyout) = &mut popup.content {
                // La lista se pudo achicar.
                let limit = popup.panel.surface.scene().scroll_limit();
                if flyout.scroll > limit {
                    flyout.scroll = limit;
                    popup.panel.dirty = true;
                }
            }
        }
        for index in 0..self.floating.len() {
            let popup = &self.floating[index];
            let surface = &popup.panel.surface;
            if !popup.panel.dirty || !surface.ready() {
                continue;
            }
            let here = pointer_on(surface.wl_surface());
            self.model.images.set_scale(surface.scale());
            let node = match &popup.content {
                Content::Toast(id, _) => self.toast(*id).map(|(_, node)| node),
                Content::Display(slider, _) => {
                    let display = self.display(*slider);
                    display.map(|display| display.view(&mut self.model.ctx()))
                }
                Content::Missing(names) => Some(setup::view(names, &mut self.model.ctx())),
                Content::Leaving(power) => {
                    let titles = self.toplevels.titles();
                    Some(leave::view(*power, &titles, &mut self.model.ctx()))
                }
                Content::Drag(icon) => {
                    let side = popup.size.0;
                    let size = self.model.skin.tray.icon_size;
                    let color = self.model.skin.colors.panel_text;
                    let icon = tray::icon(icon, size, color, &mut self.model.ctx());
                    let middle = ((side - size) / 2) as f32;
                    Some(area(side as f32, side as f32, vec![((middle, middle), icon)]))
                }
                _ => None,
            };
            let panel = &mut self.floating[index].panel;
            panel.dirty = false;
            if let Some(node) = node {
                show(panel, node, here, None, &mut self.fonts, &self.shm, &self.qh);
            }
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
    ring: Option<(&Msg, Color)>,
    fonts: &mut wlwm_ui::Fonts,
    shm: &smithay_client_toolkit::shm::Shm,
    qh: &smithay_client_toolkit::reexports::client::QueueHandle<App>,
) {
    let (width, height) = panel.surface.size();
    let mut scene = Scene::new(node, (width as f32, height as f32), fonts, pointer);
    if let Some((msg, color)) = ring {
        scene.outline(msg, Border { width: 2.0, color }, 0.0);
    }
    if let Err(error) = panel.surface.show(scene, fonts, shm, qh) {
        warn!(%error, "no se pudo dibujar un panel");
    }
}
