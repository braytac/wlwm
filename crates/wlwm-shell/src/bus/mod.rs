//! Servicios de D-Bus. Un hilo los atiende a todos, con el único ejecutor asíncrono del proceso.
//!
//! Cada servicio lee su estado, lo cuenta si cambió y espera el próximo aviso: en reposo no hay
//! nada que hacer. Si no está, o se va, se cuenta que no hay nada y se espera a que aparezca.

pub mod dbusmenu;
pub mod notify;
pub mod screensaver;
pub mod tray;

#[cfg(test)]
mod tests;

use std::thread;

use smithay_client_toolkit::reexports::calloop::channel;
use tracing::{error, warn};
pub use wlwm_system::{
    Changes, Properties, Read, battery, bluetooth, brightness, bytes, call, fields, flag, list, network,
    number, power, properties, short, text, unwrap,
};
use zbus::Connection;
use zruntime::mpmc::{self, Receiver};

/// Lo que se le pide a un servicio.
#[derive(Debug)]
pub enum Request {
    Power(power::Power),
    /// Lo que logind deja de atender, como `handle-lid-switch`.
    Hold(Vec<&'static str>),
    Tray(tray::Request),
    Notify(notify::Request),
    Network(network::Request),
    Bluetooth(bluetooth::Request),
    Brightness(brightness::Request),
}

/// Lo que cambió.
#[derive(Debug)]
pub enum Update {
    Power(Vec<power::Power>),
    Tray(Vec<tray::Item>),
    /// Menú de un ícono, por su clave. Vacío si no tiene.
    TrayMenu(String, Vec<dbusmenu::Entry>),
    Notify(notify::Event),
    Network(Option<network::Network>),
    /// No se pudo conectar a una red.
    NetworkFailed(network::Failure),
    Bluetooth(Option<bluetooth::Bluetooth>),
    Battery(Option<battery::Battery>),
    /// De 0 a 100.
    Brightness(Option<u8>),
    /// Algún programa pide que no se cuente el tiempo sin uso.
    Inhibited(bool),
}

/// Hacia el hilo que dibuja.
pub type Updates = channel::Sender<Update>;

pub struct Bus(mpmc::Sender<Request>);

impl Bus {
    pub fn ask(&self, request: Request) {
        if self.0.try_send(request).is_err() {
            error!("el hilo de D-Bus terminó");
        }
    }
}

pub fn start(updates: Updates) -> Bus {
    let (sender, receiver) = mpmc::unbounded();
    thread::spawn(move || zbus::block_on(serve(receiver, updates)));
    Bus(sender)
}

/// Reparte los pedidos entre los servicios que arrancaron.
async fn serve(requests: Receiver<Request>, updates: Updates) {
    let system = Connection::system()
        .await
        .inspect_err(
            |error| warn!(%error, "sin red, batería, Bluetooth ni energía: falta el bus del sistema"),
        )
        .ok();
    let session = Connection::session()
        .await
        .inspect_err(|error| warn!(%error, "sin íconos de sistema ni notificaciones: falta el bus de sesión"))
        .ok();
    let (tray, tray_requests) = mpmc::unbounded();
    let (notify, notify_requests) = mpmc::unbounded();
    let (backlight, backlight_requests) = mpmc::unbounded();
    if let Some(session) = &session {
        zruntime::spawn(tray::run(session.clone(), tray_requests, updates.clone())).detach();
        zruntime::spawn(notify::run(session.clone(), notify_requests, updates.clone())).detach();
        // Anidado, el pedido es para el escritorio de afuera, que es el que apaga las pantallas.
        if std::env::var_os(wlwm_ipc::NESTED).is_none() {
            zruntime::spawn(screensaver::run(session.clone(), updates.clone())).detach();
        }
    }
    if let Some(system) = &system {
        zruntime::spawn(network::run(system.clone(), tell(&updates, Update::Network))).detach();
        zruntime::spawn(bluetooth::run(system.clone(), tell(&updates, Update::Bluetooth))).detach();
        zruntime::spawn(battery::run(system.clone(), tell(&updates, Update::Battery))).detach();
        zruntime::spawn(brightness::run(
            system.clone(),
            backlight_requests,
            tell(&updates, Update::Brightness),
        ))
        .detach();
        let (system, updates) = (system.clone(), updates.clone());
        zruntime::spawn(async move {
            let available = power::available(&system).await;
            let _ = updates.send(Update::Power(available));
        })
        .detach();
    }
    // Soltarlo le devuelve todo a logind.
    let mut held = None;
    while let Ok(request) = requests.recv().await {
        // Un servicio que no arrancó no recibe nada: no hay a quién avisarle.
        match (request, &system) {
            (Request::Tray(request), _) => drop(tray.try_send(request)),
            (Request::Notify(request), _) => drop(notify.try_send(request)),
            (Request::Brightness(request), _) => drop(backlight.try_send(request)),
            // Estos pueden tardar, por ejemplo mientras se escribe una contraseña.
            (Request::Power(power), Some(system)) => {
                let system = system.clone();
                zruntime::spawn(async move { power::run(&system, power).await }).detach();
            }
            (Request::Hold(what), Some(system)) => {
                let new = power::hold(system, &what).await;
                drop(std::mem::replace(&mut held, new));
            }
            (Request::Network(request), Some(system)) => {
                let failed = tell(&updates, Update::NetworkFailed);
                zruntime::spawn(network::act(system.clone(), request, failed)).detach();
            }
            (Request::Bluetooth(request), Some(system)) => {
                zruntime::spawn(bluetooth::act(system.clone(), request)).detach();
            }
            (_, None) => {}
        }
    }
}

/// Manda a la barra lo que cuenta un servicio.
fn tell<T: 'static>(
    updates: &Updates,
    update: fn(T) -> Update,
) -> impl Fn(T) -> bool + Send + Sync + 'static {
    let updates = updates.clone();
    move |state| updates.send(update(state)).is_ok()
}
