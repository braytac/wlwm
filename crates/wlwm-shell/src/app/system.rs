//! Sonido, red, Bluetooth y brillo: lo que llega y lo que se cambia desde los paneles.

use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};
use smithay_client_toolkit::reexports::{
    calloop::timer::{TimeoutAction, Timer},
    client::protocol::wl_output::WlOutput,
};
use wlwm_theme::TrayLayout;

use super::{App, panels::Content};
use crate::{
    audio::{Audio, Command},
    bus::{self, Update, bluetooth, brightness, network, notify, tray},
    flyout::{Do, Flyout, Kind, Page, Slider},
    images::Symbol,
    menu::{Item, Menu},
    notices::Display,
    start::Key,
    tray::volume_symbol,
    view::Msg,
    worker::Start,
};

/// Lo que cambia un paso de las teclas de brillo.
const BRIGHTNESS_STEP: u8 = 10;
/// Un poco de luz queda siempre: con cero, algunas pantallas se apagan.
const LEAST_BRIGHTNESS: u8 = 1;

/// Lo que espera el permiso para pasar al frente.
#[derive(Debug, Clone, PartialEq)]
pub enum Waiting {
    Start(Start),
    /// Clic en un ícono, con su lugar en la pantalla.
    Tray(String, bool, (i32, i32)),
    /// Botón de una notificación, y si después termina.
    Notice(u32, String, bool),
}

impl App {
    pub fn permitted(&mut self, waiting: Waiting, token: Option<String>) {
        match waiting {
            Waiting::Start(start) => self.start_program(start, token),
            Waiting::Tray(key, main, at) => {
                let click = tray::Request::Click { key, main, at, token };
                self.bus.ask(bus::Request::Tray(click));
            }
            Waiting::Notice(id, key, ends) => {
                let action = notify::Request::Action { id, key, token };
                self.bus.ask(bus::Request::Notify(action));
                // El programa deja de escuchar cuando se cierra: el botón va primero.
                if ends {
                    self.tell_closed(vec![id], notify::Reason::Dismissed);
                }
            }
        }
    }

    pub fn audio_changed(&mut self, audio: Option<Audio>) {
        let mut audio = audio;
        // Mientras se arrastra el control manda la mano: lo que llega es de hace un momento.
        if let (Some(new), Some(old)) = (&mut audio, &self.model.system.audio) {
            match self.input.sliding() {
                Some(Slider::Volume) => new.percent = old.percent,
                Some(Slider::Stream(id)) => {
                    let old = old.streams.iter().find(|stream| stream.id == id);
                    let new = new.streams.iter_mut().find(|stream| stream.id == id);
                    if let (Some(old), Some(new)) = (old, new) {
                        new.percent = old.percent;
                    }
                }
                _ => {}
            }
        }
        if audio == self.model.system.audio {
            return;
        }
        self.model.system.audio = audio;
        self.refresh_display();
        self.system_redraw();
    }

    fn system_redraw(&mut self) {
        self.redraw_bars();
        for popup in &mut self.popups {
            popup.panel.dirty |= matches!(popup.content, Content::Flyout(_));
        }
    }

    pub fn system_changed(&mut self, update: Update) {
        let system = &mut self.model.system;
        match update {
            Update::Power(power) => self.model.system.power = power,
            Update::Network(network) => system.network = network,
            Update::Bluetooth(bluetooth) => system.bluetooth = bluetooth,
            Update::Battery(battery) => {
                system.battery = battery;
                self.watch_idle();
            }
            Update::Brightness(brightness) => {
                if self.input.sliding() != Some(Slider::Brightness) {
                    system.brightness = brightness;
                    self.refresh_display();
                }
            }
            Update::Tray(items) => return self.tray_changed(items),
            Update::TrayMenu(key, entries) => return self.show_tray_menu(&key, &entries),
            Update::Notify(event) => return self.notified(event),
            Update::Inhibited(inhibited) => return self.inhibit_idle(inhibited),
            Update::NetworkFailed(failure) => self.network_failed(failure),
        }
        self.system_redraw();
    }

    fn network_failed(&mut self, failure: network::Failure) {
        let (id, password) = match failure {
            network::Failure::NeedsPassword(id) => (id, true),
            network::Failure::Rejected(id) => (id, false),
        };
        for popup in &mut self.popups {
            if let Content::Flyout(flyout) = &mut popup.content
                && matches!(
                    (flyout.kind, flyout.page),
                    (Kind::Network, _) | (_, Page::Network)
                )
            {
                flyout.password = password.then(Default::default);
                flyout.failed = (!password).then(|| id.clone());
                flyout.network = Some(id);
                return;
            }
        }
        if let Some(name) = self.point(&id).map(|point| point.name)
            && !password
        {
            let body = self.model.texts.tray.rejected.clone();
            self.warn(name, body);
        }
    }

