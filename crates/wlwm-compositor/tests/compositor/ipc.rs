//! El socket de la barra y los atajos que atiende.

use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use wlwm_config::Config;
use wlwm_ipc::{Command, Decoder, Event, MAX_LINE, Request, encode};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;

use crate::{
    common::{BTN_LEFT, Server, TestClient},
    shell::panel,
};

const ESC: u32 = 1;
const KEY_3: u32 = 4;
const KEY_D: u32 = 32;
const KEY_A: u32 = 30;
const SHIFT: u32 = 42;
const CTRL: u32 = 29;
const ALT: u32 = 56;
const DELETE: u32 = 111;
const SUPER: u32 = 125;

struct Shell {
    stream: UnixStream,
    decoder: Decoder,
}

impl Shell {
    fn new(server: &Server) -> Self {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        server.run(move |state| state.accept_ipc(theirs));
        Self {
            stream: ours,
            decoder: Decoder::default(),
        }
    }

    fn subscribed(server: &Server) -> Self {
        let mut shell = Self::new(server);
        shell
            .stream
            .write_all(&encode(&Request::Subscribe).unwrap())
            .unwrap();
        // Un pedido inválido se contesta: así se sabe que ya leyó el anterior.
        shell.stream.write_all(b"x\n").unwrap();
        assert!(matches!(shell.next().as_slice(), [Event::Error(_)]));
        shell
    }

    /// Los próximos eventos. Vacío si se cortó la conexión.
    fn next(&mut self) -> Vec<Event> {
        let mut buffer = [0; 4096];
        let count = self.stream.read(&mut buffer).unwrap_or(0);
        let events = self.decoder.push(&buffer[..count]).unwrap();
        events.into_iter().map(Result::unwrap).collect()
    }

    fn commands(&mut self, count: usize) -> Vec<Command> {
        let mut commands = Vec::new();
        while commands.len() < count {
            let events = self.next();
            assert!(!events.is_empty(), "solo llegaron {commands:?}");
            commands.extend(events.into_iter().filter_map(|event| match event {
                Event::Shell { command, output } => {
                    assert_eq!(output.as_deref(), Some("test-0"));
                    Some(command)
                }
                _ => None,
            }));
        }
        commands
    }
}

#[test]
fn super_alone_opens_the_start_menu() {
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);

    // Con otra tecla, un atajo o un clic en el medio, no.
    server.shortcut(&[SUPER, KEY_A]);
    server.shortcut(&[SUPER, KEY_D]);
    server.shortcut(&[SUPER, SHIFT]);
    server.shortcut(&[SHIFT, SUPER]);
    server.key(SUPER, true);
    server.button(true);
    server.button(false);
    server.key(SUPER, false);
    server.shortcut(&[SUPER, KEY_3]);
    // Soltar una tecla que ya estaba pulsada no lo abre antes de tiempo.
    server.key(ESC, true);
    server.key(SUPER, true);
    server.key(ESC, false);
    server.shortcut(&[KEY_3]);
    server.key(SUPER, false);

    server.shortcut(&[SUPER]);
    assert_eq!(
        shell.commands(3),
        [
            Command::TaskbarItem(2),
            Command::TaskbarItem(2),
            Command::StartMenu
        ]
    );
}

#[test]
fn the_task_manager_opens_with_both_shortcuts() {
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    server.shortcut(&[CTRL, ALT, DELETE]);
    server.shortcut(&[CTRL, SHIFT, ESC]);
    assert_eq!(shell.commands(2), [Command::TaskManager, Command::TaskManager]);
}

#[test]
fn an_order_counts_even_if_its_sender_leaves() {
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    let mut hurried = Shell::new(&server);
    let order = encode(&Request::NotOpened("x".into())).unwrap();
    hurried.stream.write_all(&order).unwrap();
    drop(hurried);
    assert_eq!(shell.next(), [Event::NotOpened("x".into())]);
}

#[test]
fn a_bad_program_does_not_affect_the_others() {
    let server = Server::start();
    let mut good = Shell::subscribed(&server);
    let mut endless = Shell::new(&server);
    // Se suscribe y nunca lee.
    let _deaf = Shell::subscribed(&server);

    let _ = endless.stream.write_all(&vec![b'a'; MAX_LINE * 2]);
    assert!(endless.next().is_empty(), "no se cortó la conexión");

    for _ in 0..20 {
        server.run(|state| {
            for _ in 0..100 {
                for pressed in [true, false] {
                    let key = if pressed {
                        smithay::backend::input::KeyState::Pressed
                    } else {
                        smithay::backend::input::KeyState::Released
                    };
                    state.key((SUPER + 8).into(), key, smithay::backend::input::InputTime::now());
                }
            }
        });
        good.commands(100);
    }
}

#[test]
fn clicks_outside_a_panel_are_announced() {
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    // Sin un panel con el teclado no hay nada que cerrar.
    server.click(BTN_LEFT, (600, 100));

    let mut menu = TestClient::new(&server);
    panel(&mut menu, 100, KeyboardInteractivity::Exclusive);
    menu.wait(|events| events.has_keyboard);
    server.click(BTN_LEFT, (600, 750));
    server.shortcut(&[SUPER]);
    assert!(matches!(
        shell.next().as_slice(),
        [Event::Shell {
            command: Command::StartMenu,
            ..
        }]
    ));
    server.click(BTN_LEFT, (600, 100));
    assert!(matches!(shell.next().as_slice(), [Event::ClickedOutside]));
}

