//! Acomodar ventanas: maximizar, acoplar, minimizar, escritorios y menú de sistema.

use std::time::Duration;

use wayland_protocols::xdg::shell::client::xdg_toplevel::State;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;
use wlwm_compositor::geometry::{Layout, Rect, Trim, Zone};
use wlwm_theme::{Mode, Skin};

use crate::common::{BTN_LEFT, BTN_RIGHT, Server, TestClient, TestWindow};

const SUPER: u32 = 125;
const CTRL: u32 = 29;
const ALT: u32 = 56;
const SHIFT: u32 = 42;
const TAB: u32 = 15;
const UP: u32 = 103;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;
const DOWN: u32 = 108;
const KEY_D: u32 = 32;
const KEY_Z: u32 = 44;
const F4: u32 = 62;
const ENTER: u32 = 28;
const ESC: u32 = 1;
const SPACE: u32 = 57;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new((x, y).into(), (w, h).into())
}

fn open(server: &Server) -> (TestClient, TestWindow) {
    let mut client = TestClient::new(server);
    let window = client.open_window(true, 400, 300);
    (client, window)
}

#[test]
fn maximize_button_and_back() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let before = server.all()[0].clone();
    let button = |content: Rect| (content.loc.x + content.size.w - 60, content.loc.y - 15);
    server.click(0x110, button(before.content));
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.layout, Layout::Maximized);
    assert_eq!((info.trim.title, info.trim.border), (34, 0));
    assert_eq!(info.frame, rect(0, 0, 1280, 800));
    assert!(client.events.states.contains(&State::Maximized));

    server.click(0x110, button(info.content));
    client.follow_size(&window);
    assert_eq!(server.all()[0], before);
    assert!(!client.events.states.contains(&State::Maximized));
}

#[test]
fn double_click_on_the_title_maximizes() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let content = server.windows()[0];
    let title = (content.loc.x + 50, content.loc.y - 15);
    server.click(0x110, title);
    assert_eq!(server.all()[0].layout, Layout::Floating);
    server.click(0x110, title);
    client.follow_size(&window);
    assert_eq!(server.all()[0].layout, Layout::Maximized);
}

#[test]
fn dragging_a_maximized_window_restores_it_under_the_pointer() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    server.shortcut(&[SUPER, UP]);
    client.follow_size(&window);
    server.motion(640, 10);
    server.button(true);
    server.motion(640, 12);
    assert_eq!(
        server.all()[0].layout,
        Layout::Maximized,
        "un temblor no la suelta"
    );
    server.motion(660, 200);
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.layout, Layout::Floating);
    assert_eq!((info.content.size.w, info.content.size.h), (400, 300));
    // El puntero estaba a la mitad del ancho y sigue ahí.
    assert_eq!(info.content.loc.x + 200, 660);
    assert!(info.frame.to_f64().contains((660.0, 200.0)), "{info:?}");
    server.button(false);
    assert_eq!(server.all()[0].layout, Layout::Floating);
}

#[test]
fn dragging_to_the_edges_snaps() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let original = server.windows()[0];
    for (to, layout, frame) in [
        ((0, 400), Layout::Snapped(Zone::Left), rect(0, 0, 640, 800)),
        ((1279, 400), Layout::Snapped(Zone::Right), rect(640, 0, 640, 800)),
        ((0, 5), Layout::Snapped(Zone::TopLeft), rect(0, 0, 640, 400)),
        (
            (1279, 795),
            Layout::Snapped(Zone::BottomRight),
            rect(640, 400, 640, 400),
        ),
        ((640, 0), Layout::Maximized, rect(0, 0, 1280, 800)),
    ] {
        let content = server.windows()[0];
        server.drag((content.loc.x + 50, content.loc.y - 15), to);
        client.follow_size(&window);
        let info = server.all()[0].clone();
        assert_eq!((info.layout, info.frame), (layout, frame));
    }
    // Vuelve a donde estaba antes del primer acople.
    server.shortcut(&[SUPER, DOWN]);
    client.follow_size(&window);
    assert_eq!(server.windows()[0], original);
}

