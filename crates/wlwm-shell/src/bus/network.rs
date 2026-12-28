//! Redes, por NetworkManager. Las contraseñas se le pasan a él y no se guardan acá.

use std::{collections::HashMap, time::Duration};

use futures_util::{
    StreamExt,
    future::{Either, select},
};
use tracing::{info, warn};
use zbus::{Connection, MatchRule, MessageStream, ObjectPath, OwnedObjectPath, Variant, message::Type};

use super::{Objects, Properties, Read, Update, Updates, bytes, call, follow, objects, set_property, sleep};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
/// Lo que se espera a que una red acepte la contraseña.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Network {
    /// Placa de cable, si hay.
    pub wired: Option<Link>,
    pub wifi: Option<Wifi>,
    /// Conectada, pero sin salida a internet.
    pub limited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Down,
    Connecting,
    Up,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wifi {
    pub enabled: bool,
    /// La conectada primero, y las demás por intensidad.
    pub points: Vec<Point>,
}

/// Una red inalámbrica. Si varios equipos dan la misma, cuenta el de mejor señal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    /// Ruta en NetworkManager.
    pub id: String,
    device: String,
    /// Conexión en uso, si es esta red.
    active: Option<String>,
    pub name: String,
    ssid: Vec<u8>,
    /// De 0 a 100.
    pub strength: u8,
    pub security: Security,
    pub link: Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    Open,
    Password,
    /// Pide usuario o certificado: hay que configurarla en NetworkManager.
    Enterprise,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Buscar redes de nuevo.
    Scan,
    EnableWifi(bool),
    /// Con contraseña si no se usó antes.
    Connect(Point, Option<String>),
    Disconnect(Point),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Es la primera vez que se usa esta red.
    NeedsPassword(String),
    /// No aceptó la conexión, por ejemplo por la contraseña.
    Rejected(String),
}

impl Network {
    pub fn point(&self) -> Option<&Point> {
        let points = &self.wifi.as_ref()?.points;
        points.first().filter(|point| point.link != Link::Down)
    }
}

pub async fn run(connection: Connection, updates: Updates) {
    let read = |connection: Connection| async move {
        let objects = objects(&connection, SERVICE, "/org/freedesktop").await?;
        Ok(network(&objects))
    };
    follow(connection, SERVICE, PATH, updates, read, Update::Network).await;
}

fn network(objects: &Objects) -> Option<Network> {
    const ETHERNET: i64 = 1;
    const WIFI: i64 = 2;
    let get = |path: &str, interface: &str| objects.get(path)?.get(interface);
    let manager = get(PATH, SERVICE)?;
    let mut network = Network::default();
    let mut devices: Vec<(&String, &Properties)> = objects
        .iter()
        .filter_map(|(path, interfaces)| Some((path, interfaces.get(DEVICE)?)))
        .collect();
    devices.sort_by_key(|(path, _)| *path);
    for (path, device) in devices {
        let link = match device.number("State").unwrap_or(0) {
            100 => Link::Up,
            40..=90 => Link::Connecting,
            _ => Link::Down,
        };
        match device.number("DeviceType") {
            Some(ETHERNET) if device.flag("Managed") => {
                let best = network.wired.map_or(link, |other| better(other, link));
                network.wired = Some(best);
            }
            Some(WIFI) if network.wifi.is_none() => {
                let current = get(path, WIRELESS).and_then(|wireless| wireless.text("ActiveAccessPoint"));
                let active = device.text("ActiveConnection");
                let paths = get(path, WIRELESS).and_then(|wireless| wireless.get("AccessPoints"));
                let paths = paths.map(|paths| super::list(paths)).unwrap_or_default();
                let mut points: Vec<Point> = Vec::new();
                for id in paths.iter().filter_map(super::text) {
                    let Some(mut point) = get(&id, ACCESS_POINT).and_then(|values| point(&id, values)) else {
                        continue;
                    };
                    point.device.clone_from(path);
                    if current.as_ref() == Some(&id) {
                        point.link = link;
                        point.active = active.clone().filter(|_| link != Link::Down);
                    }
                    match points.iter_mut().find(|other| other.ssid == point.ssid) {
                        Some(other) => {
                            let wins = |point: &Point| (point.link != Link::Down, point.strength);
                            if wins(&point) > wins(other) {
                                *other = point;
                            }
                        }
                        None => points.push(point),
                    }
                }
                points.sort_by(|a, b| {
                    let key = |point: &Point| (point.link == Link::Down, 4 - bars(point.strength));
                    (key(a), &a.name).cmp(&(key(b), &b.name))
                });
                network.wifi = Some(Wifi {
                    enabled: manager.flag("WirelessEnabled"),
                    points,
                });
            }
            _ => {}
        }
    }
    /// Sin internet, o con una página que pide entrar.
    const LIMITED: [i64; 2] = [2, 3];
    let connectivity = manager.number("Connectivity").unwrap_or(0);
    network.limited = LIMITED.contains(&connectivity);
    (network.wired.is_some() || network.wifi.is_some()).then_some(network)
}