#[test]
fn volume_keys_repeat_until_they_are_released() {
    const VOLUME_UP: u32 = 115;
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    server.key(VOLUME_UP, true);
    assert_eq!(shell.commands(4), [Command::VolumeUp; 4]);
    server.key(VOLUME_UP, false);
    server.shortcut(&[SUPER]);
    let last = std::iter::repeat_with(|| shell.commands(1)[0])
        .take(20)
        .find(|command| *command != Command::VolumeUp);
    assert_eq!(last, Some(Command::StartMenu));
}

#[test]
fn keyboard_layouts_are_announced_and_changed() {
    const SPACE: u32 = 57;
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    let layouts = |list: &'static str| {
        server.run(move |state| {
            let mut config = state.config().clone();
            config.keyboard.layout = list.into();
            state.apply_config(config);
        });
    };
    layouts("us,latam");
    let mut keyboard = || match shell.next().as_slice() {
        [Event::Keyboard { layouts, active }] => (layouts.len(), *active),
        other => panic!("{other:?}"),
    };
    assert_eq!(keyboard(), (2, 0));
    server.shortcut(&[SUPER, SPACE]);
    assert_eq!(keyboard(), (2, 1));
    server.shortcut(&[SUPER, SPACE]);
    assert_eq!(keyboard(), (2, 0));
    // Quien llega después también se entera. Un número que no existe no hace nada.
    let mut late = Shell::new(&server);
    for request in [
        Request::Subscribe,
        Request::KeyboardLayout(7),
        Request::KeyboardLayout(1),
    ] {
        late.stream.write_all(&encode(&request).unwrap()).unwrap();
    }
    let mut seen = Vec::new();
    while seen.len() < 2 {
        seen.extend(late.next().into_iter().map(|event| match event {
            Event::Keyboard { active, .. } => active,
            other => panic!("{other:?}"),
        }));
    }
    assert_eq!(seen, [0, 1]);
}

#[test]
fn what_could_not_be_opened_is_announced() {
    let server = Server::start();
    let mut shell = Shell::subscribed(&server);
    let request = encode(&Request::NotOpened("nada".into())).unwrap();
    shell.stream.write_all(&request).unwrap();
    assert_eq!(shell.next(), [Event::NotOpened("nada".into())]);
}

#[test]
fn monitors_can_be_tried_and_put_back() {
    let server = Server::start_with("", &[(1280, 800), (1920, 1080)]);
    let mut shell = Shell::new(&server);
    let mut ask = |request: Request| {
        shell.stream.write_all(&encode(&request).unwrap()).unwrap();
        shell
            .stream
            .write_all(&encode(&Request::Outputs).unwrap())
            .unwrap();
        loop {
            match shell.next().pop() {
                Some(Event::Outputs(outputs)) => break outputs,
                Some(Event::Error(_)) | None => {}
                other => panic!("{other:?}"),
            }
        }
    };
    let before = ask(Request::EndTrial { keep: false });
    let scales = |outputs: &[wlwm_ipc::Output]| -> Vec<f64> {
        outputs.iter().map(|output| output.settings.scale).collect()
    };
    assert_eq!(scales(&before), [1.0, 1.0]);
    assert_eq!(before[1].settings.mode.as_deref(), Some("1920x1080@60"));
    assert_eq!(before[1].settings.position, Some([1280, 0]));

    let mut wanted = before[1].settings.clone();
    wanted.scale = 1.5;
    wanted.position = Some([0, 800]);
    let tried = ask(Request::TryOutputs(vec![wanted.clone()]));
    assert_eq!((scales(&tried), tried[1].size), (vec![1.0, 1.5], (1280, 720)));
    // Otro cambio de la configuración no corta la prueba.
    server.run(|state| {
        let mut config = Config::default();
        config.taskbar.autohide = true;
        state.apply_config(config);
    });
    assert_eq!(scales(&ask(Request::ShowDesktop)), [1.0, 1.5]);
    assert_eq!(ask(Request::EndTrial { keep: false }), before);

    ask(Request::TryOutputs(vec![wanted.clone()]));
    assert_eq!(scales(&ask(Request::EndTrial { keep: true })), [1.0, 1.5]);

    // Girado mide al revés, y el modo sigue siendo el del monitor.
    let mut turned = wanted.clone();
    turned.rotation = 90;
    let tried = ask(Request::TryOutputs(vec![turned.clone()]));
    assert_eq!((&tried[1].settings, tried[1].size), (&turned, (720, 1280)));
    assert_eq!(ask(Request::EndTrial { keep: false })[1].size, (1280, 720));

    // Nada de esto se aplica.
    let mut crooked = wanted.clone();
    crooked.rotation = 45;
    let mut bad = wanted.clone();
    bad.scale = 1000.0;
    let mut unknown = wanted.clone();
    unknown.mode = Some("grande".into());
    let off = before.iter().map(|output| wlwm_ipc::OutputSettings {
        enabled: false,
        ..output.settings.clone()
    });
    for outputs in [vec![bad], vec![unknown], vec![crooked], off.collect()] {
        assert_eq!(scales(&ask(Request::TryOutputs(outputs))), [1.0, 1.5]);
    }
}
