//! Ningún cliente puede tirar el compositor ni afectar a los demás.

use std::io::Write;

use crate::common::{Server, TestClient};
use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;

/// El compositor sigue atendiendo a un cliente correcto.
fn assert_works(server: &Server) {
    let before = server.windows().len();
    let mut client = TestClient::new(server);
    client.open_window(true, 200, 100);
    assert_eq!(server.windows().len(), before + 1);
    drop(client);
    server.wait_windows(|windows| windows.len() == before);
}

#[test]
fn garbage_on_the_socket() {
    let server = Server::start();
    for bytes in [&[0xff; 4096][..], &[0; 4096], &[1, 0, 0, 0, 1, 0, 0, 0], b"x"] {
        let mut stream = server.connect();
        // El servidor puede cortar antes de que termine la escritura.
        let _ = stream.write_all(bytes);
        assert_works(&server);
    }
}

#[test]
fn content_before_configure() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.create_window(true);
    let buffer = client.buffer(100, 100);
    window.surface.attach(Some(&buffer), 0, 0);
    window.surface.commit();
    assert!(!client.try_sync(), "debía ser un error de protocolo");
    assert_works(&server);
}

#[test]
fn unknown_configure_serial() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 100, 100);
    window.xdg_surface.ack_configure(0xdead_beef);
    window.surface.commit();
    client.try_sync();
    assert_works(&server);
}

#[test]
fn absurd_sizes() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 100, 100);
    window.toplevel.set_min_size(i32::MAX, i32::MAX);
    window.toplevel.set_max_size(i32::MAX, i32::MAX);
    window
        .xdg_surface
        .set_window_geometry(-1000, -1000, i32::MAX, i32::MAX);
    window.surface.commit();
    if client.try_sync() {
        let rect = server.windows()[0];
        let corner = (rect.loc.x + rect.size.w + 2, rect.loc.y + rect.size.h + 2);
        server.drag(corner, (corner.0 + 50, corner.1 + 50));
        client.try_sync();
    }
    assert_works(&server);
}

#[test]
fn negative_sizes() {
    let server = Server::start();
    for request in 0..3 {
        let mut client = TestClient::new(&server);
        let window = client.open_window(true, 100, 100);
        match request {
            0 => window.toplevel.set_min_size(-5, i32::MIN),
            1 => window.toplevel.set_max_size(i32::MIN, -5),
            _ => window.xdg_surface.set_window_geometry(0, 0, -1, i32::MIN),
        }
        window.surface.commit();
        client.try_sync();
        assert_works(&server);
    }
}

#[test]
fn requests_with_stale_serials() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 100, 100);
    let rect = server.windows()[0];
    window.toplevel._move(&client.seat, 12345);
    window
        .toplevel
        .resize(&client.seat, 12345, ResizeEdge::BottomRight);
    client.sync();
    server.motion(rect.loc.x + 300, rect.loc.y + 300);
    assert_eq!(server.windows()[0], rect);
    assert_works(&server);
}

#[test]
fn popups_out_of_order() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 100, 100);
    let handle = client.handle.clone();
    let positioner = client.wm_base.create_positioner(&handle, ());
    positioner.set_size(50, 50);
    positioner.set_anchor_rect(0, 0, 10, 10);

    // Menú cuya madre se destruye antes que él, con captura de entrada inválida.
    let surface = client.compositor.create_surface(&handle, ());
    let xdg_surface = client.wm_base.get_xdg_surface(&surface, &handle, ());
    let popup = xdg_surface.get_popup(Some(&window.xdg_surface), &positioner, &handle, ());
    popup.grab(&client.seat, 999);
    surface.commit();
    window.toplevel.destroy();
    window.xdg_surface.destroy();
    window.surface.destroy();
    client.try_sync();
    assert_works(&server);
}

#[test]
fn popups_at_absurd_positions() {
    let server = Server::start();
    for (position, size) in [
        (i32::MIN, i32::MAX),
        (i32::MAX, i32::MAX),
        (i32::MIN, 1),
        (0, i32::MAX),
    ] {
        let mut client = TestClient::new(&server);
        let window = client.open_window(true, 100, 100);
        let handle = client.handle.clone();
        let positioner = client.wm_base.create_positioner(&handle, ());
        positioner.set_size(size, size);
        positioner.set_anchor_rect(position, position, size, size);
        positioner.set_offset(position, position);
        let surface = client.compositor.create_surface(&handle, ());
        let xdg_surface = client.wm_base.get_xdg_surface(&surface, &handle, ());
        let popup = xdg_surface.get_popup(Some(&window.xdg_surface), &positioner, &handle, ());
        surface.commit();
        client.try_sync();
        popup.reposition(&positioner, 1);
        surface.commit();
        client.try_sync();
        server.motion(640, 400);
        assert_works(&server);
    }
}

#[test]
fn disappears_during_a_drag() {
    let server = Server::start();
    for offset in [(50, -15), (102, 50)] {
        let mut client = TestClient::new(&server);
        client.open_window(true, 100, 100);
        let rect = server.windows()[0];
        server.motion(rect.loc.x + offset.0, rect.loc.y + offset.1);
        server.button(true);
        server.motion(rect.loc.x + offset.0 + 10, rect.loc.y + offset.1);
        drop(client);
        server.wait_windows(|windows| windows.is_empty());
        server.motion(rect.loc.x + offset.0 + 20, rect.loc.y + offset.1);
        server.button(false);
        assert_works(&server);
    }
}

#[test]
fn disconnects_with_the_close_button_pressed() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 100, 100);
    let rect = server.windows()[0];
    server.motion(rect.loc.x + 90, rect.loc.y - 15);
    server.button(true);
    drop(client);
    server.wait_windows(|windows| windows.is_empty());
    server.button(false);
    assert_works(&server);
}
