//! Apagar, reiniciar y suspender, por logind. polkit decide si se puede.

use tracing::warn;
use zbus::{Connection, OwnedFd};

use super::call;

const LOGIND: (&str, &str, &str) = (
    "org.freedesktop.login1",
    "/org/freedesktop/login1",
    "org.freedesktop.login1.Manager",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Power {
    /// Terminar wlwm. No pasa por logind.
    SignOut,
    Suspend,
    ShutDown,
    Restart,
}

impl Power {
    const SYSTEM: [Self; 3] = [Self::Suspend, Self::ShutDown, Self::Restart];

    fn method(self) -> Option<&'static str> {
        match self {
            Self::SignOut => None,
            Self::Suspend => Some("Suspend"),
            Self::ShutDown => Some("PowerOff"),
            Self::Restart => Some("Reboot"),
        }
    }
}

/// Lo que permite este equipo. Sin logind, solo cerrar sesión.
pub async fn available(connection: &Connection) -> Vec<Power> {
    let mut available = vec![Power::SignOut];
    for power in Power::SYSTEM {
        let Some(method) = power.method() else {
            continue;
        };
        let answer: zbus::Result<String> = call(connection, LOGIND, &format!("Can{method}"), &()).await;
        match answer.as_deref() {
            // `challenge`: se puede, con contraseña.
            Ok("yes" | "challenge") => available.push(power),
            Ok(_) => {}
            Err(error) => {
                warn!(%error, "sin logind no se puede apagar ni suspender");
                break;
            }
        }
    }
    available
}

pub async fn run(connection: &Connection, power: Power) {
    let Some(method) = power.method() else {
        return;
    };
    // `true`: polkit puede pedir la contraseña.
    let result: zbus::Result<()> = call(connection, LOGIND, method, &(true,)).await;
    if let Err(error) = result {
        warn!(%error, ?power, "logind rechazó el pedido");
    }
}

/// Le pide a logind que deje de atender `what`, mientras viva lo que devuelve.
pub async fn hold(connection: &Connection, what: &[&str]) -> Option<OwnedFd> {
    if what.is_empty() {
        return None;
    }
    let body = (
        what.join(":"),
        "wlwm",
        "El panel de control eligió otra acción",
        "block",
    );
    let result: zbus::Result<OwnedFd> = call(connection, LOGIND, "Inhibit", &body).await;
    result
        .inspect_err(|error| warn!(%error, "logind va a seguir atendiendo el botón y la tapa"))
        .ok()
}
