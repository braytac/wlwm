//! `org.freedesktop.ScreenSaver`: por acá piden SMPlayer, VLC y los navegadores que la pantalla no se
//! apague mientras reproducen. `ext-idle-inhibit` solo cubre a los programas de Wayland que lo usan.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use futures_util::StreamExt;
use tracing::{info, warn};
use zbus::{
    Connection, fdo, interface,
    message::Header,
    names::{BusName, UniqueName},
};

use super::{Update, Updates};

const NAME: &str = "org.freedesktop.ScreenSaver";
/// SMPlayer y VLC usan la primera ruta; la norma y los navegadores, la segunda.
const PATHS: [&str; 2] = ["/ScreenSaver", "/org/freedesktop/ScreenSaver"];

/// Pedidos vigentes: el número que se devolvió y quién lo hizo.
#[derive(Default)]
struct Held {
    next: u32,
    owners: HashMap<u32, String>,
}

#[derive(Clone)]
struct ScreenSaver {
    held: Arc<Mutex<Held>>,
    updates: Updates,
}

impl ScreenSaver {
    /// Cambia los pedidos y avisa si con eso empieza o termina de haber alguno.
    fn change<T>(&self, change: impl FnOnce(&mut Held) -> T) -> T {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let before = !held.owners.is_empty();
        let result = change(&mut held);
        let after = !held.owners.is_empty();
        if before != after {
            let _ = self.updates.send(Update::Inhibited(after));
        }
        result
    }

    /// Un programa que se cierra o se cuelga no deja la pantalla prendida para siempre.
    fn forget(&self, owner: &str) {
        self.change(|held| held.owners.retain(|_, other| other != owner));
    }
}

#[interface(name = "org.freedesktop.ScreenSaver")]
impl ScreenSaver {
    async fn inhibit(
        &self,
        application: &str,
        reason: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> fdo::Result<u32> {
        let sender = header.sender().map(UniqueName::to_string).unwrap_or_default();
        info!(
            application,
            reason, "un programa pide que la pantalla no se apague"
        );
        let cookie = self.change(|held| {
            held.next = held.next.wrapping_add(1).max(1);
            held.owners.insert(held.next, sender.clone());
            held.next
        });
        // Puede haberse ido antes de quedar anotado, y entonces su aviso ya pasó.
        if let Ok(name) = BusName::try_from(sender.as_str())
            && !fdo::DBusProxy::new(connection)
                .await?
                .name_has_owner(name)
                .await?
        {
            self.forget(&sender);
        }
        Ok(cookie)
    }

    fn un_inhibit(&self, cookie: u32) {
        self.change(|held| held.owners.remove(&cookie));
    }
}

pub async fn run(connection: Connection, updates: Updates) {
    let service = ScreenSaver {
        held: Arc::default(),
        updates,
    };
    let serving = async {
        // Antes de tener el nombre, para no perder ninguna salida.
        let bus = fdo::DBusProxy::new(&connection).await?;
        let gone = bus.receive_name_owner_changed_with_args(&[(2, "")]).await?;
        for path in PATHS {
            connection.object_server().at(path, service.clone()).await?;
        }
        connection.request_name(NAME).await?;
        zbus::Result::Ok(gone)
    };
    let mut gone = match serving.await {
        Ok(gone) => gone,
        Err(error) => return warn!(%error, "los videos no van a evitar que se apague la pantalla"),
    };
    while let Some(signal) = gone.next().await {
        if let Ok(args) = signal.args() {
            service.forget(args.name().as_str());
        }
    }
}
