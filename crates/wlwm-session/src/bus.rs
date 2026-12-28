//! D-Bus: les cuenta el entorno a los servicios, y escucha a logind.

use std::{collections::HashMap, ffi::OsString, sync::mpsc, thread};

use futures_util::StreamExt;
use tracing::{debug, info, warn};
use wlwm_system::call;
use zbus::{Connection, MatchRule, MessageStream, OwnedFd, OwnedObjectPath, message::Type};
use zruntime::mpmc::{self, Receiver};

use crate::{setup, supervisor::Message};

const DBUS: (&str, &str, &str) = (
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
);
const SYSTEMD: (&str, &str, &str) = (
    "org.freedesktop.systemd1",
    "/org/freedesktop/systemd1",
    "org.freedesktop.systemd1.Manager",
);
const LOGIND: (&str, &str, &str) = (
    "org.freedesktop.login1",
    "/org/freedesktop/login1",
    "org.freedesktop.login1.Manager",
);
/// Avisa a los servicios de systemd que hay una sesión gráfica.
const TARGET: &str = "wlwm-session.target";

pub enum Request {
    /// La pantalla ya está bloqueada: el equipo se puede suspender.
    Sleep,
    /// Cierra lo que se avisó y contesta.
    Stop(mpsc::Sender<()>),
}

pub struct Bus(mpmc::Sender<Request>);

impl Bus {
    /// Falso si el hilo de D-Bus terminó.
    pub fn ask(&self, request: Request) -> bool {
        self.0.try_send(request).is_ok()
    }
}

/// `display` es el socket Wayland de la sesión, y `x11` el `DISPLAY` de Xwayland.
pub fn start(display: OsString, x11: Option<OsString>, messages: mpsc::Sender<Message>) -> Bus {
    let (sender, receiver) = mpmc::unbounded();
    thread::spawn(move || zbus::block_on(serve(display, x11, receiver, messages)));
    Bus(sender)
}

async fn serve(
    display: OsString,
    x11: Option<OsString>,
    requests: Receiver<Request>,
    messages: mpsc::Sender<Message>,
) {
    // Anidada, el systemd y el logind del usuario son del otro escritorio.
    let nested = setup::is_nested();
    let session = Connection::session()
        .await
        .inspect_err(|error| warn!(%error, "sin bus de sesión no hay portales ni notificaciones"))
        .ok();
    let mut target = false;
    if let Some(session) = &session {
        target = export(session, &environment(display, x11), !nested).await;
    }
    // Solo falla si la sesión ya terminó.
    let _ = messages.send(Message::Exported);
    let (ready, sleep) = mpmc::unbounded();
    if !nested {
        match Connection::system().await {
            Ok(system) => {
                zruntime::spawn(watch_sleep(system.clone(), sleep, messages.clone())).detach();
                zruntime::spawn(watch_lock(system, messages)).detach();
            }
            Err(error) => warn!(%error, "sin bus del sistema no se bloquea antes de suspender"),
        }
    }
    while let Ok(request) = requests.recv().await {
        match request {
            Request::Sleep => drop(ready.try_send(())),
            Request::Stop(done) => {
                if let Some(session) = &session
                    && target
                {
                    stop(session).await;
                }
                let _ = done.send(());
                return;
            }
        }
    }
}

fn environment(display: OsString, x11: Option<OsString>) -> HashMap<&'static str, String> {
    setup::EXPORTED
        .into_iter()
        .filter_map(|name| {
            let value = match name {
                "WAYLAND_DISPLAY" => Some(display.clone()),
                // Nunca el heredado, que sería de otro escritorio.
                "DISPLAY" => x11.clone(),
                _ => std::env::var_os(name),
            };
            // D-Bus solo lleva texto.
            Some((name, value?.into_string().ok()?))
        })
        .collect()
}

/// Les cuenta el entorno a los servicios que se abran desde ahora. Verdadero si quedó avisado
/// systemd.
async fn export(session: &Connection, environment: &HashMap<&str, String>, systemd: bool) -> bool {
    let result: zbus::Result<()> = call(session, DBUS, "UpdateActivationEnvironment", &(environment,)).await;
    if let Err(error) = result {
        warn!(%error, "los servicios de D-Bus no conocen el entorno de la sesión");
    }
    if !systemd {
        return false;
    }
    let pairs: Vec<String> = environment
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    if let Err(error) = call::<()>(session, SYSTEMD, "SetEnvironment", &(pairs,)).await {
        debug!(%error, "no hay systemd de usuario");
        return false;
    }
    let started: zbus::Result<OwnedObjectPath> =
        call(session, SYSTEMD, "StartUnit", &(TARGET, "replace")).await;
    if let Err(error) = started {
        warn!(%error, "systemd no pudo avisar que empezó la sesión gráfica");
    }
    true
}

async fn stop(session: &Connection) {
    let stopped: zbus::Result<OwnedObjectPath> =
        call(session, SYSTEMD, "StopUnit", &(TARGET, "replace")).await;
    let names: Vec<&str> = setup::EXPORTED
        .into_iter()
        // Esta es de todo el usuario.
        .filter(|name| *name != "XDG_RUNTIME_DIR")
        .collect();
    let cleaned = call::<()>(session, SYSTEMD, "UnsetEnvironment", &(names,)).await;
    if let Err(error) = stopped.map(|_| ()).and(cleaned) {
        warn!(%error, "systemd no se enteró de que terminó la sesión");
    }
}

/// Retiene la suspensión hasta que la pantalla esté bloqueada.
async fn watch_sleep(system: Connection, ready: Receiver<()>, messages: mpsc::Sender<Message>) {
    let signals = async {
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIND.0)
            .interface(LOGIND.2)
            .member("PrepareForSleep")
            .build()?;
        MessageStream::for_match_rule(rule, &system, None).await
    };
    let mut signals = match signals.await {
        Ok(signals) => signals,
        Err(error) => {
            warn!(%error, "no se va a bloquear antes de suspender");
            return;
        }
    };
    let mut held = hold(&system).await;
    while let Some(signal) = signals.next().await {
        let Some(sleeping) = signal
            .ok()
            .and_then(|signal| signal.body().deserialize::<bool>().ok())
        else {
            continue;
        };
        if !sleeping {
            held = hold(&system).await;
            continue;
        }
        // Una respuesta que llegó tarde era para la vez anterior.
        while ready.try_recv().is_ok() {}
        if messages.send(Message::Sleeping).is_err() || ready.recv().await.is_err() {
            return;
        }
        // Soltarlo le avisa a logind que puede seguir.
        drop(held.take());
    }
}

async fn hold(system: &Connection) -> Option<OwnedFd> {
    let body = ("sleep", "wlwm", "Bloquear la pantalla", "delay");
    call(system, LOGIND, "Inhibit", &body)
        .await
        .inspect_err(|error| info!(%error, "sin logind no se sabe cuándo se suspende"))
        .ok()
}

/// `loginctl lock-session` y los programas que piden bloquear.
async fn watch_lock(system: Connection, messages: mpsc::Sender<Message>) {
    let signals = async {
        let path: OwnedObjectPath = call(&system, LOGIND, "GetSessionByPID", &(std::process::id(),)).await?;
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(LOGIND.0)
            .interface("org.freedesktop.login1.Session")
            .member("Lock")
            .path(path)
            .build()?;
        MessageStream::for_match_rule(rule, &system, None).await
    };
    match signals.await {
        Ok(mut signals) => {
            while signals.next().await.is_some() {
                if messages.send(Message::LockAsked).is_err() {
                    return;
                }
            }
        }
        Err(error) => info!(%error, "logind no conoce esta sesión"),
    }
}
