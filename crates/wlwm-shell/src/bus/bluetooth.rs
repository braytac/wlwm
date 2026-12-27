//! Bluetooth, por BlueZ. Maneja los dispositivos ya vinculados.

use tracing::warn;
use zbus::Connection;

use super::{Objects, Read, Update, Updates, call, follow, objects, set_property, short};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bluetooth {
    pub adapter: String,
    pub enabled: bool,
    /// Los conectados primero.
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// Carga de su batería, si la informa.
    pub battery: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Enable(Bluetooth, bool),
    Connect(String),
    Disconnect(String),
}

pub async fn run(connection: Connection, updates: Updates) {
    let read =
        |connection: Connection| async move { Ok(bluetooth(&objects(&connection, SERVICE, "/").await?)) };
    follow(
        connection,
        SERVICE,
        "/org/bluez",
        updates,
        read,
        Update::Bluetooth,
    )
    .await;
}

fn bluetooth(objects: &Objects) -> Option<Bluetooth> {
    let (adapter, values) = objects
        .iter()
        .filter_map(|(path, interfaces)| Some((path, interfaces.get(ADAPTER)?)))
        .min_by_key(|(path, _)| *path)?;
    let mut devices: Vec<Device> = objects
        .iter()
        .filter_map(|(path, interfaces)| {
            let values = interfaces.get(DEVICE)?;
            let mine = values.flag("Paired") && values.text("Adapter").as_ref() == Some(adapter);
            let battery = interfaces.get("org.bluez.Battery1");
            mine.then(|| Device {
                id: path.clone(),
                name: short(&values.text("Alias").unwrap_or_default(), 100),
                connected: values.flag("Connected"),
                battery: battery
                    .and_then(|battery| battery.number("Percentage"))
                    .and_then(|percent| u8::try_from(percent).ok()),
            })
        })
        .collect();
    devices.sort_by(|a, b| (!a.connected, &a.name, &a.id).cmp(&(!b.connected, &b.name, &b.id)));
    Some(Bluetooth {
        adapter: adapter.clone(),
        enabled: values.flag("Powered"),
        devices,
    })
}

pub async fn act(connection: Connection, request: Request) {
    let done = match &request {
        Request::Enable(bluetooth, enabled) => {
            let place = (SERVICE, bluetooth.adapter.as_str(), ADAPTER);
            set_property(&connection, place, "Powered", (*enabled).into()).await
        }
        Request::Connect(id) => call(&connection, (SERVICE, id, DEVICE), "Connect", &()).await,
        Request::Disconnect(id) => call(&connection, (SERVICE, id, DEVICE), "Disconnect", &()).await,
    };
    if let Err(error) = done {
        warn!(%error, "BlueZ rechazó un pedido");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::{ObjectPath, Variant};

    use super::*;

    #[test]
    fn only_paired_devices_are_listed() {
        let mut objects = Objects::new();
        assert_eq!(bluetooth(&objects), None);
        let mut add = |path: &str, interface: &str, items: Vec<(&str, Variant)>| {
            let values = items
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.try_into_owned().unwrap()))
                .collect();
            objects
                .entry(path.to_owned())
                .or_insert_with(HashMap::new)
                .insert(interface.to_owned(), values);
        };
        let adapter = || Variant::from(ObjectPath::try_from("/org/bluez/hci0").unwrap());
        let device = |name: &'static str, paired: bool, connected: bool| {
            vec![
                ("Alias", name.into()),
                ("Paired", paired.into()),
                ("Connected", connected.into()),
                ("Adapter", adapter()),
            ]
        };
        add("/org/bluez/hci0", ADAPTER, vec![("Powered", true.into())]);
        add("/org/bluez/hci0/a", DEVICE, device("Auriculares", true, false));
        add("/org/bluez/hci0/m", DEVICE, device("Mouse", true, true));
        add(
            "/org/bluez/hci0/m",
            "org.bluez.Battery1",
            vec![("Percentage", 80_u8.into())],
        );
        add(
            "/org/bluez/hci0/v",
            DEVICE,
            device("Tele del vecino", false, false),
        );
        let found = bluetooth(&objects).unwrap();
        assert!(found.enabled);
        let names: Vec<_> = found
            .devices
            .iter()
            .map(|device| (device.name.as_str(), device.battery))
            .collect();
        assert_eq!(names, [("Mouse", Some(80)), ("Auriculares", None)]);
    }
}
