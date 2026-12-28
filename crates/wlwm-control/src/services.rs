//! Servicios del sistema que usan los applets. Un hilo los atiende, con el único ejecutor
//! asíncrono del proceso, y arranca recién con el primero que hace falta.

use std::{collections::HashSet, thread};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use tracing::{error, warn};
use wlwm_system::{
    account::{self, Account},
    battery::{self, Battery},
    clock::{self, Clock},
    network::{self, Network},
};
use zbus::Connection;
use zruntime::mpmc::{self, Receiver};

use crate::data::Need;

#[derive(Debug)]
pub enum Request {
    Start(Need),
    /// Lee de nuevo un servicio que no se sigue.
    Refresh(Need),
    Network(network::Request),
    /// En orden: la hora solo se puede cambiar con el ajuste automático apagado.
    Clock(Vec<clock::Request>),
    Account(account::Request),
}

impl Request {
    /// Si pide cambiar algo. Cuando termina, bien o mal, llega un [`Update::Done`].
    pub fn is_change(&self) -> bool {
        !matches!(self, Self::Start(_) | Self::Refresh(_))
    }
}

#[derive(Debug)]
pub enum Update {
    Network(Option<Network>),
    NetworkFailed(network::Failure),
    Battery(Option<Battery>),
    Clock(Option<Clock>),
    Account(Option<Account>),
    /// Un servicio rechazó un cambio, con su motivo.
    Failed(String),
    /// Terminó un cambio.
    Done,
}

/// Sin arrancar hasta el primer pedido.
pub struct Services {
    updates: Sender<Update>,
    requests: Option<mpmc::Sender<Request>>,
}

impl Services {
    pub fn new(updates: Sender<Update>) -> Self {
        Self {
            updates,
            requests: None,
        }
    }

    pub fn ask(&mut self, request: Request) {
        let requests = self.requests.get_or_insert_with(|| {
            let (sender, receiver) = mpmc::unbounded();
            let updates = self.updates.clone();
            thread::spawn(move || zbus::block_on(serve(receiver, updates)));
            sender
        });
        if requests.try_send(request).is_err() {
            error!("el hilo de D-Bus terminó");
        }
    }
}

async fn serve(requests: Receiver<Request>, updates: Sender<Update>) {
    let connection = match Connection::system().await {
        Ok(connection) => connection,
        Err(error) => {
            warn!(%error, "falta el bus del sistema");
            // Cada applet avisa que no tiene su servicio.
            let missing = [
                Update::Network(None),
                Update::Battery(None),
                Update::Clock(None),
                Update::Account(None),
            ];
            for update in missing {
                let _ = updates.send(update);
            }
            while let Ok(request) = requests.recv().await {
                if request.is_change() {
                    let _ = updates.send(Update::Failed(error.to_string()));
                    let _ = updates.send(Update::Done);
                }
            }
            return;
        }
    };
    let mut started = HashSet::new();
    while let Ok(request) = requests.recv().await {
        let (connection, updates) = (connection.clone(), updates.clone());
        match request {
            Request::Start(need) if !started.insert(need) => {}
            Request::Start(Need::Network) => {
                let tell = move |state| updates.send(Update::Network(state)).is_ok();
                zruntime::spawn(network::run(connection, tell)).detach();
            }
            Request::Start(Need::Battery) => {
                let tell = move |state| updates.send(Update::Battery(state)).is_ok();
                zruntime::spawn(battery::run(connection, tell)).detach();
            }
            Request::Start(need) | Request::Refresh(need) => {
                zruntime::spawn(async move { read(&connection, need, &updates).await }).detach();
            }
            // Pueden tardar, por ejemplo mientras se escribe una contraseña.
            Request::Network(request) => {
                let work = async move {
                    let failed = |failure| updates.send(Update::NetworkFailed(failure)).is_ok();
                    network::act(connection, request, failed).await;
                    let _ = updates.send(Update::Done);
                };
                zruntime::spawn(work).detach();
            }
            Request::Clock(requests) => {
                let work = async move {
                    for request in requests {
                        let done = clock::act(&connection, &request).await;
                        tell_failure(&done, &updates);
                        if done.is_err() {
                            break;
                        }
                    }
                    let _ = updates.send(Update::Done);
                    read(&connection, Need::Clock, &updates).await;
                };
                zruntime::spawn(work).detach();
            }
            Request::Account(request) => {
                let work = async move {
                    let done = match account::read(&connection).await {
                        Ok(account) => account::act(&connection, &account, &request).await,
                        Err(error) => Err(error),
                    };
                    tell_failure(&done, &updates);
                    let _ = updates.send(Update::Done);
                    read(&connection, Need::Account, &updates).await;
                };
                zruntime::spawn(work).detach();
            }
        }
    }
}

fn tell_failure(done: &zbus::Result<()>, updates: &Sender<Update>) {
    if let Err(error) = done {
        warn!(%error, "un servicio rechazó el cambio");
        let reason = match error {
            zbus::Error::MethodError(name, detail, _) => detail.clone().unwrap_or_else(|| name.to_string()),
            other => other.to_string(),
        };
        let _ = updates.send(Update::Failed(reason));
    }
}

/// Lee una vez un servicio que se apaga solo cuando no se usa: seguirlo lo tendría despierto.
async fn read(connection: &Connection, need: Need, updates: &Sender<Update>) {
    let update = match need {
        Need::Clock => Update::Clock(clock::read(connection).await.inspect_err(missing).ok()),
        Need::Account => Update::Account(account::read(connection).await.inspect_err(missing).ok()),
        _ => return,
    };
    let _ = updates.send(update);
}

fn missing(error: &zbus::Error) {
    warn!(%error, "no se pudo leer un servicio");
}