#[test]
fn arrows_snap_and_minimize() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    server.shortcut(&[SUPER, LEFT]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 640, 800));
    assert!(client.events.states.contains(&State::TiledLeft));
    assert!(!client.events.states.contains(&State::TiledRight));
    server.shortcut(&[SUPER, UP]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 640, 400));
    server.shortcut(&[SUPER, DOWN]);
    server.shortcut(&[SUPER, DOWN]);
    server.shortcut(&[SUPER, DOWN]);
    let info = server.all()[0].clone();
    assert!(info.minimized && !info.shown && !info.active);
    client.wait(|events| !events.active && !events.has_keyboard);
}

#[test]
fn resizing_a_snapped_window_frees_it() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    server.shortcut(&[SUPER, LEFT]);
    client.follow_size(&window);
    server.drag((642, 400), (742, 400));
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.layout, Layout::Floating);
    assert_eq!(info.frame, rect(0, 0, 740, 800));
}

#[test]
fn client_requests_are_honored() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    // Pide abrirse maximizada: el primer configure ya trae el tamaño.
    let window = client.create_window(true);
    window.toplevel.set_maximized();
    window.surface.commit();
    client.wait(|events| events.configures > 0);
    assert!(client.events.states.contains(&State::Maximized));
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 1280, 800));

    window.toplevel.set_fullscreen(None);
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!((info.layout, info.trim), (Layout::Fullscreen, Trim::NONE));
    assert_eq!(info.content, rect(0, 0, 1280, 800));

    window.toplevel.unset_fullscreen();
    client.follow_size(&window);
    assert_eq!(server.all()[0].layout, Layout::Maximized);

    // Nunca tuvo un tamaño libre: el cliente lo elige.
    window.toplevel.unset_maximized();
    client.sync();
    assert_eq!(client.events.size, (0, 0));
    client.draw(&window, 300, 200);
    assert_eq!(server.all()[0].layout, Layout::Floating);

    // Un pedido que no cambia nada también recibe respuesta.
    let before = client.events.configures;
    window.toplevel.unset_fullscreen();
    client.wait(|events| events.configures > before);

    window.toplevel.set_minimized();
    client.sync();
    assert!(server.all()[0].minimized);
}

#[test]
fn show_desktop_and_back() {
    let server = Server::start();
    let (_first, _window) = open(&server);
    let (mut second, _other) = open(&server);
    let before = server.all();
    server.shortcut(&[SUPER, KEY_D]);
    assert!(server.windows().is_empty());
    assert!(server.all().iter().all(|info| info.minimized));
    second.wait(|events| !events.active);
    server.shortcut(&[SUPER, KEY_D]);
    assert_eq!(server.all(), before);
}

#[test]
fn alt_tab_goes_through_recent_windows() {
    let server = Server::start();
    // Anchos distintos para reconocerlas.
    let mut clients: Vec<_> = (0..3)
        .map(|index| {
            let mut client = TestClient::new(&server);
            let window = client.open_window(true, 300 + index, 200);
            (client, window)
        })
        .collect();
    let widths = || -> Vec<i32> { server.all().iter().map(|info| info.content.size.w).collect() };
    let active = || {
        server
            .all()
            .iter()
            .find(|info| info.active)
            .map(|info| info.content.size.w)
    };
    assert_eq!(widths(), [302, 301, 300]);

    server.shortcut(&[ALT, TAB]);
    assert_eq!(widths(), [301, 302, 300]);

    // Con Alt pulsado solo se elige; recién al soltarlo se activa.
    server.key(ALT, true);
    server.shortcut(&[TAB]);
    server.shortcut(&[TAB]);
    server.shortcut(&[SHIFT, TAB]);
    server.shortcut(&[TAB]);
    assert_eq!(active(), Some(301));
    assert_eq!(widths(), [301, 302, 300]);
    server.key(ALT, false);
    assert_eq!(widths(), [300, 301, 302]);
    clients[0].0.wait(|events| events.active && events.has_keyboard);

    // Pasar por una minimizada no la deja abierta.
    server.shortcut(&[SUPER, DOWN]);
    assert_eq!(active(), Some(301));
    server.key(ALT, true);
    server.shortcut(&[TAB]);
    server.shortcut(&[TAB]);
    server.key(ALT, false);
    let minimized: Vec<_> = server
        .all()
        .into_iter()
        .filter(|info| info.minimized)
        .map(|info| info.content.size.w)
        .collect();
    assert_eq!(minimized, [300]);

    // Escape la deja como estaba.
    let before = server.all();
    server.key(ALT, true);
    server.shortcut(&[TAB]);
    server.shortcut(&[ESC]);
    server.key(ALT, false);
    assert_eq!(server.all(), before);
}

