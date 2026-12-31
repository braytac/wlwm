//! Socket por el que la barra y los demás programas de wlwm hablan con el compositor.

use std::{
    ffi::OsStr,
    fs, io,
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::PoisonError,
};

use smithay::reexports::{
    calloop::{Interest, Mode, PostAction, RegistrationToken, generic::Generic},
    wayland_server::Resource,
};
use tracing::{debug, warn};
use wlwm_ipc::{Command, Decoder, Event, Request, encode};

use crate::{Wlwm, state::Under};

/// Conexiones a la vez. Las de más se cierran.
const MAX_CLIENTS: usize = 32;

#[derive(Default)]
pub(crate) struct Ipc {
    path: Option<PathBuf>,
    clients: Vec<Client>,
    next_id: u64,
}

struct Client {
    id: u64,
    stream: UnixStream,
    decoder: Decoder,
    subscribed: bool,
    source: RegistrationToken,
}

impl Drop for Ipc {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
        }
    }
}

impl Client {
    /// Falla si el programa no lee: no se guardan mensajes sin límite.
    fn send(&mut self, event: &Event) -> io::Result<()> {
        let line = encode(event).map_err(io::Error::other)?;
        self.stream.write_all(&line)
    }

    /// Pedidos que llegaron, y si la conexión sigue. Quien manda uno y corta también se atiende.
    fn read(&mut self) -> (Vec<Request>, bool) {
        let mut requests = Vec::new();
        let open = self.read_into(&mut requests).is_some();
        (requests, open)
    }

