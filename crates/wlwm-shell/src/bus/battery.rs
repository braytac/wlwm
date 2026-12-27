//! Batería, por UPower.

use zbus::Connection;

use super::{Properties, Read, Update, Updates, follow, properties};

const SERVICE: &str = "org.freedesktop.UPower";
const ROOT: &str = "/org/freedesktop/UPower";
/// Suma de todas las baterías del equipo.
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub state: State,
    /// Minutos que faltan para vaciarse o llenarse, si se sabe.
    pub minutes: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Discharging,
    Charging,
    /// Enchufada sin cargar, o llena.
    Full,
}

pub async fn run(connection: Connection, updates: Updates) {
    let read = |connection: Connection| async move {
        let values = properties(&connection, SERVICE, DISPLAY, "org.freedesktop.UPower.Device").await?;
        Ok(battery(&values))
    };
    follow(connection, SERVICE, ROOT, updates, read, Update::Battery).await;
}

fn battery(values: &Properties) -> Option<Battery> {
    /// Un UPS también aparece, pero no es del equipo.
    const BATTERY: i64 = 2;
    if !values.flag("IsPresent") || values.number("Type") != Some(BATTERY) {
        return None;
    }
    let state = match values.number("State") {
        Some(1) => State::Charging,
        Some(4 | 5) => State::Full,
        _ => State::Discharging,
    };
    let seconds = match state {
        State::Charging => values.number("TimeToFull"),
        State::Discharging => values.number("TimeToEmpty"),
        State::Full => None,
    };
    Some(Battery {
        percent: values.float("Percentage")?.round().clamp(0.0, 100.0) as u8,
        state,
        minutes: seconds
            .filter(|seconds| *seconds >= 60)
            .and_then(|seconds| u32::try_from(seconds / 60).ok()),
    })
}

#[cfg(test)]
mod tests {
    use zbus::Variant;

    use super::*;

    #[test]
    fn a_desktop_has_no_battery() {
        let mut values = Properties::new();
        let mut set = |name: &str, value: Variant| {
            values.insert(name.into(), value.try_into_owned().unwrap());
            battery(&values)
        };
        assert_eq!(set("IsPresent", false.into()), None);
        set("Type", 2_u32.into());
        set("Percentage", 41.6.into());
        set("State", 2_u32.into());
        set("TimeToEmpty", 5400_i64.into());
        let found = set("IsPresent", true.into()).unwrap();
        assert_eq!(
            (found.percent, found.state, found.minutes),
            (42, State::Discharging, Some(90))
        );
        let charging = set("State", 1_u32.into()).unwrap();
        assert_eq!((charging.state, charging.minutes), (State::Charging, None));
    }
}