#[test]
fn task_view_is_used_with_the_keyboard() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let _windows = [300, 400].map(|width| client.open_window(true, width, 200));
    let wide_is_active = || {
        let active = server.all().into_iter().find(|info| info.active);
        active.unwrap().content.size.w > 350
    };
    assert!(wide_is_active());

    server.shortcut(&[SUPER, TAB]);
    server.shortcut(&[RIGHT]);
    assert!(wide_is_active());
    server.shortcut(&[ENTER]);
    assert!(!wide_is_active());

    // El mismo atajo la cierra sin cambiar nada.
    server.shortcut(&[SUPER, TAB]);
    server.shortcut(&[SUPER, TAB]);
    server.shortcut(&[RIGHT]);
    server.shortcut(&[ENTER]);
    assert!(!wide_is_active());
}

#[test]
fn virtual_desktops() {
    let server = Server::start();
    let (mut first, _window) = open(&server);
    server.shortcut(&[SUPER, CTRL, KEY_D]);
    assert!(server.windows().is_empty(), "el escritorio nuevo empieza vacío");
    first.wait(|events| !events.has_keyboard);
    let (mut second, _other) = open(&server);
    assert_eq!(server.windows().len(), 1);
    assert_eq!(server.all()[0].desktop, 1);

    server.shortcut(&[SUPER, CTRL, LEFT]);
    first.wait(|events| events.active && events.has_keyboard);
    assert!(server.all()[0].active && server.all()[0].desktop == 0);
    // No hay otro más a la izquierda.
    server.shortcut(&[SUPER, CTRL, LEFT]);
    assert_eq!(server.windows().len(), 1);

    server.shortcut(&[SUPER, CTRL, RIGHT]);
    second.wait(|events| events.active);
    server.shortcut(&[SUPER, CTRL, F4]);
    assert_eq!(server.windows().len(), 2, "sus ventanas pasan al anterior");
    assert!(server.all().iter().all(|info| info.desktop == 0));
    // El único que queda no se puede cerrar.
    server.shortcut(&[SUPER, CTRL, F4]);
    assert_eq!(server.windows().len(), 2);
}

#[test]
fn system_menu() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let content = server.windows()[0];
    let title = (content.loc.x + 50, content.loc.y - 15);
    server.click(BTN_RIGHT, title);
    // Tercera fila: Maximizar.
    server.click(0x110, (title.0 + 60, title.1 + 5 + 24 * 2 + 12));
    client.follow_size(&window);
    assert_eq!(server.all()[0].layout, Layout::Maximized);

    // Con el teclado: la primera fila activa es Restaurar.
    server.shortcut(&[ALT, SPACE]);
    server.shortcut(&[DOWN]);
    server.shortcut(&[ENTER]);
    client.follow_size(&window);
    assert_eq!(server.all()[0].layout, Layout::Floating);
    assert!(
        client
            .events
            .keys
            .iter()
            .all(|(key, _)| *key != DOWN && *key != ENTER)
    );

    // Un clic afuera solo lo cierra: no llega a la ventana.
    server.click(BTN_RIGHT, title);
    let serial = client.events.press_serial;
    server.click(0x110, (content.loc.x + 350, content.loc.y + 280));
    client.sync();
    assert_eq!(client.events.press_serial, serial);
    server.click(0x110, (content.loc.x + 350, content.loc.y + 280));
    client.sync();
    assert_ne!(client.events.press_serial, serial);

    server.click(BTN_RIGHT, title);
    server.shortcut(&[UP]);
    server.shortcut(&[ENTER]);
    client.wait(|events| events.close_requested);
}

