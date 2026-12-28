//! Eventos de Wayland: monitores, superficies, puntero y teclado.

use smithay_client_toolkit::{
    activation::{ActivationHandler, RequestData},
    compositor::CompositorHandler,
    delegate_dispatch2, delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::{
        client::{
            Connection, Proxy, QueueHandle,
            protocol::{
                wl_keyboard::WlKeyboard,
                wl_output::{Transform, WlOutput},
                wl_pointer::WlPointer,
                wl_seat::WlSeat,
                wl_surface::WlSurface,
            },
        },
        protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{
            AxisScroll, BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, PointerEvent, PointerEventKind, PointerHandler,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
    },
    shm::{Shm, ShmHandler},
};
use tracing::warn;
use wlwm_protocols::preview::client::{
    wlwm_preview_manager_v1::WlwmPreviewManagerV1, wlwm_preview_v1::WlwmPreviewV1,
};
use wlwm_ui::{ScaleHandler, Surface};

use super::{App, panels::Content};
use crate::{
    bar,
    flyout::{Do, Slider, slider_value},
    start::Key,
    tasks::move_item,
    toplevels::{ToplevelHandler, Toplevels},
    tray,
    view::Msg,
};

/// Lo que hay que mover el puntero para que un clic sea un arrastre.
const DRAG: f64 = 6.0;
/// Franja del borde del menú inicio que sirve para agrandarlo.
const GRIP: f64 = 6.0;
/// Un paso de la rueda, en unidades de alta resolución.
const STEP: i32 = 120;

#[derive(Default)]
pub struct Input {
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    keyboard: Option<WlKeyboard>,
    ctrl: bool,
    /// Superficie bajo el puntero, y dónde.
    pub pointer_at: Option<(WlSurface, (f64, f64))>,
    enter_serial: u32,
    /// Última pulsación, que autoriza a pasar el foco a otro programa.
    pub press_serial: u32,
    press: Option<Press>,
    /// Rueda que todavía no completó un paso.
    wheel: i32,
}

struct Press {
    surface: WlSurface,
    msg: Option<Msg>,
    at: (f64, f64),
    gesture: Gesture,
}

#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    Click,
    /// Cambia de lugar un botón de la barra, corrido esto.
    Task(f64),
    Tile,
    /// Mueve un control deslizante.
    Slide(Slider),
    /// Lleva el ícono de otro programa.
    Icon,
    /// Agranda el menú inicio hacia la derecha, hacia arriba o los dos.
    Resize(bool, bool),
}

impl Input {
    /// Control deslizante que se está moviendo.
    pub fn sliding(&self) -> Option<Slider> {
        match self.press.as_ref()?.gesture {
            Gesture::Slide(slider) => Some(slider),
            _ => None,
        }
    }

    /// Ícono de otro programa que se está arrastrando.
    pub fn dragged_icon(&self) -> Option<&str> {
        match self.press.as_ref()? {
            Press {
                msg: Some(Msg::TrayIcon(key)),
                gesture: Gesture::Icon,
                ..
            } => Some(key),
            _ => None,
        }
    }

    /// Botón de la barra que se está moviendo y cuánto se corrió.
    pub fn dragged_task(&self) -> Option<(&str, f32)> {
        match self.press.as_ref()? {
            Press {
                msg: Some(Msg::Task(key)),
                gesture: Gesture::Task(shift),
                ..
            } => Some((key, *shift as f32)),
            _ => None,
        }
    }
}

/// Bordes de una superficie que se están tocando: derecha y arriba.
fn grip((x, y): (f64, f64), (width, _): (i32, i32)) -> (bool, bool) {
    (x >= f64::from(width) - GRIP, y < GRIP)
}

impl App {
    /// Monitor de la superficie bajo el puntero.
    pub fn pointer_output(&self) -> Option<WlOutput> {
        let (surface, _) = self.input.pointer_at.as_ref()?;
        self.bars
            .iter()
            .find(|bar| bar.panel.surface.wl_surface() == surface)
            .map(|bar| bar.output.clone())
    }

    fn popup_at(&self, surface: &WlSurface) -> Option<usize> {
        self.popups
            .iter()
            .position(|popup| popup.panel.surface.wl_surface() == surface)
    }

