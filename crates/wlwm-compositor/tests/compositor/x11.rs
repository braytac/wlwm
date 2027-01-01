//! Programas de X11 por Xwayland. Sin `Xwayland` instalado no hay nada que probar.

use std::time::{Duration, Instant};

use wlwm_compositor::geometry::{Layout, Rect};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT,
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            AtomEnum, ChangeWindowAttributesAux, ConnectionExt, CreateWindowAux, EventMask, PropMode, Window,
            WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::common::Server;

const KEY_LEFTALT: u32 = 56;
const KEY_F4: u32 = 62;
const KEY_UP: u32 = 103;
const KEY_LEFTMETA: u32 = 125;
const KEY_DOWN: u32 = 108;
/// Xwayland tarda en arrancar.
const TIMEOUT: Duration = Duration::from_secs(20);

#[track_caller]
fn until(what: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < TIMEOUT, "no pasó: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct X11Client {
    conn: RustConnection,
    root: Window,
}

impl X11Client {
    /// `None` si la máquina no tiene Xwayland.
    fn new(server: &Server) -> Option<Self> {
        let display = server.run(|state| {
            state.start_xwayland();
            state.x11_display()
        });
        let Some(display) = display else {
            eprintln!("sin Xwayland: se omite la prueba");
            return None;
        };
        let (conn, screen) = x11rb::connect(Some(&display)).unwrap();
        let root = conn.setup().roots[screen].root;
        let client = Self { conn, root };
        let selection = client.atom("WM_S0");
        until("wlwm maneja las ventanas", || {
            let owner = client.conn.get_selection_owner(selection).unwrap();
            owner.reply().unwrap().owner != x11rb::NONE
        });
        Some(client)
    }

    fn atom(&self, name: &str) -> u32 {
        let cookie = self.conn.intern_atom(false, name.as_bytes()).unwrap();
        cookie.reply().unwrap().atom
    }

    fn create(&self, x: i16, y: i16, width: u16, height: u16, popup: bool) -> Window {
        let id = self.conn.generate_id().unwrap();
        let mut aux = CreateWindowAux::new().background_pixel(0x0033_6699);
        if popup {
            aux = aux.override_redirect(1);
        }
        self.conn
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                id,
                self.root,
                x,
                y,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &aux,
            )
            .unwrap();
        let (protocols, delete) = (self.atom("WM_PROTOCOLS"), self.atom("WM_DELETE_WINDOW"));
        self.conn
            .change_property32(PropMode::REPLACE, id, protocols, AtomEnum::ATOM, &[delete])
            .unwrap();
        self.conn
            .change_property8(
                PropMode::REPLACE,
                id,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"prueba\0Prueba\0",
            )
            .unwrap();
        self.conn.map_window(id).unwrap();
        self.conn.flush().unwrap();
        id
    }

    /// Posición en la pantalla y tamaño, según X.
    fn rect(&self, window: Window) -> Rect {
        let size = self.conn.get_geometry(window).unwrap().reply().unwrap();
        let at = self.conn.translate_coordinates(window, self.root, 0, 0).unwrap();
        let at = at.reply().unwrap();
        Rect::new(
            (i32::from(at.dst_x), i32::from(at.dst_y)).into(),
            (i32::from(size.width), i32::from(size.height)).into(),
        )
    }

    fn focus(&self) -> Window {
        self.conn.get_input_focus().unwrap().reply().unwrap().focus
    }

    fn listen_clicks(&self, window: Window) {
        let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::BUTTON_PRESS);
        self.conn.change_window_attributes(window, &aux).unwrap();
        self.conn.flush().unwrap();
    }

    /// Ventana que recibió el próximo clic.
    fn clicked(&self) -> Option<Window> {
        while let Some(event) = self.conn.poll_for_event().unwrap() {
            if let Event::ButtonPress(press) = event {
                return Some(press.event);
            }
        }
        None
    }

    fn asked_to_close(&self) -> bool {
        let delete = self.atom("WM_DELETE_WINDOW");
        while let Some(event) = self.conn.poll_for_event().unwrap() {
            if let Event::ClientMessage(message) = event
                && message.data.as_data32()[0] == delete
            {
                return true;
            }
        }
        false
    }
}

