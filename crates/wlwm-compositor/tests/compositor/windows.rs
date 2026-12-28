//! Manejo de ventanas, sin pantalla: abrir, mover, redimensionar, enfocar y cerrar.

use smithay::utils::{Logical, Point};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use wlwm_compositor::geometry::{Layout, Rect};

use crate::common::{BTN_LEFT, BTN_RIGHT, Server, TestClient};

/// Alto de la barra de título.
const TITLEBAR: i32 = 34;

const KEY_LEFTALT: u32 = 56;
const KEY_F4: u32 = 62;
const KEY_A: u32 = 30;

fn moved(rect: Rect, dx: i32, dy: i32) -> Point<i32, Logical> {
    (rect.loc.x + dx, rect.loc.y + dy).into()
}

#[test]
fn opens_moves_and_closes() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);

    let before = server.windows()[0];
    assert_eq!((before.size.w, before.size.h), (400, 300));
    assert!(
        before.loc.y >= TITLEBAR,
        "la barra de título quedó fuera: {before:?}"
    );
    client.wait(|events| events.active && events.has_keyboard);

    let title = (before.loc.x + 50, before.loc.y - 15);
    server.drag(title, (title.0 + 120, title.1 + 60));
    let after = server.windows()[0];
    assert_eq!(after.loc, moved(before, 120, 60));
    assert_eq!(after.size, before.size);

    // El botón de cerrar avisa al soltarse encima, y es el cliente el que cierra.
    server.motion(after.loc.x + after.size.w - 20, after.loc.y - 15);
    server.button(true);
    client.sync();
    assert!(!client.events.close_requested);
    server.button(false);
    client.wait(|events| events.close_requested);
    window.toplevel.destroy();
    window.xdg_surface.destroy();
    window.surface.destroy();
    client.sync();
    assert!(server.windows().is_empty());
}

#[test]
fn leaving_the_close_button_cancels() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    let rect = server.windows()[0];
    server.motion(rect.loc.x + rect.size.w - 20, rect.loc.y - 15);
    server.button(true);
    server.motion(rect.loc.x + 50, rect.loc.y - 15);
    server.button(false);
    client.sync();
    assert!(!client.events.close_requested);
    assert_eq!(server.windows()[0], rect);
}

#[test]
fn resizes_from_all_edges() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    let start = server.windows()[0];
    server.drag(
        (start.loc.x + 50, start.loc.y - 15),
        (start.loc.x + 250, start.loc.y + 150),
    );

    // Dirección de cada borde: hacia dónde agranda la ventana.
    for (dx, dy) in [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
        (1, 1),
    ] {
        let before = server.windows()[0];
        let (left, top) = (before.loc.x, before.loc.y - TITLEBAR);
        let (right, bottom) = (left + before.size.w, before.loc.y + before.size.h);
        let x = [left - 3, (left + right) / 2, right + 3][(dx + 1) as usize];
        let y = [top - 3, (before.loc.y + bottom) / 2, bottom + 3][(dy + 1) as usize];
        server.drag((x, y), (x + dx * 20, y + dy * 10));

        let expected = (before.size.w + dx.abs() * 20, before.size.h + dy.abs() * 10);
        client.wait(|events| events.size == expected);
        client.draw(&window, expected.0, expected.1);
        let after = server.windows()[0];
        assert_eq!((after.size.w, after.size.h), expected, "borde {dx},{dy}");
        // Solo los bordes izquierdo y superior corren la ventana.
        let expected = moved(before, dx.min(0) * 20, dy.min(0) * 10);
        assert_eq!(after.loc, expected, "borde {dx},{dy}");
    }

    // Terminado el arrastre, un cambio de tamaño propio del cliente no mueve la ventana.
    let before = server.windows()[0];
    client.draw(&window, 200, 150);
    assert_eq!(server.windows()[0].loc, before.loc);
}

#[test]
fn respects_the_minimum_size() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.create_window(true);
    window.toplevel.set_min_size(300, 200);
    window.surface.commit();
    client.wait(|events| events.configures > 0);
    client.draw(&window, 400, 300);
    let rect = server.windows()[0];
    let corner = (rect.loc.x + 402, rect.loc.y + 302);
    server.drag(corner, (corner.0 - 390, corner.1 - 290));
    client.wait(|events| events.size == (300, 200));
}

