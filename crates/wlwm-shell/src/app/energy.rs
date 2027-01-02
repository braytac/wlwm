//! Protector, apagar las pantallas y suspender tras un rato sin uso, y qué hacen el botón y la tapa.

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{Connection, QueueHandle},
        protocols::ext::idle_notify::v1::client::{
            ext_idle_notification_v1::{Event, ExtIdleNotificationV1},
            ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
        },
    },
};
use wlwm_config::{Lock, Power as Settings, PowerAction, Saver};
use wlwm_ipc::Request;

use super::App;
use crate::bus::{self, battery::State, power::Power};

/// Lo que se hace cuando nadie usa el equipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idle {
    Saver,
    ScreensOff,
    Suspend,
}

/// Datos de los objetos de ext-idle-notify.
pub struct IdleData(pub Option<Idle>);

#[derive(Default)]
pub struct Energy {
    notifier: Option<ExtIdleNotifierV1>,
    waiting: Vec<ExtIdleNotificationV1>,
    /// Minutos de cada espera.
    times: Option<Times>,
    /// Un programa pidió que no se cuente, como un reproductor con un video.
    inhibited: bool,
    /// Lo que se le pidió a logind que no atienda.
    held: Vec<&'static str>,
}

/// Minutos sin uso hasta cada cosa; cero es nunca.
type Times = [(Idle, u16); 3];

fn times(settings: &Settings, lock: &Lock, on_battery: bool) -> Times {
    let (screens, suspend) = if on_battery {
        (settings.screen_off_battery, settings.suspend_battery)
    } else {
        (settings.screen_off, settings.suspend)
    };
    let saver = if lock.saver == Saver::None { 0 } else { lock.wait };
    [
        (Idle::Saver, saver),
        (Idle::ScreensOff, screens),
        (Idle::Suspend, suspend),
    ]
}

fn held(settings: &Settings) -> Vec<&'static str> {
    let taken = |action, what| (action != PowerAction::System).then_some(what);
    let button = taken(settings.button, "handle-power-key");
    button
        .into_iter()
        .chain(taken(settings.lid, "handle-lid-switch"))
        .collect()
}

impl Energy {
    /// Sin ese protocolo no se cuenta el tiempo sin uso.
    pub fn new(notifier: Option<ExtIdleNotifierV1>) -> Self {
        Self {
            notifier,
            ..Self::default()
        }
    }
}

impl App {
    /// Vuelve a contar si cambiaron los tiempos o se enchufó el equipo.
    pub fn watch_idle(&mut self) {
        // Anidado, el escritorio de afuera se encarga.
        if std::env::var_os(wlwm_ipc::NESTED).is_some() {
            return;
        }
        let battery = self.model.system.battery.as_ref();
        let on_battery = battery.is_some_and(|battery| battery.state == State::Discharging);
        let mut times = times(&self.config.power, &self.config.lock, on_battery);
        if self.energy.inhibited {
            times = times.map(|(idle, _)| (idle, 0));
        }
        let (Some(notifier), Some(seat)) = (&self.energy.notifier, self.seats.seats().next()) else {
            return;
        };
        if self.energy.times == Some(times) {
            return;
        }
        self.energy.times = Some(times);
        self.energy
            .waiting
            .drain(..)
            .for_each(|waiting| waiting.destroy());
        for (idle, minutes) in times {
            if minutes > 0 {
                let time = u32::from(minutes) * 60_000;
                let data = IdleData(Some(idle));
                let waiting = notifier.get_idle_notification(time, &seat, &self.qh, data);
                self.energy.waiting.push(waiting);
            }
        }
    }

    /// Mientras dura el pedido no hay esperas; al terminar se empieza a contar de cero.
    pub fn inhibit_idle(&mut self, inhibited: bool) {
        self.energy.inhibited = inhibited;
        self.watch_idle();
    }

    /// Le pide a logind que deje de atender lo que tiene otra acción elegida.
    pub fn take_buttons(&mut self) {
        let held = held(&self.config.power);
        if held != self.energy.held && std::env::var_os(wlwm_ipc::NESTED).is_none() {
            self.bus.ask(bus::Request::Hold(held.clone()));
            self.energy.held = held;
        }
    }

    pub fn power_button(&mut self) {
        self.act_on_power(self.config.power.button);
    }

    pub fn lid_closed(&mut self) {
        self.act_on_power(self.config.power.lid);
    }

    fn act_on_power(&mut self, action: PowerAction) {
        let power = match action {
            // De esto se ocupa logind.
            PowerAction::System | PowerAction::Nothing => return,
            PowerAction::Suspend => Power::Suspend,
            PowerAction::ShutDown => Power::ShutDown,
        };
        self.bus.ask(bus::Request::Power(power));
    }
}

impl Dispatch2<ExtIdleNotifierV1, App> for IdleData {
    fn event(
        &self,
        _: &mut App,
        _: &ExtIdleNotifierV1,
        _: ext_idle_notifier_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
    }
}

impl Dispatch2<ExtIdleNotificationV1, App> for IdleData {
    fn event(
        &self,
        app: &mut App,
        _: &ExtIdleNotificationV1,
        event: Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        match (event, self.0) {
            (Event::Idled, Some(Idle::Saver)) => app.tell(&Request::Saver),
            (Event::Idled, Some(Idle::ScreensOff)) => app.tell(&Request::ScreensOff),
            (Event::Idled, Some(Idle::Suspend)) => app.bus.ask(bus::Request::Power(Power::Suspend)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logind_only_loses_what_has_another_action() {
        let mut settings = Settings::default();
        assert!(held(&settings).is_empty());
        settings.lid = PowerAction::Nothing;
        assert_eq!(held(&settings), ["handle-lid-switch"]);
    }

    #[test]
    fn the_saver_waits_only_if_there_is_one() {
        let minutes = |lock: &Lock, on_battery| {
            times(&Settings::default(), lock, on_battery).map(|(_, minutes)| minutes)
        };
        let mut lock = Lock::default();
        assert_eq!(minutes(&lock, false), [0, 15, 0]);
        lock.saver = Saver::Clock;
        assert_eq!(minutes(&lock, true), [10, 5, 20]);
    }
}