fn better(a: Link, b: Link) -> Link {
    match (a, b) {
        (Link::Up, _) | (_, Link::Up) => Link::Up,
        (Link::Connecting, _) | (_, Link::Connecting) => Link::Connecting,
        _ => Link::Down,
    }
}

/// Barras del ícono, de 1 a 4.
pub fn bars(strength: u8) -> u8 {
    match strength {
        0..30 => 1,
        30..55 => 2,
        55..80 => 3,
        _ => 4,
    }
}

fn point(id: &str, values: &Properties) -> Option<Point> {
    const PRIVACY: i64 = 1;
    const KEY_802_1X: i64 = 0x200;
    let ssid = bytes(values.get("Ssid")?, 32)?;
    let name: String = String::from_utf8_lossy(&ssid)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flags = |name| values.number(name).unwrap_or(0);
    let keys = flags("WpaFlags") | flags("RsnFlags");
    let security = if keys & KEY_802_1X != 0 {
        Security::Enterprise
    } else if keys != 0 || flags("Flags") & PRIVACY != 0 {
        Security::Password
    } else {
        Security::Open
    };
    Some(Point {
        id: id.to_owned(),
        device: String::new(),
        active: None,
        name,
        ssid,
        strength: flags("Strength").clamp(0, 100) as u8,
        security,
        link: Link::Down,
    })
}

pub async fn act(connection: Connection, request: Request, updates: Updates) {
    let manager = (SERVICE, PATH, SERVICE);
    let done = match request {
        Request::Scan => scan(&connection).await,
        Request::EnableWifi(enabled) => {
            set_property(&connection, manager, "WirelessEnabled", enabled.into()).await
        }
        Request::Disconnect(point) => match point.active.as_deref().map(ObjectPath::try_from) {
            Some(Ok(active)) => call(&connection, manager, "DeactivateConnection", &(active,)).await,
            _ => Ok(()),
        },
        Request::Connect(point, password) => match connect(&connection, &point, password).await {
            Ok(None) => Ok(()),
            Ok(Some(failure)) => {
                let _ = updates.send(Update::NetworkFailed(failure));
                Ok(())
            }
            Err(error) => {
                let _ = updates.send(Update::NetworkFailed(Failure::Rejected(point.id)));
                Err(error)
            }
        },
    };
    if let Err(error) = done {
        warn!(%error, "NetworkManager rechazó un pedido");
    }
}

async fn scan(connection: &Connection) -> zbus::Result<()> {
    let objects = objects(connection, SERVICE, "/org/freedesktop").await?;
    for (path, interfaces) in objects {
        if interfaces.contains_key(WIRELESS) {
            let options: HashMap<&str, Variant> = HashMap::new();
            let place = (SERVICE, path.as_str(), WIRELESS);
            // Si acaba de buscar, lo rechaza: la lista ya está al día.
            if let Err(error) = call::<()>(connection, place, "RequestScan", &(options,)).await {
                info!(%error, "no se buscaron redes");
            }
        }
    }
    Ok(())
}

/// Se conecta y espera el resultado.
async fn connect(
    connection: &Connection,
    point: &Point,
    password: Option<String>,
) -> zbus::Result<Option<Failure>> {
    let manager = (SERVICE, PATH, SERVICE);
    let device = ObjectPath::try_from(point.device.as_str())?;
    let access_point = ObjectPath::try_from(point.id.as_str())?;
    // Se escucha desde antes: el resultado puede llegar enseguida.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)
        .interface(ACTIVE)
        .member("StateChanged")
        .build()?;
    let states = MessageStream::for_match_rule(rule, connection, None).await?;

    let (saved, active) = if password.is_none() && point.security != Security::Open {
        // Con «/» usa lo que tenga guardado para esta red.
        let any = ObjectPath::try_from("/")?;
        let body = (any, &device, &access_point);
        let known: zbus::Result<OwnedObjectPath> =
            call(connection, manager, "ActivateConnection", &body).await;
        match known {
            Ok(active) => (None, active),
            Err(zbus::Error::MethodError(..)) => {
                return Ok(Some(Failure::NeedsPassword(point.id.clone())));
            }
            Err(error) => return Err(error),
        }
    } else {
        let mut settings: HashMap<&str, HashMap<&str, Variant>> = HashMap::new();
        if let Some(password) = &password {
            // NetworkManager completa el resto según lo que ofrece la red.
            let security = HashMap::from([("psk", Variant::from(password.as_str()))]);
            settings.insert("802-11-wireless-security", security);
        }
        let body = (settings, &device, &access_point);
        let (saved, active): (OwnedObjectPath, OwnedObjectPath) =
            call(connection, manager, "AddAndActivateConnection", &body).await?;
        (Some(saved), active)
    };
    if wait(states, active.as_str()).await {
        return Ok(None);
    }
    // Una contraseña equivocada no tiene que quedar guardada.
    if let Some(saved) = saved {
        let place = (
            SERVICE,
            saved.as_str(),
            "org.freedesktop.NetworkManager.Settings.Connection",
        );
        call::<()>(connection, place, "Delete", &()).await?;
    }
    Ok(Some(Failure::Rejected(point.id.clone())))
}