    fn point(&self, id: &str) -> Option<network::Point> {
        let wifi = self.model.system.network.as_ref()?.wifi.as_ref()?;
        wifi.points.iter().find(|point| point.id == id).cloned()
    }

    /// Panel abierto de los que están junto al reloj.
    pub fn flyout(&self) -> Option<&Flyout> {
        self.popups.iter().rev().find_map(|popup| match &popup.content {
            Content::Flyout(flyout) => Some(flyout),
            _ => None,
        })
    }

    pub fn flyout_mut(&mut self) -> Option<&mut Flyout> {
        let mut popups = self.popups.iter_mut().rev();
        popups.find_map(|popup| match &mut popup.content {
            Content::Flyout(flyout) => {
                popup.panel.dirty = true;
                Some(flyout)
            }
            _ => None,
        })
    }

    pub fn toggle_flyout(&mut self, kind: Kind, page: Page) {
        let same = self
            .flyout()
            .is_some_and(|flyout| flyout.kind == kind && (page == Page::Main || flyout.page == page));
        let output = self.current_output();
        self.close_popups();
        if let (false, Some(output)) = (same, output) {
            self.open_flyout(kind, page, &output);
        }
    }

    pub fn open_flyout(&mut self, kind: Kind, page: Page, output: &WlOutput) {
        match kind {
            Kind::Volume | Kind::Quick => {
                let _ = self.audio.send(Command::Refresh);
            }
            Kind::Network => self.scan_networks(),
            _ => {}
        }
        if page == Page::Network {
            self.scan_networks();
        }
        let grouped = self.model.skin.tray.layout == TrayLayout::Grouped;
        if kind == Kind::Center || (kind == Kind::Calendar && grouped) {
            self.model.system.unread = false;
            // Lo que se está mostrando en la esquina ya está en el panel.
            self.close_toasts();
        }
        if kind == Kind::Calendar {
            if grouped {
                self.show_flyout(Flyout::new(Kind::Notices, Page::Main), output);
            }
            self.start_seconds();
        }
        self.show_flyout(Flyout::new(kind, page), output);
        self.redraw_bars();
    }

    fn scan_networks(&self) {
        self.bus.ask(bus::Request::Network(network::Request::Scan));
    }

    /// El calendario de Windows 10 muestra los segundos, solo mientras está abierto.
    fn start_seconds(&mut self) {
        if self.model.skin.calendar.time_size == 0 {
            return;
        }
        let next = || {
            let passed = Duration::from_nanos(ZonedDateTime::now().subsec_nanosecond().unsigned_abs().into());
            Duration::from_secs(1).saturating_sub(passed) + Duration::from_millis(5)
        };
        let timer = Timer::from_duration(next());
        let added = self.handle.insert_source(timer, move |_, _, app| {
            match app.flyout_mut().filter(|flyout| flyout.kind == Kind::Calendar) {
                Some(_) => TimeoutAction::ToDuration(next()),
                None => TimeoutAction::Drop,
            }
        });
        if let Err(error) = added {
            tracing::warn!(%error, "los segundos no van a avanzar");
        }
    }