    fn is_start(&self, surface: &WlSurface) -> bool {
        self.popup_at(surface)
            .is_some_and(|index| matches!(self.popups[index].content, Content::Start))
    }

    fn is_menu(&self, surface: &WlSurface) -> bool {
        self.popup_at(surface)
            .is_some_and(|index| matches!(self.popups[index].content, Content::Menu(_)))
    }

    fn is_hover(&self, surface: &WlSurface) -> bool {
        self.popup_at(surface)
            .is_some_and(|index| matches!(self.popups[index].content, Content::Hover(_)))
    }

    /// Lo que hay bajo un punto de una superficie.
    fn target(&mut self, surface: &WlSurface, at: (f64, f64)) -> Option<Msg> {
        self.panel_of(surface)?.surface.scene().at(at).cloned()
    }

    /// Pasa un punto de una superficie a uno de su monitor.
    fn on_screen(&self, surface: &WlSurface, at: (f64, f64)) -> Option<(WlOutput, (i32, i32))> {
        let popup = self.popup_at(surface).map(|index| &self.popups[index]);
        let (output, origin) = match popup {
            Some(popup) => (popup.output.clone(), popup.origin),
            None => {
                let mut bars = self.bars.iter();
                let bar = bars.find(|bar| bar.panel.surface.wl_surface() == surface)?;
                (bar.output.clone(), (0, self.room(&bar.output).1))
            }
        };
        Some((output, (origin.0 + at.0 as i32, origin.1 + at.1 as i32)))
    }

    /// Lleva un control deslizante a donde está el puntero.
    fn slide_to(&mut self, surface: &WlSurface, slider: Slider, x: f64) {
        let msg = Msg::System(Do::Slide(slider));
        let place = self
            .panel_of(surface)
            .and_then(|panel| panel.surface.scene().place_of(&msg));
        if let Some(rect) = place {
            let value = slider_value(x as f32 - rect.x, rect.width, &self.model.ctx());
            self.slide(slider, value);
        }
    }

    /// Con el puntero sobre una fila se abre su menú y se cierran los de las otras.
    fn over_menu(&mut self, surface: &WlSurface, at: (f64, f64)) {
        let Some(Msg::MenuItem(level, index)) = self.target(surface, at) else {
            return;
        };
        let Some(menu) = self.menus().nth(level) else {
            return;
        };
        let opens = menu.items.get(index).is_some_and(|item| item.submenu.is_some());
        if opens && menu.opened != Some(index) {
            self.open_submenu(level, index, false);
        } else if !opens && menu.opened.is_some() {
            self.close_submenus(level);
        }
    }

    fn set_shape(&self, shape: Shape) {
        if let Some((_, Some(device))) = &self.input.pointer {
            device.set_shape(self.input.enter_serial, shape);
        }
    }

    fn moved(&mut self, surface: &WlSurface, at: (f64, f64)) {
        self.input.pointer_at = Some((surface.clone(), at));
        if let Some(panel) = self.panel_of(surface) {
            panel.dirty = true;
        }
        if self.input.press.is_some() {
            return self.dragged(at);
        }
        if let Some(bar) = self
            .bars
            .iter()
            .find(|bar| bar.panel.surface.wl_surface() == surface)
        {
            let output = bar.output.clone();
            let target = self.target(surface, at).map(|msg| (output, msg));
            self.hover(target);
        } else if self.is_menu(surface) {
            self.over_menu(surface, at);
        } else if self.is_start(surface)
            && self.start.traits().resizable
            && let Some(size) = self.start_size()
        {
            self.set_shape(match grip(at, size) {
                (true, true) => Shape::NeResize,
                (true, false) => Shape::EResize,
                (false, true) => Shape::NResize,
                (false, false) => Shape::Default,
            });
        }
    }