#[test]
fn click_focuses_and_raises() {
    let server = Server::start();
    let mut first = TestClient::new(&server);
    first.open_window(true, 400, 300);
    let mut second = TestClient::new(&server);
    let window = second.open_window(true, 500, 350);
    second.wait(|events| events.active && events.has_keyboard);
    first.wait(|events| !events.active && !events.has_keyboard);

    // La esquina superior izquierda de la primera no la tapa la cascada.
    let rect = server.windows()[0];
    server.motion(rect.loc.x + 5, rect.loc.y + 5);
    server.button(true);
    server.button(false);
    first.wait(|events| events.active && events.has_keyboard);
    second.wait(|events| !events.active && !events.has_keyboard);
    assert_eq!(server.windows()[1], rect, "no quedó al frente");

    // Al cerrarse la enfocada, el foco pasa a la que sigue.
    drop(first);
    server.wait_windows(|windows| windows.len() == 1);
    second.wait(|events| events.active && events.has_keyboard);
    drop(window);
}

#[test]
fn alt_f4_closes_and_other_keys_reach_the_client() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    server.key(KEY_A, true);
    server.key(KEY_A, false);
    server.key(KEY_LEFTALT, true);
    server.key(KEY_F4, true);
    server.key(KEY_F4, false);
    server.key(KEY_LEFTALT, false);
    client.wait(|events| events.close_requested && events.keys.len() == 4);
    let keys = [
        (KEY_A, true),
        (KEY_A, false),
        (KEY_LEFTALT, true),
        (KEY_LEFTALT, false),
    ];
    assert_eq!(client.events.keys, keys, "F4 no debía llegar");
}

#[test]
fn window_without_server_frame_moves_itself() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(false, 400, 300);
    let rect = server.windows()[0];

    // Sin marco, arriba del contenido no hay nada que agarrar.
    server.drag(
        (rect.loc.x + 50, rect.loc.y - 15),
        (rect.loc.x + 90, rect.loc.y + 25),
    );
    assert_eq!(server.windows()[0], rect);

    let grab = (rect.loc.x + 50, rect.loc.y + 10);
    server.motion(grab.0, grab.1);
    server.button(true);
    client.wait(|events| events.press_serial != 0);
    window.toplevel._move(&client.seat, client.events.press_serial);
    client.sync();
    server.motion(grab.0 + 70, grab.1 + 40);
    server.button(false);
    assert_eq!(server.windows()[0].loc, moved(rect, 70, 40));
}

#[test]
fn hidden_window_comes_back() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    window.surface.attach(None, 0, 0);
    window.surface.commit();
    client.sync();
    assert!(server.windows().is_empty());
    let before = client.events.configures;
    window.surface.commit();
    client.wait(|events| events.configures > before);
    client.draw(&window, 400, 300);
    assert_eq!(server.windows().len(), 1);
}

/// Abre una ventana de `app_id`, la tapa con otra y le hace pedir el foco sin un permiso válido.
/// Devuelve si lo consiguió.
fn raises_itself(app_id: &str) -> bool {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.create_window(true);
    window.toplevel.set_app_id(app_id.into());
    window.surface.commit();
    client.wait(|events| events.configures > 0);
    client.draw(&window, 400, 300);
    client.wait(|events| events.active);
    let mut other = TestClient::new(&server);
    other.open_window(true, 400, 300);
    client.wait(|events| !events.active);

    let activation: XdgActivationV1 = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let token = activation.get_activation_token(&client.handle, ());
    token.set_surface(&window.surface);
    token.commit();
    client.wait(|events| events.token.is_some());
    activation.activate(client.events.token.take().unwrap(), &window.surface);
    client.sync();
    client.sync();
    client.events.active
}

#[test]
fn only_the_file_manager_raises_itself() {
    assert!(raises_itself("pcmanfm"));
    assert!(!raises_itself("otro"));
}

