//! `wlr-foreign-toplevel-management`: deja que la barra de tareas liste y maneje las ventanas.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
            zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, backend::ClientId,
            protocol::wl_surface::WlSurface,
        },
    },
    wayland::{Dispatch2, GlobalDispatch2, foreign_toplevel_list::ForeignToplevelHandle},
};

use crate::{
    Wlwm,
    geometry::Layout,
    window::{self, data},
};

const VERSION: u32 = 3;

/// Datos del global y de cada administrador conectado.
pub struct ManagerData;
/// Datos de cada representación de una ventana.
pub struct HandleData;

#[derive(Default)]
pub struct ForeignState {
    managers: Vec<Manager>,
    entries: Vec<Entry>,
}

/// Lo que ya saben los clientes de una ventana.
struct Entry {
    window: Window,
    handles: Vec<Handle>,
    /// La misma ventana en `ext-foreign-toplevel-list`, para poder capturarla.
    listed: ForeignToplevelHandle,
    sent: Snapshot,
}

#[derive(Clone, PartialEq, Default)]
struct Snapshot {
    title: String,
    app_id: String,
    states: Vec<handle::State>,
    outputs: Vec<Output>,
    parent: Option<WlSurface>,
}

impl ForeignState {
    pub fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Wlwm, Manager, _>(VERSION, ManagerData);
        Self::default()
    }

    /// Ventana que `ext-foreign-toplevel-list` llama `listed`.
    pub fn listed(&self, listed: &ForeignToplevelHandle) -> Option<Window> {
        self.entries
            .iter()
            .find(|entry| entry.listed.matches(listed))
            .map(|entry| entry.window.clone())
    }

    pub fn window(&self, handle: &Handle) -> Option<Window> {
        self.entries
            .iter()
            .find(|entry| entry.handles.contains(handle))
            .map(|entry| entry.window.clone())
    }
}

fn snapshot(state: &Wlwm, window: &Window) -> Snapshot {
    let (title, app_id) = window::names(window);
    let layout = data(window).layout.get();
    let states = [
        (handle::State::Maximized, layout == Layout::Maximized),
        (handle::State::Minimized, data(window).minimized.get()),
        (handle::State::Activated, state.in_use() == Some(window)),
        (handle::State::Fullscreen, layout == Layout::Fullscreen),
    ];
    Snapshot {
        title,
        app_id,
        states: states
            .into_iter()
            .filter_map(|(state, set)| set.then_some(state))
            .collect(),
        // Sin monitor está en otro escritorio virtual. Una minimizada conserva el suyo.
        outputs: if data(window).desktop.get() == state.desktop {
            state.output_of(window).into_iter().collect()
        } else {
            Vec::new()
        },
        parent: window::parent(window),
    }
}

/// Avisa a los clientes lo que cambió desde la última vez.
pub fn refresh(state: &mut Wlwm) {
    let mut foreign = std::mem::take(&mut state.protocols.foreign);
    foreign.entries.retain(|entry| {
        let open = state.recent.contains(&entry.window);
        if !open {
            entry.handles.iter().for_each(Handle::closed);
            state.protocols.capture.windows.remove_toplevel(&entry.listed);
        }
        open
    });

    // De la más vieja a la más nueva: una ventana madre se anuncia antes que sus diálogos.
    for window in state.recent.iter().rev() {
        let now = snapshot(state, window);
        let index = match foreign.entries.iter().position(|entry| entry.window == *window) {
            Some(index) => index,
            None => {
                let listed = &mut state.protocols.capture.windows;
                foreign.entries.push(Entry {
                    window: window.clone(),
                    handles: Vec::new(),
                    listed: listed.new_toplevel::<Wlwm>(&*now.title, &*now.app_id),
                    sent: Snapshot::default(),
                });
                let index = foreign.entries.len() - 1;
                for manager in foreign.managers.clone() {
                    announce(&mut foreign, index, &manager, &state.display, &now);
                }
                foreign.entries[index].sent = now;
                continue;
            }
        };
        if foreign.entries[index].sent != now {
            for handle in &foreign.entries[index].handles {
                send(&foreign, handle, Some(&foreign.entries[index].sent), &now);
            }
            let entry = &mut foreign.entries[index];
            if entry.sent.title != now.title || entry.sent.app_id != now.app_id {
                entry.listed.send_title(&now.title);
                entry.listed.send_app_id(&now.app_id);
                entry.listed.send_done();
            }
            entry.sent = now;
        }
    }
    state.protocols.foreign = foreign;
}