    fn dragged(&mut self, at: (f64, f64)) {
        let Some(press) = &mut self.input.press else {
            return;
        };
        let (dx, dy) = (at.0 - press.at.0, at.1 - press.at.1);
        let far = dx.abs().max(dy.abs()) >= DRAG;
        let surface = press.surface.clone();
        match (press.gesture, &press.msg) {
            (Gesture::Slide(slider), _) => return self.slide_to(&surface, slider, at.0),
            (Gesture::Click, Some(Msg::TrayIcon(key))) if far => {
                let key = key.clone();
                press.gesture = Gesture::Icon;
                if let Some((output, _)) = self.on_screen(&surface, at) {
                    self.start_icon_drag(&key, &output);
                }
                return;
            }
            (Gesture::Icon, _) => {
                if let Some((_, at)) = self.on_screen(&surface, at) {
                    self.move_drag(at);
                }
                return;
            }
            _ => {}
        }
        match (press.gesture, &press.msg) {
            (Gesture::Task(_), _) => press.gesture = Gesture::Task(dx),
            (Gesture::Click, Some(Msg::Task(_))) if far => {
                press.gesture = Gesture::Task(dx);
                self.stop_hovering();
            }
            (Gesture::Resize(right, up), _) => {
                let Some((width, height)) = self.start_size() else {
                    return;
                };
                let wanted = (
                    if right { at.0 as i32 } else { width },
                    if up { height - at.1 as i32 } else { height },
                );
                self.resize_start(wanted);
            }
            (Gesture::Tile, _) | (Gesture::Click, Some(Msg::Launch { .. })) if far => {
                let from = press.at;
                if self.is_start(&surface)
                    && let Some(size) = self.start_size()
                    && self.start.drag(from, at, size, &self.model.ctx())
                    && let Some(press) = &mut self.input.press
                {
                    press.gesture = Gesture::Tile;
                }
            }
            _ => {}
        }
    }

    fn pressed(&mut self, surface: &WlSurface, at: (f64, f64), button: u32) {
        let msg = self.target(surface, at);
        let on_bar = self
            .bars
            .iter()
            .any(|bar| bar.panel.surface.wl_surface() == surface);
        let on_menu = self.is_menu(surface);
        self.focus = None;
        if !on_menu {
            self.close_menu();
        }
        if on_bar {
            // El propio botón del menú inicio lo cierra al soltar.
            let toggles =
                matches!(msg, Some(Msg::ToggleStart | Msg::Search | Msg::Flyout(..))) && button == BTN_LEFT;
            if !toggles
                && !self
                    .popups
                    .iter()
                    .all(|popup| matches!(popup.content, Content::Hover(_)))
            {
                self.close_popups();
            }
        }
        match button {
            BTN_LEFT => {
                let gesture = match self
                    .start_size()
                    .filter(|_| self.is_start(surface) && self.start.traits().resizable)
                {
                    Some(size) => match grip(at, size) {
                        (false, false) => Gesture::Click,
                        (right, up) => Gesture::Resize(right, up),
                    },
                    None => Gesture::Click,
                };
                let slider = match &msg {
                    Some(Msg::System(Do::Slide(slider))) => Some(*slider),
                    _ => None,
                };
                self.input.press = Some(Press {
                    surface: surface.clone(),
                    msg,
                    at,
                    gesture: slider.map_or(gesture, Gesture::Slide),
                });
                if let Some(slider) = slider {
                    self.slide_to(surface, slider, at.0);
                }
            }
            BTN_MIDDLE => {
                if let Some(Msg::TrayIcon(key)) = &msg {
                    self.click_tray(key, false);
                }
                if let Some(Msg::Task(key)) = msg
                    && let Some(task) = self.task(&key).filter(|task| task.known)
                {
                    self.act(Msg::Launch {
                        app: task.key,
                        action: None,
                    });
                }
            }
            BTN_RIGHT => {
                let place = self
                    .bars
                    .iter()
                    .find(|bar| bar.panel.surface.wl_surface() == surface)
                    .map(|bar| (bar.output.clone(), (0, self.room(&bar.output).1)))
                    .or_else(|| {
                        let popup = &self.popups[self.popup_at(surface)?];
                        Some((popup.output.clone(), popup.origin))
                    });
                if let (Some(msg), Some((output, origin))) = (msg, place) {
                    let at = (origin.0 + at.0 as i32, origin.1 + at.1 as i32);
                    self.context_menu(&msg, &output, at, on_bar);
                }
            }
            _ => {}
        }
    }

