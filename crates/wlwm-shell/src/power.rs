//! Apagar, reiniciar y suspender, por logind. polkit decide si se puede.

use tracing::warn;
use zbus::{Connection, Proxy, block_on};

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

async fn manager() -> zbus::Result<Proxy<'static>> {
    Proxy::new_owned(
        Connection::system().await?,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await
}

/// Lo que permite este equipo. Sin logind, solo cerrar sesión.
pub fn available() -> Vec<Power> {
    let mut available = vec![Power::SignOut];
    let asked = block_on(async {
        let manager = manager().await?;
        for power in Power::SYSTEM {
            let Some(method) = power.method() else {
                continue;
            };
            let answer: zbus::Result<String> = manager.call(format!("Can{method}"), &()).await;
            // `challenge`: se puede, con contraseña.
            if matches!(answer.as_deref(), Ok("yes" | "challenge")) {
                available.push(power);
            }
        }
        zbus::Result::Ok(())
    });
    if let Err(error) = asked {
        warn!(%error, "sin logind no se puede apagar ni suspender");
    }
    available
}

pub fn run(power: Power) {
    let Some(method) = power.method() else {
        return;
    };
    // `true`: polkit puede pedir la contraseña.
    let result = block_on(async { manager().await?.call::<_, _, ()>(method, &(true,)).await });
    if let Err(error) = result {
        warn!(%error, ?power, "logind rechazó el pedido");
    }
}
