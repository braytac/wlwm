//! Teclado y puntero.

use std::time::{Duration, Instant};

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent, InputTime,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent, Switch,
        SwitchState, SwitchToggleEvent,
    },
    desktop::{LayerSurface, Window},
    input::{
        keyboard::{FilterResult, KeyboardSource, Keycode, Keysym, KeysymHandle, ModifiersState},
        pointer::{
            AxisFrame, ButtonEvent, CursorIcon, CursorImageStatus, Focus, GrabStartData, MotionEvent,
            RelativeMotionEvent,
        },
    },
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER, Serial, Transform},
    wayland::{
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        shell::wlr_layer::KeyboardInteractivity,
    },
};
use wlwm_config::{Action as Command, Binding};
use wlwm_ipc::Command as ShellCommand;

use crate::{
    Wlwm,
    geometry::{Button, Direction, Edges, FramePart, Layout, nearest, nearest_corner},
    grab::{Action, WindowGrab},
    state::Under,
    window,
    window::{Resize, data},
};

/// Botones en `linux/input-event-codes.h`.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
/// Cuánto se puede mover el puntero entre los dos clics de un doble clic.
const DOUBLE_CLICK_DISTANCE: f64 = 4.0;

enum Intercepted {
    Run(Binding),
    Vt(i32),
    Menu(Keysym),
    SnapPanel(Keysym),
    /// Tecla para Alt+Tab o la vista de tareas.
    Overview(Keysym),
    /// Liberación de una tecla que ya tomó un atajo.
    Nothing,
}

/// Lo que limita el movimiento del puntero.
enum Constraint {
    Free,
    Locked,
    Confined,
}

