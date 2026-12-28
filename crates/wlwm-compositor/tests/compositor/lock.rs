//! La pantalla bloqueada: nadie más que el bloqueador ve ni recibe nada.

use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_output::WlOutput};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self as surface, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self as lock, ExtSessionLockV1},
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;

use crate::{
    common::{BTN_LEFT, Events, Server, TestClient},
    shell::panel,
};

const ALT: u32 = 56;
const F4: u32 = 62;
const KEY_A: u32 = 30;
/// No hay bloqueador instalado: el que reemplaza al caído lo abre la prueba.
const CONFIG: &str = "[lock]\ncommand = [\"true\"]\n";

#[derive(Default)]
pub struct LockEvents {
    locked: bool,
    finished: bool,
    size: (u32, u32),
}

fn request(client: &mut TestClient) -> ExtSessionLockV1 {
    let manager: ExtSessionLockManagerV1 = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    manager.lock(&client.handle, ())
}

/// Bloquea y dibuja en el primer monitor.
pub fn lock(client: &mut TestClient) -> ExtSessionLockV1 {
    let lock = request(client);
    client.wait(|events| events.lock.locked);
    let output: WlOutput = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let surface = client.compositor.create_surface(&client.handle, ());
    lock.get_lock_surface(&surface, &output, &client.handle, ());
    client.wait(|events| events.lock.size != (0, 0));
    let (width, height) = client.events.lock.size;
    let buffer = client.buffer(width as i32, height as i32);
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    client.wait(|events| events.has_keyboard);
    lock
}

fn type_a(server: &Server) {
    server.key(KEY_A, true);
    server.key(KEY_A, false);
}

#[test]
fn only_the_locker_gets_input() {
    let server = Server::start_with(CONFIG, &[(1280, 800)]);
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    let mut locker = TestClient::new(&server);
    let lock = lock(&mut locker);
    assert_eq!(locker.events.lock.size, (1280, 800));
    client.wait(|events| !events.has_keyboard);

    // Un panel que exige el teclado y una ventana nueva tampoco lo consiguen.
    let mut start = TestClient::new(&server);
    panel(&mut start, 100, KeyboardInteractivity::Exclusive);
    start.open_window(true, 300, 200);
    let content = server.windows()[0];
    server.click(BTN_LEFT, (content.loc.x + 5, content.loc.y + 5));
    server.shortcut(&[ALT, F4]);
    type_a(&server);
    client.sync();
    start.sync();
    locker.wait(|events| events.keys.contains(&(KEY_A, false)));
    assert!(locker.events.press_serial != 0);
    for other in [&client, &start] {
        assert!(!other.events.has_keyboard && !other.events.close_requested);
        assert!(other.events.keys.is_empty() && other.events.press_serial == 0);
    }

    lock.unlock_and_destroy();
    locker.sync();
    assert!(!server.run(|state| state.is_locked()));
    start.wait(|events| events.has_keyboard);
}

#[test]
fn it_stays_locked_if_the_locker_dies() {
    let server = Server::start_with(CONFIG, &[(1280, 800)]);
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    let mut locker = TestClient::new(&server);
    lock(&mut locker);
    drop(locker);
    client.sync();
    type_a(&server);
    client.sync();
    assert!(server.run(|state| state.is_locked()));
    assert!(client.events.keys.is_empty() && !client.events.has_keyboard);

    // Otro toma su lugar, y con ese sí se puede salir.
    let mut second = TestClient::new(&server);
    let second_lock = lock(&mut second);
    second_lock.unlock_and_destroy();
    second.sync();
    client.wait(|events| events.has_keyboard);
}

#[test]
fn a_second_locker_is_turned_away() {
    let server = Server::start_with(CONFIG, &[(1280, 800), (800, 600)]);
    let mut locker = TestClient::new(&server);
    lock(&mut locker);
    let mut late = TestClient::new(&server);
    request(&mut late);
    late.wait(|events| events.lock.finished);
    assert!(!late.events.lock.locked);
    // Irse no abre nada.
    drop(late);
    locker.sync();
    assert!(server.run(|state| state.is_locked()));
}

#[test]
fn a_locker_that_dies_before_the_confirmation_does_not_open_it() {
    let server = Server::start_with(CONFIG, &[(1280, 800)]);
    let mut locker = TestClient::new(&server);
    request(&mut locker);
    locker.sync();
    drop(locker);
    let mut client = TestClient::new(&server);
    client.sync();
    assert!(server.run(|state| state.is_locked()));
}

impl Dispatch<ExtSessionLockV1, ()> for Events {
    fn event(
        state: &mut Self,
        _: &ExtSessionLockV1,
        event: lock::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            lock::Event::Locked => state.lock.locked = true,
            lock::Event::Finished => state.lock.finished = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, ()> for Events {
    fn event(
        state: &mut Self,
        object: &ExtSessionLockSurfaceV1,
        event: surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let surface::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            object.ack_configure(serial);
            state.lock.size = (width, height);
        }
    }
}

delegate_noop!(Events: ExtSessionLockManagerV1);
delegate_noop!(Events: ignore WlOutput);