/// Si la conexión `active` llegó a funcionar.
async fn wait(mut states: MessageStream, active: &str) -> bool {
    const ACTIVATED: u32 = 2;
    const DEACTIVATED: u32 = 4;
    let result = async {
        while let Some(message) = states.next().await {
            let Ok(message) = message else { return false };
            if message.header().path().map(|path| path.as_str()) != Some(active) {
                continue;
            }
            match message.body().deserialize::<(u32, u32)>() {
                Ok((ACTIVATED, _)) => return true,
                Ok((DEACTIVATED, _)) => return false,
                _ => {}
            }
        }
        false
    };
    match select(Box::pin(result), Box::pin(sleep(PATIENCE))).await {
        Either::Left((done, _)) => done,
        Either::Right(_) => false,
    }
}

#[cfg(test)]
impl Point {
    pub fn sample(name: &str, strength: u8, security: Security, link: Link) -> Self {
        Self {
            id: name.to_owned(),
            device: String::new(),
            active: None,
            name: name.to_owned(),
            ssid: name.into(),
            strength,
            security,
            link,
        }
    }
}

#[cfg(test)]
mod tests {
    use zbus::OwnedVariant;

    use super::*;

    fn values(items: Vec<(&str, Variant<'static>)>) -> Properties {
        items
            .into_iter()
            .map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).unwrap()))
            .collect()
    }

    fn path(text: &str) -> Variant<'static> {
        Variant::from(ObjectPath::try_from(text.to_owned()).unwrap())
    }

    fn access_point(name: &str, strength: u8, keys: u32) -> HashMap<String, Properties> {
        let values = values(vec![
            ("Ssid", Variant::from(name.as_bytes().to_vec())),
            ("Strength", strength.into()),
            ("Flags", 0_u32.into()),
            ("WpaFlags", 0_u32.into()),
            ("RsnFlags", keys.into()),
        ]);
        HashMap::from([(ACCESS_POINT.to_owned(), values)])
    }

    #[test]
    fn networks_are_grouped_and_sorted() {
        let mut objects = Objects::new();
        assert_eq!(network(&objects), None);
        let manager = values(vec![
            ("WirelessEnabled", true.into()),
            ("Connectivity", 4_u32.into()),
        ]);
        objects.insert(PATH.into(), HashMap::from([(SERVICE.into(), manager)]));
        // Sin placas no hay nada que mostrar.
        assert_eq!(network(&objects), None);

        let ids: Vec<ObjectPath> = ["/a", "/b", "/c", "/d", "/e"]
            .map(|id| ObjectPath::try_from(id).unwrap())
            .to_vec();
        let device = values(vec![
            ("DeviceType", 2_u32.into()),
            ("State", 100_u32.into()),
            ("ActiveConnection", path("/activa")),
        ]);
        let wireless = values(vec![
            ("ActiveAccessPoint", path("/b")),
            ("AccessPoints", Variant::from(ids)),
        ]);
        let wifi = HashMap::from([(DEVICE.into(), device), (WIRELESS.into(), wireless)]);
        objects.insert("/wifi".into(), wifi);
        objects.insert("/a".into(), access_point("Casa", 90, 0x100));
        objects.insert("/b".into(), access_point("Casa", 40, 0x100));
        objects.insert("/c".into(), access_point("Bar", 95, 0));
        objects.insert("/d".into(), access_point("Oficina\n", 99, 0x200));
        // Una red oculta no tiene nombre.
        objects.insert("/e".into(), access_point("", 99, 0));

        let found = network(&objects).unwrap();
        assert_eq!(found.wired, None);
        let wifi = found.wifi.as_ref().unwrap();
        let points: Vec<_> = wifi
            .points
            .iter()
            .map(|point| (point.name.as_str(), point.security, point.link))
            .collect();
        assert_eq!(
            points,
            [
                ("Casa", Security::Password, Link::Up),
                ("Bar", Security::Open, Link::Down),
                ("Oficina ", Security::Enterprise, Link::Down),
            ]
        );
        assert_eq!(found.point().unwrap().active.as_deref(), Some("/activa"));

        let wired = |state: u32| {
            let device = values(vec![
                ("DeviceType", 1_u32.into()),
                ("State", state.into()),
                ("Managed", true.into()),
            ]);
            HashMap::from([(DEVICE.into(), device)])
        };
        objects.insert("/cable1".into(), wired(100));
        objects.insert("/cable2".into(), wired(20));
        assert_eq!(network(&objects).unwrap().wired, Some(Link::Up));
    }
}
