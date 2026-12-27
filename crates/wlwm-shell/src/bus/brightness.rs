//! Brillo de la pantalla del equipo. Se lee del núcleo y lo cambia logind, sin permisos de más.

use std::{fs, path::Path};

use tracing::warn;
use zbus::Connection;
use zruntime::mpmc::Receiver;

use super::{Update, Updates, call};

const FOLDER: &str = "/sys/class/backlight";
/// Con menos, muchas pantallas se apagan.
const LEAST: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Volver a leerlo: otro programa lo pudo cambiar.
    Refresh,
    Set(u8),
    Step(i8),
}

#[derive(Debug, PartialEq, Eq)]
struct Backlight {
    name: String,
    now: u32,
    most: u32,
}

impl Backlight {
    fn percent(&self) -> u8 {
        let percent = (u64::from(self.now) * 100 + u64::from(self.most) / 2) / u64::from(self.most.max(1));
        percent.min(100) as u8
    }

    fn at(&self, percent: u8) -> u32 {
        let value = u64::from(self.most) * u64::from(percent.min(100)) / 100;
        (value as u32).max(LEAST)
    }
}

/// La pantalla que conviene usar, si hay alguna.
fn read(folder: &Path) -> Option<Backlight> {
    let text = |path: &Path| fs::read_to_string(path).ok().map(|text| text.trim().to_owned());
    let mut found: Vec<(usize, Backlight)> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let kind = text(&path.join("type"))?;
            let order = ["firmware", "platform", "raw"];
            let backlight = Backlight {
                name: entry.file_name().into_string().ok()?,
                now: text(&path.join("brightness"))?.parse().ok()?,
                most: text(&path.join("max_brightness"))?.parse().ok()?,
            };
            let place = order.iter().position(|other| *other == kind);
            (backlight.most > 0).then_some((place.unwrap_or(order.len()), backlight))
        })
        .collect();
    found.sort_by(|(a, first), (b, second)| (a, &first.name).cmp(&(b, &second.name)));
    found.into_iter().next().map(|(_, backlight)| backlight)
}

pub async fn run(connection: Connection, requests: Receiver<Request>, updates: Updates) {
    let folder = Path::new(FOLDER);
    let mut last = None;
    let mut request = Request::Refresh;
    loop {
        let backlight = read(folder);
        let target = match (request, &backlight) {
            (Request::Set(percent), Some(_)) => Some(percent),
            (Request::Step(step), Some(backlight)) => {
                Some(backlight.percent().saturating_add_signed(step).min(100))
            }
            _ => None,
        };
        let mut now = backlight.as_ref().map(Backlight::percent);
        if let (Some(backlight), Some(percent)) = (&backlight, target) {
            match set(&connection, backlight, percent).await {
                Ok(()) => now = Some(percent),
                Err(error) => warn!(%error, "no se pudo cambiar el brillo"),
            }
        }
        if now != last {
            if updates.send(Update::Brightness(now)).is_err() {
                return;
            }
            last = now;
        }
        request = match requests.recv().await {
            Ok(request) => request,
            Err(_) => return,
        };
        // Al arrastrar llegan muchos: vale el último.
        while let Ok(newer) = requests.try_recv() {
            request = newer;
        }
    }
}

async fn set(connection: &Connection, backlight: &Backlight, percent: u8) -> zbus::Result<()> {
    let session = (
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    );
    let value = ("backlight", backlight.name.as_str(), backlight.at(percent));
    call(connection, session, "SetBrightness", &value).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_screen_is_used() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        for (name, kind, now, most) in [
            ("acpi_video0", "firmware", "3", "0"),
            ("intel_backlight", "raw", "400", "1000"),
            ("asus", "platform", "7\n", "9\n"),
            ("roto", "firmware", "x", "9"),
        ] {
            let folder = dir.path().join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("type"), kind).unwrap();
            fs::write(folder.join("brightness"), now).unwrap();
            fs::write(folder.join("max_brightness"), most).unwrap();
        }
        let found = read(dir.path()).unwrap();
        assert_eq!((found.name.as_str(), found.percent()), ("asus", 78));
        assert_eq!((found.at(0), found.at(50), found.at(200)), (1, 4, 9));
    }
}