    /// Lo que se eligió en un panel.
    pub fn change(&mut self, action: Do) {
        let system = &self.model.system;
        let _ = match action {
            Do::Page(page) => {
                if page == Page::Network {
                    self.scan_networks();
                }
                self.focus = None;
                if let Some(flyout) = self.flyout_mut() {
                    *flyout = Flyout::new(flyout.kind, page);
                }
                Ok(())
            }
            Do::Mute => self.audio.send(Command::ToggleMute),
            Do::Output(id) => self.audio.send(Command::SelectOutput(id)),
            // El valor lo pone el puntero, al apretar.
            Do::Slide(_) => Ok(()),
            Do::EnableWifi(on) => {
                self.bus
                    .ask(bus::Request::Network(network::Request::EnableWifi(on)));
                Ok(())
            }
            Do::ChooseNetwork(id) => {
                if let Some(flyout) = self.flyout_mut() {
                    let open = flyout.network.as_ref() == Some(&id);
                    flyout.network = (!open).then_some(id);
                    flyout.password = None;
                    flyout.failed = None;
                }
                Ok(())
            }
            Do::ConnectNetwork(id) => {
                if let Some(point) = self.point(&id) {
                    self.connect(point, None);
                }
                Ok(())
            }
            Do::DisconnectNetwork(id) => {
                if let Some(point) = self.point(&id) {
                    let request = network::Request::Disconnect(point);
                    self.bus.ask(bus::Request::Network(request));
                }
                Ok(())
            }
            Do::AcceptPassword => {
                let typed = self.flyout().and_then(Flyout::typed_password);
                if let Some((id, password)) = typed
                    && let Some(point) = self.point(&id)
                {
                    self.connect(point, Some(password));
                }
                Ok(())
            }
            Do::CancelPassword => {
                if let Some(flyout) = self.flyout_mut() {
                    flyout.password = None;
                }
                Ok(())
            }
            Do::EnableBluetooth(on) => {
                if let Some(bluetooth) = system.bluetooth.clone() {
                    let request = bluetooth::Request::Enable(bluetooth, on);
                    self.bus.ask(bus::Request::Bluetooth(request));
                }
                Ok(())
            }
            Do::Device(id, connect) => {
                let request = if connect {
                    bluetooth::Request::Connect(id)
                } else {
                    bluetooth::Request::Disconnect(id)
                };
                self.bus.ask(bus::Request::Bluetooth(request));
                Ok(())
            }
            Do::Quiet => {
                self.edit_store(|store| store.do_not_disturb = !store.do_not_disturb);
                Ok(())
            }
            Do::Month(step) => {
                if let Some(flyout) = self.flyout_mut() {
                    flyout.month = if step == 0 {
                        0
                    } else {
                        flyout.month.saturating_add(step)
                    };
                }
                Ok(())
            }
            Do::OpenNotice(id) => {
                self.open_notice(id);
                Ok(())
            }
            Do::Action(id, key) => {
                self.use_notice(id, key);
                Ok(())
            }
            Do::Dismiss(ids) => {
                self.dismiss(ids, notify::Reason::Dismissed);
                Ok(())
            }
        };
    }

    fn connect(&mut self, point: network::Point, password: Option<String>) {
        if let Some(flyout) = self.flyout_mut() {
            flyout.password = None;
            flyout.failed = None;
        }
        let request = network::Request::Connect(point, password);
        self.bus.ask(bus::Request::Network(request));
    }

    /// Pone un control deslizante en `value`, de 0 a 100.
    pub fn slide(&mut self, slider: Slider, value: u32) {
        let system = &mut self.model.system;
        match slider {
            Slider::Volume => {
                if let Some(audio) = &mut system.audio {
                    if audio.percent == value {
                        return;
                    }
                    audio.percent = value;
                    let _ = self.audio.send(Command::SetVolume(value));
                }
            }
            Slider::Stream(id) => {
                let streams = system.audio.as_mut().map(|audio| &mut audio.streams);
                let stream = streams.and_then(|streams| streams.iter_mut().find(|stream| stream.id == id));
                if let Some(stream) = stream {
                    stream.percent = value;
                    let _ = self.audio.send(Command::SetStream(id, value));
                }
            }
            Slider::Brightness => {
                let value = u8::try_from(value).unwrap_or(100).max(LEAST_BRIGHTNESS);
                if system.brightness != Some(value) {
                    system.brightness = Some(value);
                    self.bus
                        .ask(bus::Request::Brightness(brightness::Request::Set(value)));
                }
            }
        }
        self.system_redraw();
    }

    /// Mueve un control deslizante con el teclado o la rueda.
    pub fn nudge(&mut self, slider: Slider, step: i32) {
        let system = &self.model.system;
        let value = match slider {
            // Lo suma el servidor de sonido, que sabe el valor exacto.
            Slider::Volume => {
                let _ = self.audio.send(Command::Step(step));
                return;
            }
            Slider::Brightness => system.brightness.map(u32::from),
            Slider::Stream(id) => system.audio.as_ref().and_then(|audio| {
                let stream = audio.streams.iter().find(|stream| stream.id == id)?;
                Some(stream.percent)
            }),
        };
        if let Some(value) = value {
            self.slide(slider, value.saturating_add_signed(step).min(100));
        }
    }

    pub fn step_volume(&mut self, step: i32) {
        let _ = self.audio.send(Command::Step(step));
        self.show_display(Slider::Volume);
    }