/// Arrastra con `button` y Alt apretado. Alt se suelta antes que el botón.
fn alt_drag(server: &Server, button: u32, from: (i32, i32), to: (i32, i32)) {
    server.key(KEY_LEFTALT, true);
    server.motion(from.0, from.1);
    server.press(button, true);
    server.motion((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    server.key(KEY_LEFTALT, false);
    server.motion(to.0, to.1);
    server.press(button, false);
}

#[test]
fn alt_and_left_button_move_from_the_content() {
    for framed in [true, false] {
        let server = Server::start();
        let mut client = TestClient::new(&server);
        client.open_window(framed, 400, 300);
        let before = server.windows()[0];
        let grab = (before.loc.x + 200, before.loc.y + 150);
        alt_drag(&server, BTN_LEFT, grab, (grab.0 + 120, grab.1 + 60));
        let after = server.windows()[0];
        assert_eq!((after.loc, after.size), (moved(before, 120, 60), before.size));
        client.sync();
        assert_eq!(client.events.press_serial, 0, "el clic no debía llegar");

        // Sin Alt, el clic sigue siendo del programa.
        server.click(BTN_LEFT, (after.loc.x + 200, after.loc.y + 150));
        client.wait(|events| events.press_serial != 0);
        assert_eq!(server.windows()[0], after);
    }
}

#[test]
fn alt_and_right_button_resize_from_the_nearest_corner() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    let start = server.windows()[0];
    alt_drag(
        &server,
        BTN_LEFT,
        (start.loc.x + 50, start.loc.y + 50),
        (start.loc.x + 250, start.loc.y + 200),
    );
    for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let before = server.windows()[0];
        let from = (
            before.loc.x + before.size.w / 2 + dx * 50,
            before.loc.y + before.size.h / 2 + dy * 50,
        );
        alt_drag(&server, BTN_RIGHT, from, (from.0 + dx * 20, from.1 + dy * 10));
        let expected = (before.size.w + 20, before.size.h + 10);
        client.wait(|events| events.size == expected);
        client.draw(&window, expected.0, expected.1);
        let after = server.windows()[0];
        assert_eq!((after.size.w, after.size.h), expected, "esquina {dx},{dy}");
        assert_eq!(after.loc, moved(before, dx.min(0) * 20, dy.min(0) * 10));
    }
    client.sync();
    assert_eq!(client.events.press_serial, 0, "el clic no debía llegar");
}

#[test]
fn alt_drag_on_maximized_and_fullscreen_windows() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);

    window.toplevel.set_fullscreen(None);
    client.sync();
    client.follow_size(&window);
    let before = server.all()[0].clone();
    alt_drag(&server, BTN_LEFT, (600, 600), (700, 650));
    assert_eq!(server.all()[0], before);
    client.wait(|events| events.press_serial != 0);
    window.toplevel.unset_fullscreen();
    client.sync();
    client.follow_size(&window);

    window.toplevel.set_maximized();
    client.sync();
    client.follow_size(&window);
    client.events.press_serial = 0;
    let before = server.all()[0].clone();
    alt_drag(&server, BTN_RIGHT, (600, 600), (700, 650));
    assert_eq!(server.all()[0], before);

    alt_drag(&server, BTN_LEFT, (600, 600), (700, 650));
    client.follow_size(&window);
    let after = server.all()[0].clone();
    assert_eq!(after.layout, Layout::Floating);
    assert_eq!((after.content.size.w, after.content.size.h), (400, 300));
    assert!(
        after.content.contains((700, 650)),
        "quedó lejos del puntero: {after:?}"
    );
    client.sync();
    assert_eq!(client.events.press_serial, 0, "el clic no debía llegar");
}

#[test]
fn alt_right_button_leaves_a_fixed_size_window_alone() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.create_window(true);
    window.toplevel.set_min_size(400, 300);
    window.toplevel.set_max_size(400, 300);
    window.surface.commit();
    client.wait(|events| events.configures > 0);
    client.draw(&window, 400, 300);
    let before = server.windows()[0];
    let from = (before.loc.x + 300, before.loc.y + 200);
    alt_drag(&server, BTN_RIGHT, from, (from.0 + 50, from.1 + 50));
    client.sync();
    assert_eq!(client.events.press_serial, 0, "el clic no debía llegar");
    assert_eq!(server.windows()[0], before);
    alt_drag(&server, BTN_LEFT, from, (from.0 + 50, from.1 + 50));
    assert_eq!(server.windows()[0].loc, moved(before, 50, 50));
}
