//! Lo que usan la barra y los paneles: layer-shell, foreign-toplevel y configuración.

use std::collections::HashMap;

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
    protocol::wl_surface::WlSurface,
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
        zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
    },
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{self as layer, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
    },
};
use wlwm_compositor::geometry::{Layout, Rect};
use wlwm_config::Config;

use crate::common::{BTN_LEFT, Events, Server, TestClient};

const SUPER: u32 = 125;
const ALT: u32 = 56;
const TAB: u32 = 15;
const UP: u32 = 103;
const KEY_Q: u32 = 16;
const F4: u32 = 62;

#[derive(Debug, Default, Clone)]
pub struct Toplevel {
    title: String,
    states: Vec<u32>,
    outputs: usize,
    closed: bool,
}

#[derive(Default)]
pub struct ShellEvents {
    toplevels: HashMap<u32, (Option<Handle>, Toplevel)>,
    layer_size: (u32, u32),
}

pub fn panel(
    client: &mut TestClient,
    height: u32,
    keyboard: KeyboardInteractivity,
) -> (WlSurface, ZwlrLayerSurfaceV1) {
    panel_on(client, Layer::Top, height, keyboard)
}

fn panel_on(
    client: &mut TestClient,
    layer: Layer,
    height: u32,
    keyboard: KeyboardInteractivity,
) -> (WlSurface, ZwlrLayerSurfaceV1) {
    let shell: ZwlrLayerShellV1 = client.globals.bind(&client.handle, 1..=4, ()).unwrap();
    let surface = client.compositor.create_surface(&client.handle, ());
    let panel = shell.get_layer_surface(&surface, None, layer, "prueba".into(), &client.handle, ());
    panel.set_anchor(Anchor::Bottom | Anchor::Left | Anchor::Right);
    panel.set_size(0, height);
    panel.set_exclusive_zone(height as i32);
    panel.set_keyboard_interactivity(keyboard);
    surface.commit();
    client.wait(|events| events.shell.layer_size != (0, 0));
    let (width, height) = client.events.shell.layer_size;
    let buffer = client.buffer(width as i32, height as i32);
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    client.sync();
    (surface, panel)
}

#[test]
fn panels_reserve_their_space() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    server.shortcut(&[SUPER, UP]);
    client.follow_size(&window);

    let mut bar = TestClient::new(&server);
    let (surface, layer) = panel(&mut bar, 40, KeyboardInteractivity::None);
    assert_eq!(bar.events.shell.layer_size, (1280, 40));
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, Rect::from_size((1280, 760).into()));

    // El clic en la barra le llega a ella y no le saca el teclado a la ventana.
    server.click(BTN_LEFT, (600, 780));
    bar.wait(|events| events.press_serial != 0);
    client.sync();
    assert!(client.events.has_keyboard && client.events.active);

    // En pantalla completa la ventana tapa la barra.
    window.toplevel.set_fullscreen(None);
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, Rect::from_size((1280, 800).into()));
    let serial = client.events.press_serial;
    server.click(BTN_LEFT, (600, 780));
    client.wait(|events| events.press_serial != serial);
    window.toplevel.unset_fullscreen();
    client.follow_size(&window);

    layer.destroy();
    surface.destroy();
    bar.sync();
    client.follow_size(&window);
    assert_eq!(server.all()[0].frame, Rect::from_size((1280, 800).into()));
}

#[test]
fn panels_can_take_the_keyboard() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);

    server.motion(600, 750);
    let mut start = TestClient::new(&server);
    let (_surface, layer) = panel(&mut start, 100, KeyboardInteractivity::Exclusive);
    start.wait(|events| events.has_keyboard);
    // Apareció debajo del puntero, que no se movió.
    start.wait(|events| events.pointer_inside);
    client.wait(|events| !events.has_keyboard);
    drop(layer);
    drop(start);
    client.wait(|events| events.has_keyboard);

    let mut search = TestClient::new(&server);
    panel(&mut search, 100, KeyboardInteractivity::OnDemand);
    search.sync();
    assert!(!search.events.has_keyboard, "solo con un clic");
    server.click(BTN_LEFT, (600, 750));
    search.wait(|events| events.has_keyboard);
    let content = server.windows()[0];
    server.click(BTN_LEFT, (content.loc.x + 5, content.loc.y + 5));
    client.wait(|events| events.has_keyboard);
}

#[test]
fn the_desktop_takes_the_focus_from_windows() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    let mut bar = TestClient::new(&server);
    let _manager: Manager = bar.globals.bind(&bar.handle, 1..=3, ()).unwrap();
    let activated = |bar: &TestClient| {
        let (_, info) = bar.events.shell.toplevels.values().next().unwrap();
        info.states.contains(&(handle::State::Activated as u32))
    };
    bar.wait(|events| !events.shell.toplevels.is_empty());
    assert!(activated(&bar));

    let mut desktop = TestClient::new(&server);
    panel_on(&mut desktop, Layer::Bottom, 100, KeyboardInteractivity::OnDemand);
    server.click(BTN_LEFT, (600, 750));
    desktop.wait(|events| events.has_keyboard);
    bar.sync();
    assert!(!activated(&bar), "la barra no la muestra en uso");

    // Los atajos de ventanas no actúan y Alt+Tab vuelve a la última.
    server.shortcut(&[SUPER, UP]);
    assert_eq!(server.all()[0].layout, Layout::Floating);
    client.sync();
    assert!(!client.events.has_keyboard);
    server.shortcut(&[ALT, TAB]);
    client.wait(|events| events.has_keyboard);
    bar.sync();
    assert!(activated(&bar));
}

