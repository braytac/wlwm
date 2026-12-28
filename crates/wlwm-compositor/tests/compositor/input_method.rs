//! Métodos de entrada y teclados virtuales.

use std::{fs::File, io::Write, os::fd::AsFd};

use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3 as TextManager,
    zwp_text_input_v3::{self as text, ZwpTextInputV3 as TextInput},
};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{self as grab, ZwpInputMethodKeyboardGrabV2 as Grab},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as MethodManager,
        zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as KeyboardManager,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as VirtualKeyboard,
    },
};

use crate::{
    common::{Events, Server, TestClient},
    lock::lock,
};

const KEY_A: u32 = 30;
const SUPER: u32 = 125;
const KEY_D: u32 = 32;
/// Un mapa donde solo existe la tecla A, y escribe otra letra.
const KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes { <A> = 38; <S> = 133; };
    xkb_types { include "complete" };
    xkb_compat { include "complete" };
    xkb_symbols { key <A> { [ ntilde ] }; key <S> { [ Super_L ] }; };
};"#;

#[derive(Default)]
pub struct MethodEvents {
    active: bool,
    text: Option<String>,
    /// Teclas que le llegaron al método de entrada.
    keys: Vec<(u32, u32)>,
}

fn keyboard(client: &TestClient, keymap: Option<&str>) -> VirtualKeyboard {
    let manager: KeyboardManager = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let keyboard = manager.create_virtual_keyboard(&client.seat, &client.handle, ());
    let mut file: File = tempfile::tempfile().unwrap();
    let text = keymap.unwrap_or(" ");
    file.write_all(text.as_bytes()).unwrap();
    file.write_all(&[0]).unwrap();
    let format = u32::from(keymap.is_some());
    keyboard.keymap(format, file.as_fd(), text.len() as u32 + 1);
    keyboard
}

fn method(client: &TestClient) -> Method {
    let manager: MethodManager = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    manager.get_input_method(&client.seat, &client.handle, ())
}

#[test]
fn a_virtual_keyboard_types_and_leaves_the_keymap_as_it_was() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    let usual = client.events.keymap;

    let mut typist = TestClient::new(&server);
    let keyboard = keyboard(&typist, Some(KEYMAP));
    keyboard.key(1, KEY_A, 1);
    keyboard.key(2, KEY_A, 0);
    typist.sync();
    client.wait(|events| events.keys == [(KEY_A, true), (KEY_A, false)]);
    assert_ne!(client.events.keymap, usual);

    // Una tecla de verdad vuelve al mapa configurado.
    server.shortcut(&[KEY_A]);
    client.wait(|events| events.keys.len() == 4);
    assert_eq!(client.events.keymap, usual);

    // Se va con una tecla apretada: se suelta sola.
    keyboard.key(3, KEY_A, 1);
    typist.sync();
    drop(keyboard);
    drop(typist);
    client.wait(|events| events.keys.last() == Some(&(KEY_A, false)) && events.keys.len() == 6);
    assert_eq!(client.events.keymap, usual);
}

#[test]
fn nonsense_from_a_virtual_keyboard_is_harmless() {
    let server = Server::start();
    let mut typist = TestClient::new(&server);
    let keyboard = keyboard(&typist, None);
    for key in [0, 0xffff, u32::MAX, u32::MAX - 8] {
        keyboard.key(0, key, 1);
        keyboard.key(0, key, 7);
        keyboard.key(0, key, 0);
    }
    keyboard.modifiers(u32::MAX, u32::MAX, u32::MAX, u32::MAX);
    // Cambiar de terminal: Ctrl+Alt+F1.
    keyboard.key(0, 59, 1);
    typist.sync();
    self::keyboard(&typist, Some("esto no es un mapa"));
    typist.try_sync();
    let mut client = TestClient::new(&server);
    client.sync();
}

#[test]
fn an_input_method_reads_the_keys_and_writes_the_text() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    client.open_window(true, 400, 300);
    client.wait(|events| events.has_keyboard);
    let texts: TextManager = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let input = texts.get_text_input(&client.seat, &client.handle, ());
    client.sync();

    let mut helper = TestClient::new(&server);
    let method = method(&helper);
    helper.sync();
    client.sync();
    input.enable();
    input.commit();
    client.sync();
    helper.wait(|events| events.method.active);

    let grab = method.grab_keyboard(&helper.handle, ());
    let keyboard = keyboard(&helper, None);
    helper.sync();
    server.shortcut(&[KEY_A]);
    helper.wait(|events| events.method.keys == [(KEY_A, 1), (KEY_A, 0)]);
    client.sync();
    assert_eq!(client.events.keys, []);

    // Devuelve la tecla que no usó, y no le vuelve a llegar.
    keyboard.key(1, KEY_A, 1);
    keyboard.key(2, KEY_A, 0);
    method.commit_string("ñandú".into());
    method.commit(1);
    helper.sync();
    client.wait(|events| events.method.text.as_deref() == Some("ñandú"));
    assert_eq!(client.events.keys, [(KEY_A, true), (KEY_A, false)]);
    assert_eq!(helper.events.method.keys.len(), 2);

    // Los atajos de wlwm siguen andando.
    server.shortcut(&[SUPER, KEY_D]);
    server.wait_windows(|windows| windows.is_empty());
    server.shortcut(&[SUPER, KEY_D]);
    server.wait_windows(|windows| windows.len() == 1);
    grab.release();
    helper.sync();
    server.shortcut(&[KEY_A]);
    client.wait(|events| events.keys.len() >= 4);
}

#[test]
fn nobody_reads_or_types_while_it_is_locked() {
    let server = Server::start();
    let mut spy = TestClient::new(&server);
    let method = method(&spy);
    method.grab_keyboard(&spy.handle, ());
    let keyboard = keyboard(&spy, None);
    spy.sync();
    let mut locker = TestClient::new(&server);
    let _lock = lock(&mut locker);

    method.grab_keyboard(&spy.handle, ());
    spy.sync();
    server.shortcut(&[KEY_A]);
    locker.wait(|events| events.keys == [(KEY_A, true), (KEY_A, false)]);
    keyboard.key(1, KEY_A, 1);
    spy.sync();
    locker.sync();
    assert_eq!(locker.events.keys.len(), 2);
    assert_eq!(spy.events.method.keys, []);
}

impl Dispatch<Method, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Method,
        event: method::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            method::Event::Activate => state.method.active = true,
            method::Event::Deactivate => state.method.active = false,
            _ => {}
        }
    }
}

impl Dispatch<Grab, ()> for Events {
    fn event(state: &mut Self, _: &Grab, event: grab::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let grab::Event::Key {
            key, state: value, ..
        } = event
        {
            state.method.keys.push((key, value.into()));
        }
    }
}

impl Dispatch<TextInput, ()> for Events {
    fn event(
        state: &mut Self,
        _: &TextInput,
        event: text::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let text::Event::CommitString { text } = event {
            state.method.text = text;
        }
    }
}

delegate_noop!(Events: TextManager);
delegate_noop!(Events: MethodManager);
delegate_noop!(Events: KeyboardManager);
delegate_noop!(Events: VirtualKeyboard);