    /// `None` si se cortó la conexión.
    fn read_into(&mut self, requests: &mut Vec<Request>) -> Option<()> {
        let mut buffer = [0; 4096];
        loop {
            match self.stream.read(&mut buffer) {
                Ok(0) => return None,
                Ok(count) => {
                    for message in self.decoder.push(&buffer[..count]).ok()? {
                        match message {
                            Ok(request) => requests.push(request),
                            Err(error) => self.send(&Event::Error(error.to_string())).ok()?,
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Some(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
    }
}

/// Distribuciones de teclado y la que está en uso.
pub(crate) type KeyboardLayouts = (Vec<String>, usize);

fn keyboard_event((layouts, active): &KeyboardLayouts) -> Event {
    Event::Keyboard {
        layouts: layouts.clone(),
        active: *active,
    }
}

impl Wlwm {
    /// Abre el socket que acompaña al socket Wayland `display`. Sin él, wlwm funciona sin barra.
    pub(crate) fn listen_ipc(&mut self, display: &OsStr) {
        let Some(path) = wlwm_ipc::socket_path(display) else {
            return;
        };
        if let Err(error) = self.open_ipc(path) {
            warn!(%error, "la barra no se va a poder comunicar con el compositor");
        }
    }

    fn open_ipc(&mut self, path: PathBuf) -> io::Result<()> {
        // El socket Wayland ya garantiza que no hay otro compositor con este nombre.
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        self.ipc.path = Some(path.clone());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let source = Generic::new(listener, Interest::READ, Mode::Level);
        self.loop_handle
            .insert_source(source, |_, listener, state| {
                while let Ok((stream, _)) = listener.accept() {
                    state.accept_ipc(stream);
                }
                Ok(PostAction::Continue)
            })
            .map_err(|error| io::Error::other(error.error))?;
        Ok(())
    }

    /// Suma un programa que habla por `stream`.
    pub fn accept_ipc(&mut self, stream: UnixStream) {
        if self.ipc.clients.len() >= MAX_CLIENTS {
            warn!("demasiados programas conectados al compositor");
            return;
        }
        let id = self.ipc.next_id;
        self.ipc.next_id += 1;
        let added = stream
            .set_nonblocking(true)
            .and_then(|()| stream.try_clone())
            .and_then(|reader| {
                let source = Generic::new(reader, Interest::READ, Mode::Level);
                self.loop_handle
                    .insert_source(source, move |_, _, state| {
                        Ok(if state.read_ipc(id) {
                            PostAction::Continue
                        } else {
                            PostAction::Remove
                        })
                    })
                    .map_err(|error| io::Error::other(error.error))
            });
        match added {
            Ok(source) => self.ipc.clients.push(Client {
                id,
                stream,
                decoder: Decoder::default(),
                subscribed: false,
                source,
            }),
            Err(error) => warn!(%error, "se rechazó un programa"),
        }
    }

    /// Falso si la conexión terminó.
    fn read_ipc(&mut self, id: u64) -> bool {
        let Some(client) = self.ipc.clients.iter_mut().find(|client| client.id == id) else {
            return false;
        };
        let (requests, open) = client.read();
        for request in requests {
            debug!(?request, "pedido");
            match request {
                Request::Subscribe => {
                    let keyboard = &self.keyboard_layouts;
                    let keyboard = (keyboard.0.len() > 1).then(|| keyboard_event(keyboard));
                    let locked = self.is_locked().then_some(Event::Locked(true));
                    if let Some(client) = self.ipc.clients.iter_mut().find(|client| client.id == id) {
                        client.subscribed = true;
                    }
                    for event in locked.into_iter().chain(keyboard) {
                        self.answer(id, &event);
                    }
                }
                Request::ShowDesktop => self.toggle_show_desktop(),
                Request::TaskView => self.toggle_task_view(),
                Request::KeyboardLayout(index) => self.set_keyboard_layout(index),
                Request::Relay(relay) => self.broadcast(&Event::Relay(relay)),
                Request::NotOpened(name) => self.broadcast(&Event::NotOpened(name)),
                Request::FileFailed(name) => self.broadcast(&Event::FileFailed(name)),
                Request::Captured(path) => self.broadcast(&Event::Captured(path)),
                Request::Outputs => {
                    let event = Event::Outputs(self.describe_outputs());
                    self.answer(id, &event);
                }
                Request::Render => {
                    let event = Event::Render(self.engine.describe());
                    self.answer(id, &event);
                }
                Request::TryOutputs(outputs) => {
                    if let Err(error) = self.try_outputs(outputs) {
                        self.answer(id, &Event::Error(error));
                    }
                }
                Request::EndTrial { keep } => self.end_trial(keep),
                Request::ScreensOff => self.turn_screens_off(),
                Request::Lock => self.lock_screen(),
                Request::Saver => self.start_saver(),
                Request::Quit => self.stop(),
            }
        }
        if !open {
            self.ipc.clients.retain(|client| client.id != id);
        }
        // Pudo irse también por no leer una respuesta.
        self.ipc.clients.iter().any(|client| client.id == id)
    }

    /// Le contesta a un programa. Si no lee, se corta la conexión.
    fn answer(&mut self, id: u64, event: &Event) {
        self.ipc
            .clients
            .retain_mut(|client| client.id != id || client.send(event).is_ok());
    }

    /// Le pasa un atajo a la barra. Si no hay ninguna, no hace nada.
    pub(crate) fn shell_command(&mut self, command: Command) {
        self.close_overview();
        let output = self
            .seat
            .get_pointer()
            .and_then(|pointer| self.output_at(pointer.current_location()))
            .map(|output| output.name());
        self.broadcast(&Event::Shell { command, output });
    }

    /// Un panel con todo el teclado, como el menú inicio, no se entera de los clics en otro lado.
    pub(crate) fn notify_click(&mut self, under: &Under) {
        let focus = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.current_focus())
            .map(smithay::reexports::wayland_server::protocol::wl_surface::WlSurface::from);
        let Some(panel) = focus.filter(|surface| self.layer_for(surface).is_some()) else {
            return;
        };
        let clicked = match under {
            Under::Window(_, surface, _) | Under::Layer(_, surface, _) => Some(surface),
            Under::Lock(..) => None,
            Under::Frame(..) | Under::Nothing => None,
        };
        if clicked.is_none_or(|surface| !surface.id().same_client_as(&panel.id())) {
            self.broadcast(&Event::ClickedOutside);
        }
    }

    /// Cuenta la distribución de teclado, si cambió.
    pub(crate) fn notice_keyboard_layout(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let current = keyboard.with_xkb_state(self, |state| {
            let xkb = state.xkb().lock().unwrap_or_else(PoisonError::into_inner);
            let active = xkb.active_layout();
            let names = xkb.layouts().map(|layout| xkb.layout_name(layout).to_owned());
            let position = xkb.layouts().position(|layout| layout == active);
            (names.collect(), position.unwrap_or_default())
        });
        if current != self.keyboard_layouts {
            self.broadcast(&keyboard_event(&current));
            self.keyboard_layouts = current;
        }
    }

    pub(crate) fn set_keyboard_layout(&mut self, index: usize) {
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.with_xkb_state(self, |mut state| {
                let layout = state.xkb().lock().ok().and_then(|xkb| xkb.layouts().nth(index));
                if let Some(layout) = layout {
                    state.set_layout(layout);
                }
            });
            self.notice_keyboard_layout();
        }
    }

    pub(crate) fn broadcast(&mut self, event: &Event) {
        let handle = self.loop_handle.clone();
        self.ipc.clients.retain_mut(|client| {
            let keep = !client.subscribed || client.send(event).is_ok();
            if !keep {
                warn!("se desconectó un programa que no lee sus mensajes");
                handle.remove(client.source);
            }
            keep
        });
    }
}
