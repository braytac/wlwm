//! Zona horaria, hora y sincronización, por systemd-timedated. polkit pide permiso si hace falta.

use zbus::Connection;

use crate::{Read, call, properties};

const SERVICE: &str = "org.freedesktop.timedate1";
const PLACE: (&str, &str, &str) = (SERVICE, "/org/freedesktop/timedate1", SERVICE);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clock {
    /// Nombre de la base de zonas, como `America/Argentina/Buenos_Aires`.
    pub zone: String,
    /// La hora se ajusta por internet.
    pub automatic: bool,
    /// Hay un servicio que lo hace.
    pub can_be_automatic: bool,
    /// Ya se ajustó.
    pub synchronized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Zone(String),
    Automatic(bool),
    /// Microsegundos desde 1970.
    Time(i64),
}

pub async fn read(connection: &Connection) -> zbus::Result<Clock> {
    let values = properties(connection, SERVICE, PLACE.1, SERVICE).await?;
    Ok(Clock {
        zone: values.text("Timezone").unwrap_or_default(),
        automatic: values.flag("NTP"),
        can_be_automatic: values.flag("CanNTP"),
        synchronized: values.flag("NTPSynchronized"),
    })
}

/// El último dato de cada pedido permite que se pregunte la contraseña.
pub async fn act(connection: &Connection, request: &Request) -> zbus::Result<()> {
    match request {
        Request::Zone(zone) => call(connection, PLACE, "SetTimezone", &(zone, true)).await,
        Request::Automatic(on) => call(connection, PLACE, "SetNTP", &(on, true)).await,
        Request::Time(time) => call(connection, PLACE, "SetTime", &(time, false, true)).await,
    }
}