impl Wlwm {
    pub fn process_input<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event } => self.key(event.key_code(), event.state(), event.time()),
            InputEvent::PointerMotion { event } => {
                self.pointer_relative(event.delta(), event.delta_unaccel(), event.time());
            }
            InputEvent::PointerMotionAbsolute { event } => {
                // Una tableta o un puntero virtual abarca todos los monitores.
                let area = self.output_rects().into_iter().reduce(|a, b| a.merge(b));
                if let Some(area) = area {
                    // Con uno solo, las posiciones son sobre el monitor sin girar.
                    let turn = match &self.screens[..] {
                        [screen] => screen.turn,
                        _ => Transform::Normal,
                    };
                    let size = turn.invert().transform_size(area.size);
                    let position = turn.transform_point_in(event.position_transformed(size), &size.to_f64());
                    self.pointer_motion(position + area.loc.to_f64(), event.time());
                }
            }
            InputEvent::PointerButton { event } => {
                self.pointer_button(event.button_code(), event.state(), event.time());
            }
            InputEvent::PointerAxis { event } => self.pointer_axis::<I>(&event),
            InputEvent::SwitchToggle { event }
                if event.switch() == Some(Switch::Lid) && event.state() == SwitchState::On =>
            {
                self.shell_command(ShellCommand::LidClosed);
            }
            _ => {}
        }
    }

    pub fn key(&mut self, code: Keycode, key_state: KeyState, time: InputTime) {
        self.restore_keymap();
        self.key_from(None, code, key_state, time);
    }

    /// `source` es el teclado virtual, si no es uno de verdad.
    pub(crate) fn key_from(
        &mut self,
        source: Option<KeyboardSource>,
        code: Keycode,
        key_state: KeyState,
        time: InputTime,
    ) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        self.notify_activity();
        // Un método de entrada no puede leer la contraseña.
        if self.is_locked() && keyboard.is_grabbed() {
            keyboard.unset_grab(self);
        }
        if key_state == KeyState::Released {
            self.stop_repeating(Some(code));
        }
        let start_menu =
            key_state == KeyState::Released && self.logo_alone.take_if(|key| *key == code).is_some();
        let serial = SERIAL_COUNTER.next_serial();
        let filter = |state: &mut Self, modifiers: &ModifiersState, key: KeysymHandle<'_>| {
            state.filter_key(code, key_state, modifiers, &key)
        };
        let intercepted = match source {
            Some(source) => keyboard.input_from_source(source, self, code, key_state, serial, time, filter),
            None => keyboard.input(self, code, key_state, serial, time, filter),
        };
        if !keyboard.modifier_state().alt {
            self.finish_switch();
        }
        match intercepted {
            Some(Intercepted::Run(binding)) => {
                self.repeat_binding(code, &binding);
                self.run_binding(binding);
            }
            // Un programa no puede cambiar de terminal.
            Some(Intercepted::Vt(_)) if source.is_some() => {}
            Some(Intercepted::Vt(vt)) => {
                self.with_backend(|backend, _| backend.change_vt(vt));
            }
            Some(Intercepted::Menu(key)) => self.menu_key(key),
            Some(Intercepted::SnapPanel(key)) => self.snap_panel_key(key),
            Some(Intercepted::Overview(key)) => self.overview_key(key),
            Some(Intercepted::Nothing) | None => {}
        }
        if start_menu {
            self.shell_command(ShellCommand::StartMenu);
        }
        // Las opciones de xkb también pueden cambiarla, por ejemplo con Alt+Shift.
        if self.replaced_keymap.is_none() {
            self.notice_keyboard_layout();
        }
    }

    /// Las teclas de volumen y brillo se repiten mientras se mantienen apretadas.
    fn repeat_binding(&mut self, code: Keycode, binding: &Binding) {
        let step = match binding {
            Binding::Action(
                action @ (Command::VolumeUp
                | Command::VolumeDown
                | Command::BrightnessUp
                | Command::BrightnessDown),
            ) => *action,
            _ => return,
        };
        self.stop_repeating(None);
        let config = &self.config.keyboard;
        if config.repeat_rate == 0 {
            return;
        }
        let every = Duration::from_secs(1) / config.repeat_rate.into();
        let timer = Timer::from_duration(Duration::from_millis(config.repeat_delay.into()));
        let source = self.loop_handle.insert_source(timer, move |_, _, state| {
            state.run_binding(Binding::Action(step));
            TimeoutAction::ToDuration(every)
        });
        self.repeating = source.ok().map(|source| (code, source));
    }

    /// Deja de repetir `code`, o cualquier tecla.
    pub(crate) fn stop_repeating(&mut self, code: Option<Keycode>) {
        let stops = |(repeating, _): &mut (Keycode, _)| code.is_none_or(|code| code == *repeating);
        if let Some((_, source)) = self.repeating.take_if(stops) {
            self.loop_handle.remove(source);
        }
    }

    fn filter_key(
        &mut self,
        code: Keycode,
        key_state: KeyState,
        modifiers: &ModifiersState,
        key: &KeysymHandle<'_>,
    ) -> FilterResult<Intercepted> {
        if key_state == KeyState::Released {
            return if self.swallowed_keys.remove(&code) {
                FilterResult::Intercept(Intercepted::Nothing)
            } else {
                FilterResult::Forward
            };
        }
        let modified = key.modified_sym();
        let logo = matches!(modified, Keysym::Super_L | Keysym::Super_R);
        let others = modifiers.ctrl || modifiers.alt || modifiers.shift;
        let opens_menu = logo && !others && self.menu.is_none() && !self.is_locked();
        self.logo_alone = opens_menu.then_some(code);
        let first = Keysym::XF86_Switch_VT_1.raw();
        let vt = modified.raw().wrapping_sub(first);
        let intercepted = if vt < 12 {
            Some(Intercepted::Vt(vt as i32 + 1))
        } else if self.menu.is_some() && !modified.is_modifier_key() {
            Some(Intercepted::Menu(modified))
        } else if self.snap_panel.is_some() && !modified.is_modifier_key() {
            Some(Intercepted::SnapPanel(modified))
        } else {
            // El símbolo sin modificadores: con Shift, Tab se convierte en otra tecla.
            let base = key.raw_latin_sym_or_raw_current_sym().unwrap_or(modified);
            let pressed = [modifiers.ctrl, modifiers.alt, modifiers.shift, modifiers.logo];
            let binding = self.bindings.get(&(pressed, base)).cloned();
            let binding = binding
                .filter(|binding| !self.is_locked() || works_locked(binding))
                .map(Intercepted::Run);
            let overview = self.overview.is_some() && !modified.is_modifier_key();
            binding.or_else(|| overview.then_some(Intercepted::Overview(modified)))
        };
        match intercepted {
            Some(intercepted) => {
                self.swallowed_keys.insert(code);
                FilterResult::Intercept(intercepted)
            }
            None => FilterResult::Forward,
        }
    }

    fn menu_key(&mut self, key: Keysym) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        match key {
            Keysym::Down => menu.step(true),
            Keysym::Up => menu.step(false),
            Keysym::Return | Keysym::KP_Enter => return self.choose_menu_item(),
            _ => return self.close_menu(),
        }
        self.queue_redraw();
    }

    fn run_binding(&mut self, binding: Binding) {
        let action = match binding {
            Binding::Run { run } => return self.spawn(&run),
            Binding::Action(action) => action,
        };
        match action {
            Command::None => {}
            Command::ShowDesktop => self.toggle_show_desktop(),
            Command::NextWindow => self.switch_window(true),
            Command::PreviousWindow => self.switch_window(false),
            Command::DesktopLeft => {
                if let Some(desktop) = self.desktop.checked_sub(1) {
                    self.show_desktop(desktop);
                }
            }
            Command::DesktopRight => self.show_desktop(self.desktop + 1),
            Command::DesktopNew => self.new_desktop(),
            Command::DesktopClose => self.close_desktop(),
            Command::NextLayout => {
                let (layouts, active) = &self.keyboard_layouts;
                if layouts.len() > 1 {
                    self.set_keyboard_layout((active + 1) % layouts.len());
                }
            }
            Command::VolumeUp => self.shell_command(ShellCommand::VolumeUp),
            Command::VolumeDown => self.shell_command(ShellCommand::VolumeDown),
            Command::Mute => self.shell_command(ShellCommand::Mute),
            Command::BrightnessUp => self.shell_command(ShellCommand::BrightnessUp),
            Command::BrightnessDown => self.shell_command(ShellCommand::BrightnessDown),
            Command::PowerButton => self.shell_command(ShellCommand::PowerButton),
            Command::Lock => self.lock_screen(),
            Command::Quit => self.stop(),
            Command::StartMenu => self.shell_command(ShellCommand::StartMenu),
            Command::RunDialog => self.shell_command(ShellCommand::RunDialog),
            Command::TaskView => self.toggle_task_view(),
            Command::AdminMenu => self.shell_command(ShellCommand::AdminMenu),
            Command::TaskManager => self.shell_command(ShellCommand::TaskManager),
            Command::TaskbarItem(index) => self.shell_command(ShellCommand::TaskbarItem(index)),
            action => {
                if let Some(window) = self.in_use().cloned() {
                    self.run_on_window(&window, action);
                }
            }
        }
    }

    fn run_on_window(&mut self, window: &Window, action: Command) {
        match action {
            Command::Close => {
                window::close(window);
            }
            Command::Minimize => self.minimize(window),
            Command::ToggleMaximize => self.toggle_maximized(window),
            Command::ToggleFullscreen => {
                let fullscreen = data(window).layout.get() == Layout::Fullscreen;
                self.set_fullscreen(window, !fullscreen, None);
            }
            Command::SnapLeft => self.snap_window(window, Direction::Left),
            Command::SnapRight => self.snap_window(window, Direction::Right),
            Command::SnapUp => self.snap_window(window, Direction::Up),
            Command::SnapDown => self.snap_window(window, Direction::Down),
            Command::MonitorLeft => self.move_to_monitor(window, Direction::Left),
            Command::MonitorRight => self.move_to_monitor(window, Direction::Right),
            Command::SnapLayouts => self.open_snap_panel(window, true),
            Command::SystemMenu => {
                let at = self.content(window).loc;
                self.open_menu(window, at);
            }
            _ => {}
        }
    }

    fn constraint(&self) -> Constraint {
        let Some(pointer) = self.seat.get_pointer() else {
            return Constraint::Free;
        };
        let Some(surface) = pointer.current_focus() else {
            return Constraint::Free;
        };
        with_pointer_constraint(&surface, &pointer, |constraint| match constraint {
            Some(constraint) if constraint.is_active() => match &*constraint {
                PointerConstraint::Locked(_) => Constraint::Locked,
                PointerConstraint::Confined(_) => Constraint::Confined,
            },
            _ => Constraint::Free,
        })
    }

    /// Movimiento de un mouse o un touchpad.
    pub fn pointer_relative(
        &mut self,
        delta: Point<f64, Logical>,
        delta_unaccel: Point<f64, Logical>,
        time: InputTime,
    ) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let location = pointer.current_location();
        let focus = self.pointer_focus(&self.under(location));
        pointer.relative_motion(
            self,
            focus,
            &RelativeMotionEvent {
                delta,
                delta_unaccel,
                time,
            },
        );
        let target = location + delta;
        match self.constraint() {
            Constraint::Free => self.pointer_motion(target, time),
            Constraint::Confined => {
                let current = pointer.current_focus();
                if matches!(self.under(target), Under::Window(_, surface, _) if Some(&surface) == current.as_ref())
                {
                    self.pointer_motion(target, time);
                } else {
                    pointer.frame(self);
                }
            }
            Constraint::Locked => {
                self.notify_activity();
                pointer.frame(self);
            }
        }
    }

    fn pointer_focus(
        &self,
        under: &Under,
    ) -> Option<(
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        Point<f64, Logical>,
    )> {
        match under {
            // Con el menú de sistema o las miniaturas, los clientes no ven el puntero.
            _ if self.menu.is_some() || self.overview.is_some() => None,
            Under::Window(_, surface, origin)
            | Under::Layer(_, surface, origin)
            | Under::Lock(surface, origin) => Some((surface.clone(), *origin)),
            _ => None,
        }
    }

    pub fn pointer_motion(&mut self, position: Point<f64, Logical>, time: InputTime) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let Some(position) = nearest(&self.output_rects(), position) else {
            return;
        };
        if pointer.current_location() != position {
            self.notify_activity();
        }

        let under = if self.over_snap_panel(position) {
            Under::Nothing
        } else {
            self.under(position)
        };
        let focus = self.pointer_focus(&under);
        if let Some(menu) = &mut self.menu {
            menu.point_at(position);
        }
        self.overview_motion(position);
        if focus.is_none() && !pointer.is_grabbed() {
            self.client_cursor = CursorImageStatus::default_named();
        }
        self.hovered = match under {
            Under::Frame(window, part)
                if !pointer.is_grabbed() && self.menu.is_none() && self.overview.is_none() =>
            {
                // Con un botón pulsado, los demás no reaccionan.
                let other = self
                    .pressed
                    .as_ref()
                    .is_some_and(|(w, p, _)| *w != window || *p != part);
                (!other).then_some((window, part))
            }
            _ => None,
        };
        self.track_snap_panel(position);

        pointer.motion(
            self,
            focus,
            &MotionEvent {
                location: position,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
        self.activate_constraint();
        self.queue_redraw();
    }

    /// Recalcula qué hay bajo el puntero después de que cambian las ventanas.
    pub(crate) fn refresh_pointer(&mut self) {
        if let Some(pointer) = self.seat.get_pointer() {
            self.pointer_motion(pointer.current_location(), InputTime::now());
        }
    }

    pub fn pointer_button(&mut self, button: u32, button_state: ButtonState, time: InputTime) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        self.notify_activity();
        self.logo_alone = None;
        let serial = SERIAL_COUNTER.next_serial();
        let location = pointer.current_location();
        let pressed = button_state == ButtonState::Pressed;

        if pressed && self.menu.is_some() {
            self.swallowed_buttons.insert(button);
            self.press_menu(location);
            return;
        }
        if pressed && self.over_snap_panel(location) {
            self.swallowed_buttons.insert(button);
            if button == BTN_LEFT {
                self.choose_snap();
            }
            return;
        }
        if pressed {
            self.close_snap_panel();
        }
        if pressed && self.overview.is_some() {
            self.swallowed_buttons.insert(button);
            if button == BTN_LEFT {
                self.overview_click(location);
            }
            return;
        }
        if !pressed && self.swallowed_buttons.remove(&button) {
            if self.menu.as_ref().is_some_and(|menu| menu.armed) {
                self.choose_menu_item();
            }
            return;
        }

        if pressed && !pointer.is_grabbed() && !self.is_locked() {
            let under = self.under(location);
            self.notify_click(&under);
            if self.press_with_alt(&under, button, location, serial) {
                // Sin arrastre, por ejemplo al redimensionar una maximizada, tampoco llega al programa.
                if !pointer.is_grabbed() {
                    self.swallowed_buttons.insert(button);
                    return;
                }
            } else {
                match under {
                    Under::Window(window, ..) => self.focus(Some(&window)),
                    Under::Frame(window, part) => {
                        self.focus(Some(&window));
                        self.press_frame(window, part, button, location, serial);
                    }
                    Under::Layer(layer, ..) => self.click_layer(layer),
                    Under::Lock(..) => {}
                    Under::Nothing => self.focus(None),
                }
            }
        }

        pointer.button(
            self,
            &ButtonEvent {
                button,
                state: button_state,
                serial,
                time,
            },
        );
        pointer.frame(self);
        self.finish_drop();
        if !pressed {
            self.release_frame(button, location);
            if !pointer.is_grabbed() {
                self.refresh_pointer();
            }
        }
    }

    fn click_layer(&mut self, layer: LayerSurface) {
        if layer.cached_state().keyboard_interactivity == KeyboardInteractivity::OnDemand {
            self.focused_layer = Some(layer);
            self.refresh_keyboard_focus();
        }
    }

    fn press_menu(&mut self, location: Point<f64, Logical>) {
        if let Some(menu) = &mut self.menu
            && menu.rect.to_f64().contains(location)
        {
            menu.armed = true;
        } else {
            self.close_menu();
        }
    }

    /// Alt y un botón sobre cualquier parte de una ventana: el izquierdo la mueve y el derecho la
    /// redimensiona desde la esquina más cercana. Devuelve si la pulsación era para eso.
    fn press_with_alt(
        &mut self,
        under: &Under,
        button: u32,
        location: Point<f64, Logical>,
        serial: Serial,
    ) -> bool {
        let (Under::Window(window, ..) | Under::Frame(window, _)) = under else {
            return false;
        };
        let modifiers = self.seat.get_keyboard().map(|keyboard| keyboard.modifier_state());
        let only_alt = modifiers.is_some_and(|m| m.alt && !m.ctrl && !m.shift && !m.logo);
        // Una ventana en pantalla completa no se mueve: el clic es del programa.
        if !only_alt || data(window).layout.get() == Layout::Fullscreen {
            return false;
        }
        let action = match button {
            BTN_LEFT => Action::Move,
            BTN_RIGHT => Action::Resize(nearest_corner(self.content(window), location)),
            _ => return false,
        };
        self.focus(Some(window));
        if matches!(action, Action::Move) || self.shape(window).resizable {
            let start = GrabStartData {
                focus: None,
                button,
                location,
            };
            self.grab_window(window.clone(), start, action, serial);
        }
        true
    }

    fn press_frame(
        &mut self,
        window: Window,
        part: FramePart,
        button: u32,
        location: Point<f64, Logical>,
        serial: Serial,
    ) {
        let start = GrabStartData {
            focus: None,
            button,
            location,
        };
        match (part, button) {
            (FramePart::Title, BTN_LEFT) if self.is_double_click(&window, location) => {
                self.last_title_click = None;
                self.toggle_maximized(&window);
            }
            (FramePart::Title, BTN_LEFT) => {
                self.last_title_click = Some((window.clone(), Instant::now(), location));
                self.grab_window(window, start, Action::Move, serial);
            }
            (FramePart::Edge(edges), BTN_LEFT) => {
                self.grab_window(window, start, Action::Resize(edges), serial);
            }
            (FramePart::Button(_), BTN_LEFT) | (FramePart::Title, BTN_RIGHT) => {
                self.pressed = Some((window, part, button));
            }
            _ => {}
        }
    }

    fn is_double_click(&self, window: &Window, location: Point<f64, Logical>) -> bool {
        let limit = Duration::from_millis(self.config.mouse.double_click.into());
        self.last_title_click.as_ref().is_some_and(|(last, at, place)| {
            let moved = location - *place;
            last == window && at.elapsed() < limit && moved.x.hypot(moved.y) < DOUBLE_CLICK_DISTANCE
        })
    }

    /// Como en Windows, un botón actúa solo si se suelta donde se pulsó.
    fn release_frame(&mut self, button: u32, location: Point<f64, Logical>) {
        if self.pressed.as_ref().is_none_or(|(_, _, b)| *b != button) {
            return;
        }
        let Some((window, part, _)) = self.pressed.take() else {
            return;
        };
        let same = matches!(self.under(location), Under::Frame(w, p) if w == window && p == part);
        if !same || !window.alive() {
            return;
        }
        match part {
            FramePart::Button(Button::Close) => self.run_on_window(&window, Command::Close),
            FramePart::Button(Button::Minimize) => self.minimize(&window),
            FramePart::Button(Button::Maximize) => self.toggle_maximized(&window),
            FramePart::Title => self.open_menu(&window, location.to_i32_round()),
            FramePart::Edge(_) => {}
        }
    }

    pub(crate) fn grab_window(
        &mut self,
        window: Window,
        start: GrabStartData<Self>,
        action: Action,
        serial: Serial,
    ) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let layout = data(&window).layout.get();
        if !self.is_shown(&window) || layout == Layout::Fullscreen {
            return;
        }
        let initial = self.content(&window);
        self.hovered = None;
        self.grab_cursor = Some(match action {
            Action::Move => CursorIcon::Default,
            Action::Resize(edges) => edge_cursor(edges),
        });
        let mut restore = Some(initial);
        if layout != Layout::Floating {
            restore = data(&window).restore.get();
        }
        if let Action::Resize(edges) = action {
            if layout == Layout::Maximized {
                self.grab_cursor = None;
                return;
            }
            // Redimensionar una ventana acoplada la suelta donde está.
            data(&window).layout.set(Layout::Floating);
            data(&window).restore.set(None);
            self.configure(&window, Some(initial.size));
            data(&window).resize.set(Some(Resize {
                edges,
                initial,
                last_configure: None,
            }));
        }
        let cursor = self.grab_cursor;
        let grab = WindowGrab {
            start,
            window,
            initial,
            action,
            restore,
        };
        pointer.set_grab(self, grab, serial, Focus::Clear);
        // Si reemplazó a otro arrastre, el anterior borró el cursor al terminar.
        self.grab_cursor = cursor;
    }

    fn pointer_axis<I: InputBackend>(&mut self, event: &I::PointerAxisEvent) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        self.notify_activity();
        self.logo_alone = None;
        let source = event.source();
        let mut frame = AxisFrame::new(event.time()).source(source);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let v120 = event.amount_v120(axis);
            // Un paso de rueda son 120 unidades y 15 píxeles.
            let amount = event
                .amount(axis)
                .or_else(|| v120.map(|steps| steps * 15.0 / 120.0))
                .unwrap_or(0.0);
            if amount != 0.0 {
                frame = frame
                    .relative_direction(axis, event.relative_direction(axis))
                    .value(axis, amount);
                if let Some(steps) = v120 {
                    frame = frame.v120(axis, steps as i32);
                }
            } else if source == AxisSource::Finger && event.amount(axis).is_some() {
                frame = frame.stop(axis);
            }
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// Cursor que corresponde mostrar ahora.
    pub(crate) fn cursor(&self) -> CursorImageStatus {
        if let Some(icon) = self.grab_cursor {
            return CursorImageStatus::Named(icon);
        }
        match &self.hovered {
            Some((_, FramePart::Edge(edges))) => CursorImageStatus::Named(edge_cursor(*edges)),
            Some(_) => CursorImageStatus::default_named(),
            None => self.client_cursor.clone(),
        }
    }
}

/// Los atajos que sirven con la pantalla bloqueada: ninguno deja ver ni usar la sesión.
fn works_locked(binding: &Binding) -> bool {
    matches!(
        binding,
        Binding::Action(
            Command::VolumeUp
                | Command::VolumeDown
                | Command::Mute
                | Command::BrightnessUp
                | Command::BrightnessDown
                | Command::PowerButton
                | Command::NextLayout
        )
    )
}

fn edge_cursor(edges: Edges) -> CursorIcon {
    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) | (_, true, _, true) => CursorIcon::NwseResize,
        (_, true, true, _) | (true, _, _, true) => CursorIcon::NeswResize,
        (true, ..) | (_, true, ..) => CursorIcon::EwResize,
        _ => CursorIcon::NsResize,
    }
}
