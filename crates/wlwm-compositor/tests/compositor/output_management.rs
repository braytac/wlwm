//! Monitores manejados por otro programa.

use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::wl_output::Transform,
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1 as ConfigHead,
    zwlr_output_configuration_v1::{self as configuration, ZwlrOutputConfigurationV1 as Configuration},
    zwlr_output_head_v1::{self as head, ZwlrOutputHeadV1 as Head},
    zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1 as Manager},
    zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1 as Mode},
};
use wlwm_ipc::OutputSettings;

use crate::common::{Events, Server, TestClient};

#[derive(Default)]
pub struct OutputEvents {
    heads: Vec<Known>,
    serial: Option<u32>,
    answers: Vec<&'static str>,
}

struct Known {
    head: Head,
    name: String,
    enabled: bool,
    scale: f64,
    transform: Option<WEnum<Transform>>,
    position: (i32, i32),
    modes: Vec<Mode>,
    current: Option<Mode>,
}

fn start() -> (Server, TestClient, Manager) {
    let server = Server::start_with("", &[(1280, 800), (1920, 1080)]);
    let mut client = TestClient::new(&server);
    let manager: Manager = client.globals.bind(&client.handle, 1..=4, ()).unwrap();
    client.wait(|events| events.monitors.serial.is_some());
    (server, client, manager)
}

impl TestClient {
    fn propose(&mut self, manager: &Manager, serial: u32) -> (Configuration, Vec<ConfigHead>) {
        let proposal = manager.create_configuration(serial, &self.handle, ());
        let heads = self.events.monitors.heads.iter();
        let heads = heads.map(|known| proposal.enable_head(&known.head, &self.handle, ()));
        (proposal.clone(), heads.collect())
    }

    fn answer(&mut self) -> &'static str {
        self.wait(|events| !events.monitors.answers.is_empty());
        self.events.monitors.answers.remove(0)
    }
}

#[test]
fn a_program_reads_and_changes_the_monitors() {
    let (server, mut client, manager) = start();
    let [first, second] = &client.events.monitors.heads[..] else {
        panic!("hay dos monitores");
    };
    assert_eq!(
        (first.name.as_str(), first.enabled, first.scale),
        ("test-0", true, 1.0)
    );
    assert_eq!((second.name.as_str(), second.position), ("test-1", (1280, 0)));
    assert_eq!(second.current, second.modes.first().cloned());
    let serial = client.events.monitors.serial.unwrap();

    // Una prueba no cambia nada.
    let (proposal, heads) = client.propose(&manager, serial);
    heads[1].set_scale(2.0);
    proposal.test();
    assert_eq!(client.answer(), "sí");
    client.sync();
    assert_eq!(client.events.monitors.serial, Some(serial));

    let (proposal, heads) = client.propose(&manager, serial);
    heads[0].set_position(960, 0);
    heads[1].set_scale(2.0);
    heads[1].set_position(0, 0);
    proposal.apply();
    assert_eq!(client.answer(), "sí");
    client.wait(|events| events.monitors.serial != Some(serial));
    let known = &client.events.monitors.heads;
    assert_eq!((known[0].position, known[0].scale), ((960, 0), 1.0));
    assert_eq!((known[1].position, known[1].scale), ((0, 0), 2.0));

    // La misma propuesta ya es vieja.
    client.propose(&manager, serial).0.apply();
    assert_eq!(client.answer(), "vieja");

    // Lo que cambia el panel de control también se cuenta.
    let serial = client.events.monitors.serial;
    let settings = OutputSettings {
        name: "test-0".into(),
        enabled: true,
        mode: None,
        scale: 1.5,
        rotation: 90,
        position: Some([960, 0]),
    };
    server
        .run(move |state| state.try_outputs(vec![settings]))
        .unwrap();
    client.wait(|events| events.monitors.serial != serial);
    let known = &client.events.monitors.heads[0];
    assert_eq!(
        (known.scale, known.transform),
        (1.5, Some(WEnum::Value(Transform::_270)))
    );

    // Y un programa también puede girarlos.
    let serial = client.events.monitors.serial;
    let (proposal, heads) = client.propose(&manager, serial.unwrap());
    heads[0].set_transform(Transform::_90);
    proposal.apply();
    assert_eq!(client.answer(), "sí");
    client.wait(|events| events.monitors.serial != serial);
    let known = &client.events.monitors.heads[0];
    assert_eq!(known.transform, Some(WEnum::Value(Transform::_90)));
}