    fn released(&mut self, at: (f64, f64)) {
        let Some(press) = self.input.press.take() else {
            return;
        };
        match press.gesture {
            Gesture::Slide(_) => {}
            Gesture::Icon => {
                if let (Some(Msg::TrayIcon(key)), Some((output, at))) =
                    (&press.msg, self.on_screen(&press.surface, at))
                {
                    self.drop_icon(key, &output, at);
                }
            }
            Gesture::Click => {
                let now = self.target(&press.surface, at);
                if now == press.msg
                    && let Some(msg) = now
                {
                    self.act(msg);
                }
            }
            Gesture::Task(shift) => {
                if let Some(Msg::Task(key)) = &press.msg {
                    self.move_task(key, shift);
                }
            }
            Gesture::Tile => {
                if let Some(size) = self.start_size() {
                    let outcome = self.start.finish_drag(size, &self.model.ctx());
                    self.finish(outcome);
                }
            }
            Gesture::Resize(..) => {
                let size = self.start_size();
                self.edit_store(|store| store.start_size = size.or(store.start_size));
            }
        }
        self.redraw_all();
    }

    /// Suelta un botón de la barra corrido `shift`. Los anclados y los demás no se mezclan.
    fn move_task(&mut self, key: &str, shift: f64) {
        let Some(width) = self.bars.first().map(|bar| bar.panel.surface.size().0) else {
            return;
        };
        let ctx = self.model.ctx();
        let button = bar::places(width as i32, self.tasks.len(), &ctx, &self.config.taskbar).step;
        let steps = (shift / f64::from(button)).round() as isize;
        let Some(from) = self.tasks.iter().position(|task| task.key == key) else {
            return;
        };
        let pinned = self.tasks.iter().filter(|task| task.pinned).count();
        let section = |tasks: &[crate::tasks::Task]| tasks.iter().map(|task| task.key.clone()).collect();
        if self.tasks[from].pinned {
            let mut pins: Vec<String> = section(&self.tasks[..pinned]);
            move_item(&mut pins, from, from.saturating_add_signed(steps));
            self.edit_store(|store| {
                // Los anclados que no se ven quedan al final.
                let hidden: Vec<_> = store
                    .taskbar
                    .iter()
                    .filter(|pin| !pins.contains(pin))
                    .cloned()
                    .collect();
                store.taskbar = pins.into_iter().chain(hidden).collect();
            });
        } else {
            self.order = section(&self.tasks[pinned..]);
            let from = from - pinned;
            move_item(&mut self.order, from, from.saturating_add_signed(steps));
            self.refresh_tasks();
        }
    }

    fn wheel(&mut self, surface: &WlSurface, at: (f64, f64), scroll: AxisScroll) {
        if self.is_start(surface) {
            if let Some(size) = self.start_size() {
                // Un paso de la rueda corre tres filas.
                let amount = match scroll.value120 {
                    0 => scroll.absolute,
                    steps => f64::from(steps) / f64::from(STEP) * 108.0,
                };
                self.start.scroll(at, amount, size, &self.model.ctx());
                self.redraw_start();
            }
            return;
        }
        let Some(target) = self.target(surface, at) else {
            return;
        };
        let slider = match &target {
            Msg::System(Do::Slide(slider)) => Some(*slider),
            msg if tray::wheel(msg) => Some(Slider::Volume),
            _ => None,
        };
        let flyout = self.popup_at(surface).filter(|_| slider.is_none());
        if let Some(popup) = flyout.map(|index| &mut self.popups[index])
            && let Content::Flyout(flyout) = &mut popup.content
        {
            let limit = popup.panel.surface.scene().scroll_limit();
            let amount = match scroll.value120 {
                0 => scroll.absolute,
                steps => f64::from(steps) / f64::from(STEP) * 96.0,
            };
            flyout.scroll = (flyout.scroll + amount as f32).clamp(0.0, limit);
            popup.panel.dirty = true;
            if !matches!(target, Msg::TrayIcon(_)) {
                return;
            }
        }
        let amount = match scroll.value120 {
            0 => (scroll.absolute * 8.0) as i32,
            steps => steps,
        };
        self.input.wheel += amount;
        if self.input.wheel.abs() >= STEP {
            let forward = self.input.wheel > 0;
            self.input.wheel = 0;
            match (target, slider) {
                // Hacia arriba sube.
                (_, Some(slider)) => self.nudge(slider, if forward { -2 } else { 2 }),
                (Msg::Task(key), _) => {
                    if let Some(id) = self.task(&key).and_then(|task| task.next(forward)) {
                        self.activate(id);
                    }
                }
                (Msg::TrayIcon(key), _) => self.scroll_tray(key, if forward { 1 } else { -1 }),
                _ => {}
            }
        }
    }