#[test]
fn menu_survives_its_window() {
    let server = Server::start();
    let (client, _window) = open(&server);
    let content = server.windows()[0];
    server.click(BTN_RIGHT, (content.loc.x + 50, content.loc.y - 15));
    drop(client);
    server.wait_windows(|windows| windows.is_empty());
    server.click(0x110, (content.loc.x + 80, content.loc.y));
    server.shortcut(&[ENTER]);
    open(&server);
}

#[test]
fn dialogs_follow_their_parent() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let main = client.open_window(true, 600, 400);
    let dialog = client.create_window(true);
    dialog.toplevel.set_parent(Some(&main.toplevel));
    let before = client.events.configures;
    dialog.surface.commit();
    client.wait(|events| events.configures > before);
    client.draw(&dialog, 200, 100);
    let (parent, child) = (server.windows()[0], server.windows()[1]);
    assert_eq!(child.loc, (parent.loc.x + 200, parent.loc.y + 150).into());

    // Enfocar la madre no la pone por encima del diálogo.
    server.click(0x110, (parent.loc.x + 10, parent.loc.y + 10));
    assert_eq!(server.windows()[1], child);

    // Minimizar cualquiera de las dos se lleva a ambas.
    server.shortcut(&[SUPER, DOWN]);
    assert!(server.windows().is_empty());
    server.shortcut(&[ALT, TAB]);
    assert_eq!(server.windows().len(), 2);
}

/// Clic derecho en el título de la ventana con `content`, y clic en «Siempre encima».
fn toggle_on_top(server: &Server, content: Rect) {
    let title = (content.loc.x + 50, content.loc.y - 15);
    server.click(BTN_RIGHT, title);
    // Cuarta fila, después de una separación.
    server.click(BTN_LEFT, (title.0 + 60, title.1 + 5 + 24 * 3 + 9 + 12));
}

#[test]
fn a_window_stays_on_top_until_told_otherwise() {
    let server = Server::start();
    let (_first, _window) = open(&server);
    let pinned = server.windows()[0];
    toggle_on_top(&server, pinned);
    assert!(server.all()[0].on_top);

    // Otra nueva recibe el foco, pero queda detrás.
    let (_second, _other) = open(&server);
    let other = server.all()[0].clone();
    assert!(other.active && !other.on_top);
    assert_eq!(server.windows(), [other.content, pinned]);

    // Tampoco pasa adelante con un clic ni al minimizar y volver.
    let corner = (other.content.loc.x + 390, other.content.loc.y + 290);
    server.click(BTN_LEFT, corner);
    assert_eq!(server.windows(), [other.content, pinned]);
    server.shortcut(&[SUPER, KEY_D]);
    server.shortcut(&[SUPER, KEY_D]);
    assert_eq!(server.windows(), [other.content, pinned]);

    // El mismo lugar del menú la devuelve con las demás.
    toggle_on_top(&server, pinned);
    assert!(server.all().iter().all(|window| !window.on_top));
    server.click(BTN_LEFT, corner);
    assert_eq!(server.windows(), [pinned, other.content]);
}

#[test]
fn dialogs_stay_on_top_with_their_window() {
    let server = Server::start();
    let (mut client, main) = open(&server);
    let content = server.windows()[0];
    toggle_on_top(&server, content);
    let dialog = client.create_window(true);
    dialog.toplevel.set_parent(Some(&main.toplevel));
    let before = client.events.configures;
    dialog.surface.commit();
    client.wait(|events| events.configures > before);
    client.draw(&dialog, 200, 100);
    let (_other, _window) = open(&server);
    let on_top = |server: &Server| server.all().iter().filter(|window| window.on_top).count();
    assert_eq!(on_top(&server), 2);
    assert_eq!(server.windows()[1], content);

    // Desde el diálogo se sueltan las dos.
    let child = server.windows()[2];
    toggle_on_top(&server, child);
    assert_eq!(on_top(&server), 0);
}

