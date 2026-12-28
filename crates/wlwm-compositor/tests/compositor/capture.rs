//! Capturas de pantalla: lo que se anuncia y lo que pasa con pedidos sin sentido.
//!
//! Las pruebas corren sin nada que dibuje, así que ninguna captura llega a completarse.

use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_output::WlOutput};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1 as Source,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self as frame, ExtImageCopyCaptureFrameV1 as Frame},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1 as Manager, Options},
        ext_image_copy_capture_session_v1::{self as session, ExtImageCopyCaptureSessionV1 as Session},
    },
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self as wlr, ZwlrScreencopyFrameV1 as WlrFrame},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 as WlrManager,
};

use crate::common::{Events, Server, TestClient};

#[derive(Default)]
pub struct CaptureEvents {
    size: (u32, u32),
    formats: usize,
    done: bool,
    failed: usize,
    wlr: Option<(u32, u32)>,
}

fn session(client: &mut TestClient) -> Session {
    let output: WlOutput = client.globals.bind(&client.handle, 1..=4, ()).unwrap();
    let sources: Sources = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let manager: Manager = client.globals.bind(&client.handle, 1..=1, ()).unwrap();
    let source = sources.create_source(&output, &client.handle, ());
    let session = manager.create_session(&source, Options::empty(), &client.handle, ());
    source.destroy();
    client.wait(|events| events.capture.done);
    session
}

#[test]
fn a_session_says_what_buffer_it_needs() {
    let server = Server::start_with("[[outputs]]\nname = \"test-0\"\nscale = 2\n", &[(1280, 800)]);
    let mut client = TestClient::new(&server);
    session(&mut client);
    assert_eq!(client.events.capture.size, (1280, 800));
    assert_eq!(client.events.capture.formats, 2);
}

#[test]
fn a_frame_without_the_right_buffer_fails() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let session = session(&mut client);
    for (width, height) in [(1, 1), (1280, 800), (1281, 800)] {
        let failed = client.events.capture.failed;
        let frame = session.create_frame(&client.handle, ());
        frame.attach_buffer(&client.buffer(width, height));
        frame.damage_buffer(0, 0, i32::MAX, i32::MAX);
        frame.capture();
        client.wait(|events| events.capture.failed > failed);
        frame.destroy();
    }
    // La sesión se va con un cuadro pendiente.
    let frame = session.create_frame(&client.handle, ());
    frame.attach_buffer(&client.buffer(1280, 800));
    frame.capture();
    session.destroy();
    client.sync();

    // Y otra pide un cuadro sin búfer.
    let failed = client.events.capture.failed;
    self::session(&mut client)
        .create_frame(&client.handle, ())
        .capture();
    client.wait(|events| events.capture.failed > failed);
}

#[test]
fn an_impossible_region_is_cut_or_fails() {
    let server = Server::start();
    let mut client = TestClient::new(&server);
    let output: WlOutput = client.globals.bind(&client.handle, 1..=4, ()).unwrap();
    let manager: WlrManager = client.globals.bind(&client.handle, 1..=3, ()).unwrap();
    let ask = |client: &mut TestClient, (x, y, width, height)| {
        client.events.capture = CaptureEvents::default();
        manager.capture_output_region(0, &output, x, y, width, height, &client.handle, ());
        client.wait(|events| events.capture.wlr.is_some() || events.capture.failed > 0);
        client.events.capture.wlr
    };
    assert_eq!(ask(&mut client, (1270, 790, 100, 100)), Some((10, 10)));
    assert_eq!(ask(&mut client, (-5, -5, 10, 10)), Some((5, 5)));
    for region in [
        (2000, 0, 10, 10),
        (0, 0, 0, 0),
        (0, 0, -10, -10),
        (i32::MAX, i32::MAX, i32::MAX, i32::MAX),
        (i32::MIN, i32::MIN, i32::MIN, i32::MIN),
        (1, 1, i32::MIN, i32::MAX),
    ] {
        assert_eq!(ask(&mut client, region), None, "{region:?}");
    }
}

impl Dispatch<Session, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Session,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let capture = &mut state.capture;
        match event {
            session::Event::BufferSize { width, height } => capture.size = (width, height),
            session::Event::ShmFormat { .. } => capture.formats += 1,
            session::Event::Done => capture.done = true,
            _ => {}
        }
    }
}

impl Dispatch<Frame, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Frame,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let frame::Event::Failed { .. } = event {
            state.capture.failed += 1;
        }
    }
}

impl Dispatch<WlrFrame, ()> for Events {
    fn event(
        state: &mut Self,
        _: &WlrFrame,
        event: wlr::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wlr::Event::Buffer { width, height, .. } => state.capture.wlr = Some((width, height)),
            wlr::Event::Failed => state.capture.failed += 1,
            _ => {}
        }
    }
}

delegate_noop!(Events: Sources);
delegate_noop!(Events: Source);
delegate_noop!(Events: Manager);
delegate_noop!(Events: WlrManager);