    fn key(&mut self, event: &KeyEvent) {
        let key = match event.keysym {
            Keysym::Up | Keysym::KP_Up => Some(Key::Up),
            Keysym::Down | Keysym::KP_Down => Some(Key::Down),
            Keysym::Left | Keysym::KP_Left => Some(Key::Left),
            Keysym::Right | Keysym::KP_Right => Some(Key::Right),
            Keysym::Home | Keysym::KP_Home => Some(Key::Home),
            Keysym::End | Keysym::KP_End => Some(Key::End),
            Keysym::Page_Up | Keysym::KP_Page_Up => Some(Key::PageUp),
            Keysym::Page_Down | Keysym::KP_Page_Down => Some(Key::PageDown),
            Keysym::Tab => Some(Key::Tab),
            Keysym::Return | Keysym::KP_Enter => Some(Key::Enter),
            Keysym::BackSpace => Some(Key::Backspace),
            Keysym::Delete | Keysym::KP_Delete => Some(Key::Delete),
            Keysym::Escape => Some(Key::Escape),
            _ => None,
        };
        let text = event
            .utf8
            .as_deref()
            .filter(|text| key.is_none() && !self.input.ctrl && !text.chars().any(char::is_control));
        let Some(popup) = self
            .popups
            .iter_mut()
            .rfind(|popup| !matches!(popup.content, Content::Hover(_)))
        else {
            return;
        };
        popup.panel.dirty = true;
        match &mut popup.content {
            Content::Hover(_) | Content::Toast(..) | Content::Display(..) | Content::Drag(_) => {}
            Content::Flyout(_) => {
                self.flyout_key(key, event.keysym == Keysym::ISO_Left_Tab, text);
            }
            Content::Menu(menu) => match key {
                Some(Key::Up) => menu.list.step(false),
                Some(Key::Down | Key::Tab) => menu.list.step(true),
                Some(Key::Enter) => {
                    if let Some(index) = menu.list.selected {
                        self.act(Msg::MenuItem(self.menus().count() - 1, index));
                    }
                }
                Some(Key::Right) => {
                    let row = menu.list.selected;
                    let row = row.filter(|index| menu.items[*index].submenu.is_some());
                    if let Some(index) = row {
                        self.open_submenu(self.menus().count() - 1, index, true);
                    }
                }
                Some(Key::Escape | Key::Left) if self.menus().count() > 1 => {
                    self.close_submenus(self.menus().count() - 2);
                }
                Some(Key::Escape) => self.close_menu(),
                _ => {}
            },
            Content::Run(run) => match (key, text) {
                (Some(Key::Enter), _) => self.act(Msg::RunAccept),
                (Some(Key::Escape), _) => self.close_popups(),
                (Some(key), _) => {
                    if let Some(edit) = key.edit() {
                        run.field.edit(edit);
                    }
                }
                (None, Some(text)) => run.field.insert(text),
                _ => {}
            },
            Content::Start => {
                let (size, output, origin) = (popup.size, popup.output.clone(), popup.origin);
                if let Some(key) = key {
                    let outcome = self.start.key(key, size, &self.model.ctx());
                    self.finish(outcome);
                } else if event.keysym == Keysym::Menu {
                    if let Some(msg) = self.start.selected(size, &self.model.ctx()) {
                        let at = (origin.0 + size.0 / 3, origin.1 + size.1 / 3);
                        self.context_menu(&msg, &output, at, false);
                    }
                } else if let Some(text) = text {
                    self.start.insert(text, &self.model.ctx());
                }
            }
        }
    }

