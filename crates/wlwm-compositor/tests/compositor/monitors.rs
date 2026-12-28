//! Varios monitores.

use wlwm_compositor::geometry::{Layout, Rect, Zone};
use wlwm_config::Config;

use crate::common::{Server, TestClient};

const SUPER: u32 = 125;
const SHIFT: u32 = 42;
const UP: u32 = 103;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new((x, y).into(), (w, h).into())
}

fn remove_output(server: &Server, index: usize) {
    server.run(move |state| {
        let output = state.outputs().nth(index).cloned().unwrap();
        state.remove_output(&output);
    });
}

fn outputs(server: &Server) -> Vec<Rect> {
    server.run(|state| state.outputs().map(|output| state.output_rect(output)).collect())
}

#[test]
fn placement_and_scale_come_from_the_configuration() {
    let config = "[[outputs]]\nname = \"test-1\"\nscale = 1.5\nposition = [1280, 100]\n";
    let server = Server::start_with(config, &[(1280, 800), (1920, 1080), (800, 600)]);
    let expected = [
        rect(0, 0, 1280, 800),
        rect(1280, 100, 1280, 720),
        rect(2560, 0, 800, 600),
    ];
    assert_eq!(outputs(&server), expected);

    // Recargar la configuración los reubica sin perder ventanas.
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    server.run(|state| state.apply_config(Config::default()));
    assert_eq!(outputs(&server)[1], rect(1280, 0, 1920, 1080));
    assert_eq!(server.windows().len(), 1);
}

#[test]
fn a_turned_monitor_is_taller_than_wide() {
    let turned = |rotation| format!("[[outputs]]\nname = \"test-0\"\nrotation = {rotation}\n");
    let server = Server::start_with(&turned(90), &[(1280, 800), (1000, 600)]);
    // El que sigue se corre para quedar pegado.
    assert_eq!(outputs(&server), [rect(0, 0, 800, 1280), rect(800, 0, 1000, 600)]);
    let mut client = TestClient::new(&server);
    server.motion(100, 100);
    let window = client.open_window(true, 400, 300);
    server.shortcut(&[SUPER, UP]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 800, 1280));

    let change = |rotation| {
        let config = Config::parse(&turned(rotation)).unwrap();
        server.run(|state| state.apply_config(config));
        outputs(&server)[0]
    };
    assert_eq!(change(180), rect(0, 0, 1280, 800));
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 1280, 800));
    assert_eq!(change(270), rect(0, 0, 800, 1280));
    assert_eq!(change(0), rect(0, 0, 1280, 800));
}

#[test]
fn windows_open_and_snap_on_the_monitor_with_the_pointer() {
    let server = Server::start_with("", &[(1280, 800), (1000, 600)]);
    server.motion(1500, 300);
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    assert!(server.windows()[0].loc.x >= 1280);
    server.shortcut(&[SUPER, RIGHT]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(1780, 0, 500, 600));

    server.shortcut(&[SUPER, SHIFT, LEFT]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(640, 0, 640, 800));

    // Arrastrada hasta el borde que comparten, se acopla de este lado.
    let content = server.windows()[0];
    server.drag((content.loc.x + 50, content.loc.y - 15), (1281, 300));
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.layout, Layout::Snapped(Zone::Left));
    assert_eq!(info.frame, rect(1280, 0, 500, 600));
}

#[test]
fn unplugging_brings_windows_back() {
    let server = Server::start_with("", &[(1280, 800), (1000, 600)]);
    server.motion(1500, 300);
    let mut client = TestClient::new(&server);
    let floating = client.open_window(true, 400, 300);
    let mut other = TestClient::new(&server);
    let maximized = other.open_window(true, 300, 200);
    server.shortcut(&[SUPER, UP]);
    other.follow_size(&maximized);
    assert_eq!(server.all()[0].frame, rect(1280, 0, 1000, 600));

    remove_output(&server, 1);
    other.follow_size(&maximized);
    client.draw(&floating, 400, 300);
    let all = server.all();
    assert_eq!(all[0].frame, rect(0, 0, 1280, 800));
    assert!(all[1].content.loc.x < 1280, "{all:?}");
    assert_eq!(server.windows().len(), 2);
}

#[test]
fn survives_without_monitors() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    server.shortcut(&[SUPER, UP]);
    client.follow_size(&window);
    remove_output(&server, 0);
    server.motion(100, 100);
    server.button(true);
    server.button(false);
    server.shortcut(&[SUPER, LEFT]);
    let mut late = TestClient::new(&server);
    late.open_window(true, 200, 100);
    late.sync();

    server.run(|state| {
        state.add_virtual_output("otro", (1024, 768).into(), smithay::utils::Transform::Normal);
    });
    client.follow_size(&window);
    let area = rect(0, 0, 1024, 768);
    for info in server.all() {
        assert!(info.shown && info.frame.overlaps(area), "{info:?}");
    }
}