#[test]
fn an_impossible_proposal_is_rejected() {
    let (server, mut client, manager) = start();
    let serial = client.events.monitors.serial.unwrap();
    let (proposal, heads) = client.propose(&manager, serial);
    heads[0].set_scale(1000.0);
    proposal.apply();
    assert_eq!(client.answer(), "no");
    let (proposal, heads) = client.propose(&manager, serial);
    heads[0].set_transform(Transform::Flipped);
    proposal.apply();
    assert_eq!(client.answer(), "no");
    // Todos apagados.
    let proposal = manager.create_configuration(serial, &client.handle, ());
    for known in &client.events.monitors.heads {
        proposal.disable_head(&known.head);
    }
    proposal.apply();
    assert_eq!(client.answer(), "no");

    // Un error de protocolo corta a ese programa y a nadie más.
    type Mistake = fn(&TestClient, &Manager, u32);
    let mistakes: [Mistake; 4] = [
        |client, manager, serial| manager.create_configuration(serial, &client.handle, ()).apply(),
        |client, manager, serial| {
            let proposal = manager.create_configuration(serial, &client.handle, ());
            let head = &client.events.monitors.heads[0].head;
            proposal.disable_head(head);
            proposal.disable_head(head);
        },
        |client, manager, serial| {
            let proposal = manager.create_configuration(serial, &client.handle, ());
            let [first, second] = &client.events.monitors.heads[..] else {
                return;
            };
            let head = proposal.enable_head(&first.head, &client.handle, ());
            head.set_mode(&second.modes[0]);
        },
        |client, manager, serial| {
            let proposal = manager.create_configuration(serial, &client.handle, ());
            let head = proposal.enable_head(&client.events.monitors.heads[0].head, &client.handle, ());
            head.set_custom_mode(i32::MIN, i32::MAX, -1);
        },
    ];
    for mistake in mistakes {
        let mut rude = TestClient::new(&server);
        let manager: Manager = rude.globals.bind(&rude.handle, 1..=4, ()).unwrap();
        rude.wait(|events| events.monitors.serial.is_some());
        mistake(&rude, &manager, rude.events.monitors.serial.unwrap());
        assert!(!rude.try_sync());
    }
    client.sync();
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
        match event {
            manager::Event::Head { head } => state.monitors.heads.push(Known {
                head,
                name: String::new(),
                enabled: false,
                scale: 0.0,
                transform: None,
                position: (0, 0),
                modes: Vec::new(),
                current: None,
            }),
            manager::Event::Done { serial } => state.monitors.serial = Some(serial),
            _ => {}
        }
    }

    event_created_child!(Events, Manager, [
        manager::EVT_HEAD_OPCODE => (Head, ())
    ]);
}

impl Dispatch<Head, ()> for Events {
    fn event(
        state: &mut Self,
        head: &Head,
        event: head::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let heads = &mut state.monitors.heads;
        if let head::Event::Finished = event {
            return heads.retain(|known| known.head != *head);
        }
        let known = heads.iter_mut().find(|known| known.head == *head).unwrap();
        match event {
            head::Event::Name { name } => known.name = name,
            head::Event::Enabled { enabled } => known.enabled = enabled != 0,
            head::Event::Scale { scale } => known.scale = scale,
            head::Event::Transform { transform } => known.transform = Some(transform),
            head::Event::Position { x, y } => known.position = (x, y),
            head::Event::Mode { mode } => known.modes.push(mode),
            head::Event::CurrentMode { mode } => known.current = Some(mode),
            _ => {}
        }
    }

    event_created_child!(Events, Head, [
        head::EVT_MODE_OPCODE => (Mode, ())
    ]);
}

impl Dispatch<Mode, ()> for Events {
    fn event(_: &mut Self, _: &Mode, _: mode::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Configuration, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Configuration,
        event: configuration::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.monitors.answers.push(match event {
            configuration::Event::Succeeded => "sí",
            configuration::Event::Failed => "no",
            _ => "vieja",
        });
    }
}

delegate_noop!(Events: ConfigHead);