fn announce(
    foreign: &mut ForeignState,
    index: usize,
    manager: &Manager,
    display: &DisplayHandle,
    now: &Snapshot,
) {
    let Some(client) = manager.client() else {
        return;
    };
    let Ok(handle) = client.create_resource::<Handle, _, Wlwm>(display, manager.version(), HandleData) else {
        return;
    };
    manager.toplevel(&handle);
    send(foreign, &handle, None, now);
    foreign.entries[index].handles.push(handle);
}

/// Manda las diferencias entre `before` y `now`; todo si es la primera vez.
fn send(foreign: &ForeignState, handle: &Handle, before: Option<&Snapshot>, now: &Snapshot) {
    let Some(client) = handle.client() else {
        return;
    };
    let version = handle.version();
    if before.is_none_or(|b| b.title != now.title) {
        handle.title(now.title.clone());
    }
    if before.is_none_or(|b| b.app_id != now.app_id) {
        handle.app_id(now.app_id.clone());
    }
    if before.is_none_or(|b| b.states != now.states) {
        let states = now
            .states
            .iter()
            .filter(|state| **state != handle::State::Fullscreen || version >= 2)
            .flat_map(|state| (*state as u32).to_ne_bytes())
            .collect();
        handle.state(states);
    }
    let old = before.map_or(&[][..], |b| &b.outputs);
    for output in old.iter().filter(|output| !now.outputs.contains(output)) {
        output
            .client_outputs(&client)
            .for_each(|output| handle.output_leave(&output));
    }
    for output in now.outputs.iter().filter(|output| !old.contains(output)) {
        output
            .client_outputs(&client)
            .for_each(|output| handle.output_enter(&output));
    }
    if version >= 3 && before.is_none_or(|b| b.parent != now.parent) {
        let parent = now.parent.as_ref().and_then(|parent| {
            let entry = foreign.entries.iter().find(|e| window::owns(&e.window, parent))?;
            entry
                .handles
                .iter()
                .find(|other| other.id().same_client_as(&handle.id()))
        });
        if parent.is_some() || before.is_some() {
            handle.parent(parent);
        }
    }
    handle.done();
}

impl GlobalDispatch2<Manager, Wlwm> for ManagerData {
    fn bind(
        &self,
        state: &mut Wlwm,
        display: &DisplayHandle,
        _client: &Client,
        resource: New<Manager>,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        let manager = data_init.init(resource, ManagerData);
        let foreign = &mut state.protocols.foreign;
        for index in 0..foreign.entries.len() {
            let now = foreign.entries[index].sent.clone();
            announce(foreign, index, &manager, display, &now);
        }
        foreign.managers.push(manager);
        // Con el primer administrador todavía no hay nada anotado. Se anuncia todo ya, porque
        // hay clientes que piden la lista y se van.
        refresh(state);
    }
}

impl Dispatch2<Manager, Wlwm> for ManagerData {
    fn request(
        &self,
        state: &mut Wlwm,
        _client: &Client,
        resource: &Manager,
        request: manager::Request,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Wlwm>,
    ) {
        if let manager::Request::Stop = request {
            state.protocols.foreign.managers.retain(|m| m != resource);
            resource.finished();
        }
    }

    fn destroyed(&self, state: &mut Wlwm, _client: ClientId, resource: &Manager) {
        state.protocols.foreign.managers.retain(|m| m != resource);
    }
}

impl Dispatch2<Handle, Wlwm> for HandleData {
    fn request(
        &self,
        state: &mut Wlwm,
        _client: &Client,
        resource: &Handle,
        request: handle::Request,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Wlwm>,
    ) {
        // La ventana pudo cerrarse mientras el pedido venía en camino.
        let Some(window) = state.protocols.foreign.window(resource) else {
            return;
        };
        match request {
            handle::Request::SetMaximized if state.shape(&window).maximizable => {
                state.set_layout(&window, Layout::Maximized, None);
            }
            handle::Request::UnsetMaximized if data(&window).layout.get() == Layout::Maximized => {
                state.set_layout(&window, Layout::Floating, None);
            }
            handle::Request::SetMinimized => state.minimize(&window),
            handle::Request::UnsetMinimized if data(&window).minimized.get() => state.activate(&window),
            handle::Request::Activate { .. } => state.activate(&window),
            handle::Request::Close => {
                if let Some(toplevel) = window.toplevel() {
                    toplevel.send_close();
                }
            }
            handle::Request::SetFullscreen { output } => {
                let output = output.as_ref().and_then(Output::from_resource);
                state.set_fullscreen(&window, true, output);
            }
            handle::Request::UnsetFullscreen => state.set_fullscreen(&window, false, None),
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Wlwm, _client: ClientId, resource: &Handle) {
        for entry in &mut state.protocols.foreign.entries {
            entry.handles.retain(|handle| handle != resource);
        }
    }
}