    pub fn toggle_mute(&mut self) {
        let _ = self.audio.send(Command::ToggleMute);
        self.show_display(Slider::Volume);
    }

    pub fn step_brightness(&mut self, up: bool) {
        let Some(now) = self.model.system.brightness else {
            return;
        };
        let value = if up {
            now.saturating_add(BRIGHTNESS_STEP).min(100)
        } else {
            now.saturating_sub(BRIGHTNESS_STEP)
        };
        self.slide(Slider::Brightness, value.into());
        self.show_display(Slider::Brightness);
    }

    /// Lo que muestra el aviso de volumen o de brillo. Nada, si no hay qué cambiar.
    pub fn display(&self, slider: Slider) -> Option<Display> {
        let system = &self.model.system;
        Some(match slider {
            Slider::Brightness => Display {
                symbol: Symbol::Brightness,
                percent: system.brightness?.into(),
            },
            _ => {
                let audio = system.audio.as_ref()?;
                Display {
                    symbol: volume_symbol(audio),
                    percent: audio.percent,
                }
            }
        })
    }

    pub fn open_layouts(&mut self) {
        let keyboard = &self.model.system.keyboard;
        let items = keyboard.layouts.iter().enumerate();
        let items = items
            .map(|(index, name)| {
                Item::new(name.as_str(), Msg::Layout(index)).checked(index == keyboard.active)
            })
            .collect();
        self.open_bar_menu(Menu::new(items), &Msg::Layouts);
    }

    /// Teclado en un panel de los que están junto al reloj.
    pub fn flyout_key(&mut self, key: Option<Key>, back: bool, text: Option<&str>) {
        let unfocused = self.focus.is_none();
        if let Some(field) = self.flyout_mut().and_then(|flyout| flyout.password.as_mut()) {
            match (key, text) {
                (Some(Key::Enter), _) if unfocused => {
                    return self.change(Do::AcceptPassword);
                }
                (Some(Key::Escape), _) => return self.change(Do::CancelPassword),
                (Some(key), _) => {
                    if let Some(edit) = key.edit() {
                        return field.edit(edit);
                    }
                }
                (None, Some(text)) => return field.insert(text),
                _ => {}
            }
        }
        let slider = match &self.focus {
            Some(Msg::System(Do::Slide(slider))) => Some(*slider),
            _ => None,
        };
        match (key, slider) {
            (Some(Key::Escape), _) => self.close_popups(),
            (Some(Key::Left), Some(slider)) => self.nudge(slider, -2),
            (Some(Key::Right), Some(slider)) => self.nudge(slider, 2),
            (Some(Key::Tab | Key::Down | Key::Right), _) if !back => self.move_focus(true),
            (Some(Key::Up | Key::Left), _) => self.move_focus(false),
            (None, _) if back => self.move_focus(false),
            (Some(Key::Enter), _) => self.use_focus(),
            (None, _) if text == Some(" ") => self.use_focus(),
            _ => {}
        }
    }

    fn use_focus(&mut self) {
        if let Some(msg) = self.focus.clone() {
            self.act(msg);
        }
    }

    fn move_focus(&mut self, forward: bool) {
        let mut found: Vec<(usize, Msg)> = Vec::new();
        for (index, popup) in self.popups.iter().enumerate() {
            if matches!(popup.content, Content::Flyout(_)) {
                let messages = popup.panel.surface.scene().messages();
                for msg in messages.filter(|msg| **msg != Msg::Nothing) {
                    // Con una sola notificación, borrar esa, su grupo o todas es lo mismo.
                    if !found.iter().any(|(_, other)| other == msg) {
                        found.push((index, msg.clone()));
                    }
                }
            }
        }
        if found.is_empty() {
            return;
        }
        let now = found.iter().position(|(_, msg)| Some(msg) == self.focus.as_ref());
        let next = match (now, forward) {
            (Some(index), true) => (index + 1) % found.len(),
            (Some(index), false) => (index + found.len() - 1) % found.len(),
            (None, true) => 0,
            (None, false) => found.len() - 1,
        };
        let (index, msg) = found.swap_remove(next);
        if let Some(popup) = self.popups.get_mut(index) {
            let shift = popup.panel.surface.scene().scroll_to(&msg);
            if let Content::Flyout(flyout) = &mut popup.content {
                flyout.scroll += shift;
            }
        }
        self.focus = Some(msg);
        self.system_redraw();
    }

    /// Segundos desde 1970.
    pub fn now() -> i64 {
        Timestamp::now().as_second()
    }
}
