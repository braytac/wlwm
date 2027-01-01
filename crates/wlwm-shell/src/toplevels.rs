//! Ventanas abiertas, por `wlr-foreign-toplevel-management`.

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{
            Connection, Dispatch, Proxy, QueueHandle, event_created_child,
            globals::GlobalList,
            protocol::{wl_output::WlOutput, wl_seat::WlSeat},
        },
        protocols_wlr::foreign_toplevel::v1::client::{
            zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
            zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
        },
    },
};
use tracing::warn;

use crate::tasks::Window;

#[derive(Default)]
pub struct Toplevels {
    list: Vec<Toplevel>,
}

struct Toplevel {
    handle: Handle,
    window: Window,
    /// Vacío: está en otro escritorio virtual.
    outputs: Vec<WlOutput>,
    /// Lo que llegó desde el último `done` se ve recién con el siguiente.
    ready: bool,
}

/// Datos de los objetos del protocolo.
pub struct Foreign;

pub trait ToplevelHandler {
    fn toplevels(&mut self) -> &mut Toplevels;

    /// Cambió la lista o alguna ventana.
    fn toplevels_changed(&mut self);
}

impl Toplevels {
    pub fn bind<D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<Manager, Foreign> + 'static,
    {
        if let Err(error) = globals.bind::<Manager, _, _>(qh, 1..=3, Foreign) {
            warn!(%error, "la barra no va a mostrar las ventanas abiertas");
        }
        Self::default()
    }

    /// Ventanas de este escritorio virtual, de la más vieja a la más nueva.
    pub fn windows(&self) -> Vec<Window> {
        let here = |toplevel: &&Toplevel| toplevel.ready && !toplevel.outputs.is_empty();
        self.list
            .iter()
            .filter(here)
            .map(|toplevel| toplevel.window.clone())
            .collect()
    }

    /// La primera que cumpla algo, también en los otros escritorios.
    pub fn find(&self, wanted: impl Fn(&Window) -> bool) -> Option<u32> {
        let found = self
            .list
            .iter()
            .find(|toplevel| toplevel.ready && wanted(&toplevel.window));
        found.map(|toplevel| toplevel.window.id)
    }

    /// Nombres de todas, también las de otros escritorios.
    pub fn titles(&self) -> Vec<String> {
        let ready = self.list.iter().filter(|toplevel| toplevel.ready);
        ready.map(|toplevel| toplevel.window.title.clone()).collect()
    }

    pub fn close_all(&self) {
        self.list.iter().for_each(|toplevel| toplevel.handle.close());
    }

    pub fn handle(&self, id: u32) -> Option<&Handle> {
        self.list
            .iter()
            .find(|toplevel| toplevel.window.id == id)
            .map(|toplevel| &toplevel.handle)
    }

    pub fn activate(&self, id: u32, seat: &WlSeat) {
        if let Some(handle) = self.handle(id) {
            handle.activate(seat);
        }
    }

    pub fn minimize(&self, id: u32) {
        if let Some(handle) = self.handle(id) {
            handle.set_minimized();
        }
    }

    pub fn close(&self, id: u32) {
        if let Some(handle) = self.handle(id) {
            handle.close();
        }
    }
}

impl<D> Dispatch2<Manager, D> for Foreign
where
    D: ToplevelHandler + Dispatch<Handle, Foreign> + 'static,
{
    fn event(&self, state: &mut D, _: &Manager, event: manager::Event, _: &Connection, _: &QueueHandle<D>) {
        if let manager::Event::Toplevel { toplevel } = event {
            state.toplevels().list.push(Toplevel {
                window: Window {
                    id: toplevel.id().protocol_id(),
                    title: String::new(),
                    app_id: String::new(),
                    active: false,
                    minimized: false,
                },
                handle: toplevel,
                outputs: Vec::new(),
                ready: false,
            });
        }
    }

    event_created_child!(D, Manager, [
        manager::EVT_TOPLEVEL_OPCODE => (Handle, Foreign)
    ]);
}

impl<D: ToplevelHandler> Dispatch2<Handle, D> for Foreign {
    fn event(&self, state: &mut D, proxy: &Handle, event: handle::Event, _: &Connection, _: &QueueHandle<D>) {
        let list = &mut state.toplevels().list;
        let Some(index) = list.iter().position(|toplevel| toplevel.handle == *proxy) else {
            return;
        };
        let toplevel = &mut list[index];
        match event {
            handle::Event::Title { title } => toplevel.window.title = title,
            handle::Event::AppId { app_id } => toplevel.window.app_id = app_id,
            handle::Event::OutputEnter { output } => toplevel.outputs.push(output),
            handle::Event::OutputLeave { output } => toplevel.outputs.retain(|other| *other != output),
            handle::Event::State { state } => {
                let has = |wanted: handle::State| {
                    let (values, _) = state.as_chunks::<4>();
                    values
                        .iter()
                        .any(|value| u32::from_ne_bytes(*value) == wanted as u32)
                };
                toplevel.window.active = has(handle::State::Activated);
                toplevel.window.minimized = has(handle::State::Minimized);
            }
            handle::Event::Done => {
                toplevel.ready = true;
                state.toplevels_changed();
            }
            handle::Event::Closed => {
                list.remove(index).handle.destroy();
                state.toplevels_changed();
            }
            _ => {}
        }
    }
}