    fn resized(&mut self, surface: &WlSurface, change: impl FnOnce(&mut Surface<Msg>)) {
        let Some(panel) = self.panel_of(surface) else {
            return;
        };
        let scale = panel.surface.scale();
        change(&mut panel.surface);
        panel.dirty = true;
        if panel.surface.scale() != scale {
            self.preload();
        }
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let (surface, at) = (&event.surface, event.position);
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.input.enter_serial = serial;
                    self.set_shape(Shape::Default);
                    if self.is_hover(surface) {
                        self.over_hover(true);
                    }
                    self.moved(surface, at);
                }
                PointerEventKind::Motion { .. } => self.moved(surface, at),
                PointerEventKind::Leave { .. } => {
                    self.input.pointer_at = None;
                    if self.is_hover(surface) {
                        self.over_hover(false);
                    } else {
                        self.hover(None);
                    }
                    if let Some(panel) = self.panel_of(surface) {
                        panel.dirty = true;
                    }
                }
                PointerEventKind::Press { button, serial, .. } => {
                    self.input.press_serial = serial;
                    self.pressed(surface, at, button);
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => self.released(at),
                PointerEventKind::Axis { vertical, .. } => self.wheel(surface, at, vertical),
                _ => {}
            }
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.input.press_serial = serial;
        self.key(&event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.repeated(&event);
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.input.ctrl = modifiers.ctrl;
    }
}

impl App {
    /// Mantener apretado Intro no abre lo mismo muchas veces.
    fn repeated(&mut self, event: &KeyEvent) {
        if !matches!(event.keysym, Keysym::Return | Keysym::KP_Enter | Keysym::Escape) {
            self.key(event);
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        scale: i32,
    ) {
        self.resized(surface, |content| content.set_integer_scale(scale));
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        if let Some(panel) = self.panel_of(surface) {
            panel.surface.frame_done();
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl ScaleHandler for App {
    fn scale_changed(&mut self, surface: &WlSurface, scale: f64) {
        self.resized(surface, |content| content.set_scale(scale));
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync_bars();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.sync_bars();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.bars.retain(|bar| bar.output != output);
        self.popups.retain(|popup| popup.output != output);
        self.floating.retain(|popup| popup.output != output);
        self.sync_bars();
        // Las barras que quedan ya no tienen un panel abierto en ese monitor.
        self.redraw_bars();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // Se fue el monitor.
        self.bars.retain(|bar| bar.panel.layer != *layer);
        self.popups.retain(|popup| popup.panel.layer != *layer);
        self.floating.retain(|popup| popup.panel.layer != *layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.resized(layer.wl_surface(), |content| content.resize(configure.new_size));
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer if self.input.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(qh, &seat) {
                    let shape = self
                        .cursor_shapes
                        .as_ref()
                        .map(|shapes| shapes.get_shape_device(&pointer, qh));
                    self.input.pointer = Some((pointer, shape));
                }
            }
            Capability::Keyboard if self.input.keyboard.is_none() => {
                let repeat = Box::new(|app: &mut App, _: &WlKeyboard, event: KeyEvent| app.repeated(&event));
                self.input.keyboard = self
                    .seats
                    .get_keyboard_with_repeat(qh, &seat, None, self.handle.clone(), repeat)
                    .inspect_err(|error| warn!(%error, "no hay teclado"))
                    .ok();
            }
            _ => {}
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer => {
                self.input.pointer_at = None;
                self.input.press = None;
                if let Some((pointer, shape)) = self.input.pointer.take() {
                    if let Some(shape) = shape {
                        shape.destroy();
                    }
                    pointer.release();
                }
            }
            Capability::Keyboard => {
                if let Some(keyboard) = self.input.keyboard.take() {
                    keyboard.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl ToplevelHandler for App {
    fn toplevels(&mut self) -> &mut Toplevels {
        &mut self.toplevels
    }

    fn toplevels_changed(&mut self) {
        self.refresh_tasks();
    }
}

impl ActivationHandler for App {
    type RequestUdata = ();

    fn new_token(&mut self, token: String, _: &RequestData<()>) {
        // Los permisos llegan en el orden en que se piden.
        if let Some(waiting) = self.waiting.pop_front() {
            self.permitted(waiting, Some(token));
        }
    }
}

/// Datos de los objetos de miniaturas, que no mandan eventos.
pub struct Previews;

macro_rules! silent {
    ($($interface:ty),*) => {$(
        impl Dispatch2<$interface, App> for Previews {
            fn event(
                &self,
                _: &mut App,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &Connection,
                _: &QueueHandle<App>,
            ) {
            }
        }
    )*};
}

silent!(WlwmPreviewManagerV1, WlwmPreviewV1);

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
delegate_dispatch2!(App);
