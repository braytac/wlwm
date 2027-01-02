//! Íconos de sistema y notificaciones, contra un bus de verdad. Hace falta `dbus-daemon`.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    time::Duration,
};

use futures_util::StreamExt;
use smithay_client_toolkit::reexports::calloop::channel::{self, Channel};
use wlwm_system::sleep;
use zbus::{Proxy, Variant, connection::Builder, interface, object_server::SignalEmitter};

use super::*;

/// Un bus propio, que termina con la prueba.
struct Daemon {
    process: Child,
    address: String,
}

impl Daemon {
    fn start() -> Self {
        let mut process = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("las pruebas necesitan dbus-daemon");
        let mut address = String::new();
        let output = process.stdout.take().unwrap();
        BufReader::new(output).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        Self { process, address }
    }

    async fn connect(&self) -> Connection {
        Builder::address(self.address.as_str()).build().await.unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Espera el próximo cambio para el que `pick` da algo.
async fn next<T>(updates: &Channel<Update>, mut pick: impl FnMut(Update) -> Option<T>) -> T {
    for _ in 0..500 {
        while let Ok(update) = updates.try_recv() {
            if let Some(found) = pick(update) {
                return found;
            }
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("no llegó el aviso");
}

/// Programa con un ícono y nada más.
struct Program {
    icon: &'static str,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl Program {
    #[zbus(property)]
    fn id(&self) -> &str {
        "correo"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Correo"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        self.icon
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.icon = "tocado";
    }

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

fn icon(update: Update) -> Option<Option<(String, String)>> {
    let Update::Tray(items) = update else {
        return None;
    };
    Some(items.into_iter().next().map(|item| match item.icon {
        tray::Icon::Name { name, .. } => (item.key, name),
        icon => panic!("{icon:?}"),
    }))
}

#[test]
fn icons_come_and_go_with_their_program() {
    zbus::block_on(async {
        const PATH: &str = "/StatusNotifierItem";
        let daemon = Daemon::start();
        let (sender, updates) = channel::channel();
        let (requests, receiver) = mpmc::unbounded();
        let host = daemon.connect().await;
        let _host = zruntime::spawn(tray::run(host, receiver, sender));

        let program = daemon.connect().await;
        let server = program.object_server();
        server.at(PATH, Program { icon: "sobre" }).await.unwrap();
        let watcher = "org.kde.StatusNotifierWatcher";
        let watcher = (watcher, "/StatusNotifierWatcher", watcher);
        // El anfitrión puede no haber arrancado todavía.
        let name = program.unique_name().unwrap().to_string();
        let method = "RegisterStatusNotifierItem";
        while call::<()>(&program, watcher, method, &(name.as_str(),))
            .await
            .is_err()
        {
            sleep(Duration::from_millis(10)).await;
        }
        let (key, name) = next(&updates, |update| icon(update)?).await;
        assert_eq!(name, "sobre");

        let click = tray::Request::Click {
            key,
            main: true,
            at: (10, 20),
            token: None,
        };
        requests.try_send(click).unwrap();
        let program_side = server.interface::<_, Program>(PATH).await.unwrap();
        while program_side.get().await.icon != "tocado" {
            sleep(Duration::from_millis(10)).await;
        }
        Program::new_icon(program_side.signal_emitter()).await.unwrap();
        let changed = |update| icon(update)?.filter(|(_, name)| name == "tocado");
        next(&updates, changed).await;

        // Se corta sin despedirse.
        drop(program_side);
        program.close().await.unwrap();
        next(&updates, |update| icon(update)?.is_none().then_some(())).await;
    });
}

#[test]
fn notifications_are_replaced_and_answered() {
    zbus::block_on(async {
        const NAME: &str = "org.freedesktop.Notifications";
        const PATH: &str = "/org/freedesktop/Notifications";
        let daemon = Daemon::start();
        let (sender, updates) = channel::channel();
        let (requests, receiver) = mpmc::unbounded();
        let server = daemon.connect().await;
        let _server = zruntime::spawn(notify::run(server, receiver, sender));

        let program = daemon.connect().await;
        let send = async |replaces: u32, title: &str| {
            let hints = HashMap::from([("urgency", Variant::from(2_u8))]);
            let actions = ["default", "Abrir", "borrar", "Borrar"];
            let body = (
                "Correo",
                replaces,
                "",
                title,
                "<b>Hola</b>",
                &actions[..],
                hints,
                -1_i32,
            );
            call::<u32>(&program, (NAME, PATH, NAME), "Notify", &body).await
        };
        let first = loop {
            match send(0, "Uno").await {
                Ok(id) => break id,
                Err(_) => sleep(Duration::from_millis(10)).await,
            }
        };
        let shown = |update| match update {
            Update::Notify(notify::Event::Show(notice)) => Some(notice),
            _ => None,
        };
        let notice = next(&updates, shown).await;
        assert_eq!((notice.id, notice.title.as_str()), (first, "Uno"));
        assert_eq!(notice.body, "Hola");
        assert_eq!(notice.urgency, notify::Urgency::Critical);
        assert!(notice.clickable);
        assert_eq!(notice.actions, [("borrar".to_owned(), "Borrar".to_owned())]);

        assert_eq!(send(first, "Dos").await.unwrap(), first);
        assert_eq!(next(&updates, shown).await.title, "Dos");
        assert_ne!(send(0, "Tres").await.unwrap(), first);
        next(&updates, shown).await;

        // El programa se entera del botón antes que del cierre.
        let proxy = Proxy::new(&program, NAME, PATH, NAME).await.unwrap();
        let mut signals = proxy.receive_all_signals().await.unwrap();
        let action = notify::Request::Action {
            id: first,
            key: "borrar".into(),
            token: Some("permiso".into()),
        };
        requests.try_send(action).unwrap();
        let closed = notify::Request::Closed(vec![first], notify::Reason::Dismissed);
        requests.try_send(closed).unwrap();
        for expected in ["ActivationToken", "ActionInvoked", "NotificationClosed"] {
            let signal = signals.next().await.unwrap();
            assert_eq!(signal.header().member().unwrap().as_str(), expected);
        }

        let close = (first,);
        call::<()>(&program, (NAME, PATH, NAME), "CloseNotification", &close)
            .await
            .unwrap();
        let closed = |update| match update {
            Update::Notify(notify::Event::Close(id)) => Some(id),
            _ => None,
        };
        assert_eq!(next(&updates, closed).await, first);
    });
}

fn inhibited(update: Update) -> Option<bool> {
    match update {
        Update::Inhibited(inhibited) => Some(inhibited),
        _ => None,
    }
}

#[test]
fn a_player_keeps_the_screen_on_until_it_lets_go_or_leaves() {
    zbus::block_on(async {
        let daemon = Daemon::start();
        let (sender, updates) = channel::channel();
        zruntime::spawn(screensaver::run(daemon.connect().await, sender)).detach();
        let player = daemon.connect().await;
        let proxy = |path| {
            Proxy::new(
                &player,
                "org.freedesktop.ScreenSaver",
                path,
                "org.freedesktop.ScreenSaver",
            )
        };
        let bus = zbus::fdo::DBusProxy::new(&player).await.unwrap();
        let name = "org.freedesktop.ScreenSaver".try_into().unwrap();
        for _ in 0..500 {
            if bus
                .name_has_owner(zbus::names::BusName::clone(&name))
                .await
                .unwrap()
            {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let first = proxy("/ScreenSaver").await.unwrap();
        let second = proxy("/org/freedesktop/ScreenSaver").await.unwrap();
        let cookie: u32 = first.call("Inhibit", &("smplayer", "video")).await.unwrap();
        assert!(next(&updates, inhibited).await);
        let other: u32 = second.call("Inhibit", &("vlc", "video")).await.unwrap();
        assert_ne!(cookie, other);
        let () = first.call("UnInhibit", &(cookie,)).await.unwrap();
        let () = second.call("UnInhibit", &(other,)).await.unwrap();
        assert!(!next(&updates, inhibited).await);
        let _: u32 = first.call("Inhibit", &("smplayer", "video")).await.unwrap();
        assert!(next(&updates, inhibited).await);
        drop((first, second, bus));
        player.close().await.unwrap();
        assert!(!next(&updates, inhibited).await);
    });
}