#[test]
fn a_window_on_top_does_not_uncover_the_taskbar() {
    let server = Server::start();
    let (_first, _window) = open(&server);
    let pinned = server.windows()[0];
    toggle_on_top(&server, pinned);
    let (mut client, window) = open(&server);
    window.toplevel.set_fullscreen(None);
    client.sync();
    client.follow_size(&window);
    assert_eq!(server.windows(), [rect(0, 0, 1280, 800), pinned]);
    let mut bar = TestClient::new(&server);
    crate::shell::panel(&mut bar, 40, KeyboardInteractivity::None);
    server.motion(600, 780);
    client.wait(|events| events.pointer_inside);
    bar.sync();
    assert!(!bar.events.pointer_inside);
}

#[test]
fn a_new_skin_rearranges_open_windows() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let content = server.all()[0].content;
    server.click(0x110, (content.loc.x + content.size.w - 60, content.loc.y - 15));
    client.follow_size(&window);

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("alta")).unwrap();
    std::fs::write(
        dir.path().join("alta/skin.toml"),
        "id = \"alta\"\nname = \"Alta\"\nversion = \"1\"\ninherits = \"win10\"\n\
         [window]\ntitlebar_height = 50\nborder_width = 3\n",
    )
    .unwrap();
    let skin = Skin::load("alta", Mode::Light, &[dir.path().to_owned()]).unwrap();
    server.run(move |state| state.set_skin(skin));
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.content, rect(0, 50, 1280, 750));

    // Los botones siguen a la barra.
    server.click(0x110, (1280 - 60, 45));
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!((info.layout, info.trim.border), (Layout::Floating, 3));
}

fn set_skin(server: &Server, id: &str) {
    let skin = Skin::load(id, Mode::Light, &[]).unwrap();
    server.run(move |state| state.set_skin(skin));
}

#[test]
fn the_layout_panel_snaps_with_the_mouse_and_the_keyboard() {
    let server = Server::start();
    set_skin(&server, "win11");
    let (mut client, window) = open(&server);
    let content = server.windows()[0];
    let button = (content.loc.x + content.size.w - 69, content.loc.y - 10);

    // De paso por el botón no se abre: el clic de abajo es para la ventana.
    let first = (button.0 - 25, button.1 + 51);
    server.motion(button.0, button.1);
    server.motion(first.0, first.1);
    std::thread::sleep(Duration::from_millis(700));
    server.click(BTN_LEFT, first);
    assert_eq!(server.all()[0].layout, Layout::Floating);

    server.motion(button.0, button.1);
    std::thread::sleep(Duration::from_millis(700));
    server.click(BTN_LEFT, first);
    client.follow_size(&window);
    let info = server.all()[0].clone();
    assert_eq!(info.layout, Layout::Snapped(Zone::Right));
    assert_eq!(info.frame, rect(640, 0, 640, 800));

    // Dos tercios es el primer lugar del segundo diseño.
    server.shortcut(&[SUPER, KEY_Z]);
    for key in [RIGHT, RIGHT, ENTER] {
        server.shortcut(&[key]);
    }
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, rect(0, 0, 853, 800));

    // Escape lo cierra y las teclas vuelven a la ventana.
    server.shortcut(&[SUPER, KEY_Z]);
    server.shortcut(&[ESC]);
    server.shortcut(&[ENTER]);
    assert_eq!(server.all()[0].layout, Layout::Snapped(Zone::LeftTwoThirds));

    // Una ventana que se cierra con el panel abierto se lo lleva.
    server.shortcut(&[SUPER, KEY_Z]);
    drop(client);
    server.wait_windows(|windows| windows.is_empty());
    server.shortcut(&[ENTER]);
}

#[test]
fn changing_the_skin_keeps_the_windows() {
    let server = Server::start();
    let (mut client, window) = open(&server);
    let floating = server.windows();
    set_skin(&server, "win11");
    assert_eq!(server.windows(), floating);
    set_skin(&server, "win10");
    server.shortcut(&[SUPER, LEFT]);
    client.follow_size(&window);
    let snapped = server.windows();
    for id in ["win11", "win10"] {
        set_skin(&server, id);
        client.follow_size(&window);
        assert_eq!(server.all()[0].frame, rect(0, 0, 640, 800));
    }
    assert_eq!(server.windows(), snapped);
}