#[test]
fn windows_are_listed_and_managed() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let window = client.open_window(true, 400, 300);
    window.toplevel.set_title("Uno".into());
    client.sync();

    // Pide la lista y se va.
    let mut once = TestClient::new(&server);
    let manager: Manager = once.globals.bind(&once.handle, 1..=3, ()).unwrap();
    manager.stop();
    once.sync();
    assert_eq!(once.events.shell.toplevels.len(), 1);

    let mut bar = TestClient::new(&server);
    let _manager: Manager = bar.globals.bind(&bar.handle, 1..=3, ()).unwrap();
    let seat = bar.seat.clone();
    let only = |bar: &TestClient| {
        let (handle, info) = bar.events.shell.toplevels.values().next().cloned().unwrap();
        (handle.unwrap(), info)
    };
    let has = |events: &Events, state: handle::State| {
        events
            .shell
            .toplevels
            .values()
            .any(|(_, info)| info.states.contains(&(state as u32)))
    };
    bar.wait(|events| {
        events
            .shell
            .toplevels
            .values()
            .any(|(_, info)| info.title == "Uno")
    });
    assert!(has(&bar.events, handle::State::Activated));

    window.toplevel.set_title("Dos".into());
    client.sync();
    bar.sync();
    let (item, info) = only(&bar);
    assert_eq!(info.title, "Dos");

    item.set_minimized();
    bar.wait(|events| has(events, handle::State::Minimized));
    assert!(server.windows().is_empty());
    item.activate(&seat);
    bar.wait(|events| has(events, handle::State::Activated) && !has(events, handle::State::Minimized));
    assert_eq!(server.windows().len(), 1);
    item.set_maximized();
    bar.wait(|events| has(events, handle::State::Maximized));
    assert_eq!(server.all()[0].layout, Layout::Maximized);
    item.unset_maximized();
    bar.wait(|events| !has(events, handle::State::Maximized));
    item.close();
    bar.sync();
    client.wait(|events| events.close_requested);

    drop(client);
    server.wait_windows(|windows| windows.is_empty());
    bar.wait(|events| events.shell.toplevels.values().all(|(_, info)| info.closed));
    // Un pedido sobre una ventana que ya no está se ignora.
    item.activate(&seat);
    item.set_maximized();
    assert!(bar.try_sync());
}

#[test]
fn new_configuration_changes_the_shortcuts() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    let config =
        "[shortcuts]\n\"Alt+F4\" = \"none\"\n\"Super+Q\" = \"close\"\n\"Super+NoExiste\" = \"close\"";
    let config = Config::parse(config).unwrap();
    server.run(|state| state.apply_config(config));
    server.shortcut(&[ALT, F4]);
    client.sync();
    assert!(!client.events.close_requested);
    assert!(
        client.events.keys.contains(&(F4, true)),
        "anulado, llega al cliente"
    );
    server.shortcut(&[SUPER, KEY_Q]);
    client.wait(|events| events.close_requested);
}

#[test]
fn hostile_panels() {
    let server = Server::start();
    for (height, zone, margin) in [
        (40, i32::MAX, 0),
        (40, i32::MIN, 0),
        (40, 40, i32::MAX),
        (40, 40, i32::MIN),
        (65_535, 65_535, 0),
    ] {
        let mut client = TestClient::new(&server);
        let window = client.open_window(true, 300, 200);
        server.shortcut(&[SUPER, UP]);
        client.sync();
        let mut bar = TestClient::new(&server);
        let (surface, layer) = panel(&mut bar, 40, KeyboardInteractivity::OnDemand);
        layer.set_size(0, height);
        layer.set_exclusive_zone(zone);
        layer.set_margin(margin, margin, margin, margin);
        surface.commit();
        bar.try_sync();
        server.click(BTN_LEFT, (600, 790));
        client.sync();
        window.toplevel.unset_maximized();
        assert!(client.try_sync());
        drop(bar);
        drop(client);
        server.wait_windows(|windows| windows.is_empty());
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Events {
    fn event(
        state: &mut Self,
        surface: &ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            surface.ack_configure(serial);
            state.shell.layer_size = (width, height);
        }
    }
}

impl Dispatch<Manager, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Toplevel { toplevel } = event {
            let entry = state
                .shell
                .toplevels
                .entry(toplevel.id().protocol_id())
                .or_default();
            entry.0 = Some(toplevel);
        }
    }

    event_created_child!(Self, Manager, [manager::EVT_TOPLEVEL_OPCODE => (Handle, ())]);
}

impl Dispatch<Handle, ()> for Events {
    fn event(
        state: &mut Self,
        handle: &Handle,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let info = &mut state
            .shell
            .toplevels
            .entry(handle.id().protocol_id())
            .or_default()
            .1;
        match event {
            handle::Event::Title { title } => info.title = title,
            handle::Event::State { state } => {
                info.states = state
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| u32::from_ne_bytes(*v))
                    .collect();
            }
            handle::Event::OutputEnter { .. } => info.outputs += 1,
            handle::Event::Closed => info.closed = true,
            _ => {}
        }
    }
}

delegate_noop!(Events: ZwlrLayerShellV1);