#[test]
fn a_window_gets_frame_and_focus_and_closes() {
    let server = Server::start();
    let Some(client) = X11Client::new(&server) else {
        return;
    };
    let window = client.create(0, 0, 400, 300, false);
    until("aparece", || server.all().len() == 1);

    let info = server.all().remove(0);
    assert!(info.active);
    assert!(info.trim.title > 0, "le falta la barra de título");
    assert_eq!(info.content.size, (400, 300).into());
    // X tiene que saber dónde está, o los menús salen en otro lado.
    until("X sabe la posición", || client.rect(window) == info.content);
    until("tiene el teclado", || client.focus() == window);

    server.shortcut(&[KEY_LEFTALT, KEY_F4]);
    until("le piden cerrar", || client.asked_to_close());
    client.conn.destroy_window(window).unwrap();
    client.conn.flush().unwrap();
    until("desaparece", || server.all().is_empty());
}

#[test]
fn moving_and_maximizing_reach_x11_and_menus_are_not_windows() {
    let server = Server::start();
    let Some(client) = X11Client::new(&server) else {
        return;
    };
    let window = client.create(0, 0, 400, 300, false);
    until("aparece", || server.all().len() == 1);

    let before = server.all()[0].content;
    let title = (before.loc.x + 100, before.loc.y - 10);
    server.drag(title, (title.0 + 200, title.1 + 100));
    let moved = server.all()[0].content;
    assert_eq!(
        (moved.loc.x, moved.loc.y),
        (before.loc.x + 200, before.loc.y + 100)
    );
    until("X sabe la posición nueva", || client.rect(window) == moved);

    server.shortcut(&[KEY_LEFTMETA, KEY_UP]);
    assert_eq!(server.all()[0].layout, Layout::Maximized);
    // El contenido cambia cuando Xwayland entrega el tamaño nuevo.
    until("llena la pantalla", || {
        let content = server.all()[0].content;
        content.size.w == 1280 && client.rect(window) == content
    });

    let menu = client.create(50, 60, 120, 80, true);
    until("el menú se ve", || {
        server.run(|state| {
            matches!(state.under((60.0, 70.0).into()), wlwm_compositor::Under::Window(w, ..)
                if w.x11_surface().is_some_and(|x11| x11.is_override_redirect()))
        })
    });
    assert_eq!(server.all().len(), 1, "un menú no es una ventana");
    assert_eq!(server.windows().len(), 1);
    client.conn.destroy_window(menu).unwrap();
    client.conn.destroy_window(window).unwrap();
    client.conn.flush().unwrap();
    until("desaparecen", || server.all().is_empty());
}

#[test]
fn a_minimized_window_does_not_take_the_clicks() {
    let server = Server::start();
    let Some(client) = X11Client::new(&server) else {
        return;
    };
    let below = client.create(0, 0, 400, 300, false);
    until("aparece", || server.all().len() == 1);
    let above = client.create(0, 0, 400, 300, false);
    until("aparece la segunda", || server.all().len() == 2);
    client.listen_clicks(below);
    client.listen_clicks(above);

    // Las dos se tocan acá: se abren en cascada.
    let content = server.all()[0].content;
    let point = (content.loc.x + 50, content.loc.y + 50);
    server.click(crate::common::BTN_LEFT, point);
    let mut got = None;
    until("llega el clic", || {
        got = client.clicked();
        got.is_some()
    });
    assert_eq!(got, Some(above));

    server.shortcut(&[KEY_LEFTMETA, KEY_DOWN]);
    assert!(server.all().iter().any(|window| window.minimized));
    server.click(crate::common::BTN_LEFT, point);
    until("llega el segundo clic", || {
        got = client.clicked();
        got.is_some()
    });
    assert_eq!(got, Some(below));
}

/// Así abren los programas que piden la contraseña, como Synaptic.
#[test]
fn root_can_open_windows() {
    let server = Server::start();
    let Some(client) = X11Client::new(&server) else {
        return;
    };
    until("root tiene permiso", || {
        let hosts = client.conn.list_hosts().unwrap().reply().unwrap().hosts;
        hosts.iter().any(|host| host.address == b"localuser\0root")
    });
}
