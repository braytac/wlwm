//! `wlr-output-management`: programas como kanshi o wdisplays leen y cambian los monitores.
//!
//! Lo que cambian vale hasta que se vuelve a leer el archivo de configuración.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use smithay::{
    reexports::{
        wayland_protocols_wlr::output_management::v1::server::{
            zwlr_output_configuration_head_v1::{self as config_head, ZwlrOutputConfigurationHeadV1},
            zwlr_output_configuration_v1::{self as configuration, ZwlrOutputConfigurationV1},
            zwlr_output_head_v1::{self as head, ZwlrOutputHeadV1},
            zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1},
            zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, WEnum, backend::ClientId,
            protocol::wl_output::Transform,
        },
    },
    wayland::{Dispatch2, GlobalDispatch2},
};
use tracing::{debug, info};
use wlwm_config::Mode;
use wlwm_ipc::{Output, OutputSettings};

use crate::{Wlwm, outputs::turn};

const VERSION: u32 = 4;

#[derive(Default)]
pub struct ManagementState {
    managers: Vec<Manager>,
    /// Lo último que se contó.
    told: Vec<Output>,
    /// Número de `told`: una propuesta hecha con otro ya es vieja.
    serial: u32,
    called: bool,
}

/// Un programa que sigue los monitores.
struct Manager {
    resource: ZwlrOutputManagerV1,
    heads: Vec<Head>,
}

struct Head {
    name: String,
    resource: ZwlrOutputHeadV1,
    modes: Vec<(Mode, ZwlrOutputModeV1)>,
}

/// Datos del global y de cada administrador conectado.
pub struct ManagerData;
/// Nombre del monitor.
pub struct HeadData(String);
/// Monitor y modo.
pub struct ModeData(String, Mode);
pub struct ConfigurationData(Mutex<Draft>);
/// Lo que se va pidiendo para un monitor.
pub struct ConfigHeadData(Shared);

type Shared = Arc<Mutex<Wanted>>;

/// Una propuesta de configuración.
struct Draft {
    serial: u32,
    heads: Vec<Shared>,
    used: bool,
}

struct Wanted {
    settings: OutputSettings,
    /// Pide algo que wlwm no hace, como espejar la imagen.
    impossible: bool,
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn millihertz(mode: &Mode) -> i32 {
    // Convertir a entero recorta lo que no entra.
    (mode.refresh.unwrap_or_default() * 1000.0).round() as i32
}

impl ManagementState {
    pub fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Wlwm, ZwlrOutputManagerV1, _>(VERSION, ManagerData);
        Self::default()
    }
}

impl Wlwm {
    /// Cuenta los cambios de monitores cuando termine lo que se está haciendo.
    pub(crate) fn notice_outputs(&mut self) {
        if !std::mem::replace(&mut self.protocols.management.called, true) {
            self.loop_handle.insert_idle(|state| {
                state.protocols.management.called = false;
                state.tell_outputs();
            });
        }
    }

    fn tell_outputs(&mut self) {
        let now = self.describe_outputs();
        let mut management = std::mem::take(&mut self.protocols.management);
        if now != management.told {
            management.serial = management.serial.wrapping_add(1);
            for manager in &mut management.managers {
                manager.update(&management.told, &now, &self.display);
                manager.resource.done(management.serial);
            }
            management.told = now;
        }
        self.protocols.management = management;
    }

    /// Comprueba o aplica una propuesta. Falso si no se puede.
    fn use_draft(&mut self, heads: &[Shared], apply: bool) -> bool {
        if heads.iter().any(|wanted| lock(wanted).impossible) {
            return false;
        }
        let settings = heads.iter().map(|wanted| lock(wanted).settings.clone());
        match self.check_outputs(settings.collect()) {
            Ok(config) if apply => {
                info!("otro programa cambió los monitores");
                self.end_trial(true);
                self.config = config;
                self.use_outputs();
                true
            }
            Ok(_) => true,
            Err(error) => {
                debug!(error, "no se aceptan los monitores que pide un programa");
                false
            }
        }
    }
}

impl Manager {
    /// Manda las diferencias entre `before` y `now`.
    fn update(&mut self, before: &[Output], now: &[Output], display: &DisplayHandle) {
        let find = |all: &[Output], name: &str| {
            let mut all = all.iter();
            all.find(|output| output.settings.name == name).cloned()
        };
        // Sin el monitor, o con otros modos, el anterior ya no sirve.
        self.heads.retain(|head| {
            let modes = |all| find(all, &head.name).map(|output| output.modes);
            let same = modes(now).is_some() && modes(before) == modes(now);
            if !same {
                head.modes.iter().for_each(|(_, mode)| mode.finished());
                head.resource.finished();
            }
            same
        });
        for output in now {
            let name = &output.settings.name;
            let old = match self.heads.iter().any(|head| head.name == *name) {
                true => find(before, name),
                false => None,
            };
            if old.is_none() {
                let Some(head) = Head::announce(&self.resource, output, display) else {
                    continue;
                };
                self.heads.push(head);
            }
            if let Some(head) = self.heads.iter().find(|head| head.name == *name) {
                head.tell(old.as_ref(), output);
            }
        }
    }
}

impl Head {
    fn announce(manager: &ZwlrOutputManagerV1, output: &Output, display: &DisplayHandle) -> Option<Self> {
        let (client, version) = (manager.client()?, manager.version());
        let name = output.settings.name.clone();
        let data = HeadData(name.clone());
        let resource = client
            .create_resource::<ZwlrOutputHeadV1, _, Wlwm>(display, version, data)
            .ok()?;
        manager.head(&resource);
        resource.name(name.clone());
        resource.description(name.clone());
        let mut modes = Vec::new();
        for (index, mode) in output
            .modes
            .iter()
            .filter_map(|mode| mode.parse().ok())
            .enumerate()
        {
            let data = ModeData(name.clone(), mode);
            let version = version.min(3);
            let made = client.create_resource::<ZwlrOutputModeV1, _, Wlwm>(display, version, data);
            let Ok(object) = made else {
                continue;
            };
            resource.mode(&object);
            object.size(mode.width.into(), mode.height.into());
            if mode.refresh.is_some() {
                object.refresh(millihertz(&mode));
            }
            if index == 0 {
                object.preferred();
            }
            modes.push((mode, object));
        }
        Some(Self {
            name,
            resource,
            modes,
        })
    }

    fn tell(&self, before: Option<&Output>, now: &Output) {
        let (before, now) = (before.map(|output| &output.settings), &now.settings);
        // Al encenderse se cuenta todo de nuevo.
        let before = before.filter(|before| before.enabled == now.enabled);
        if before.is_none() {
            self.resource.enabled(now.enabled.into());
        }
        if !now.enabled {
            return;
        }
        if before.is_none_or(|before| before.mode != now.mode)
            && let Some(current) = now.mode.as_deref().and_then(|mode| mode.parse::<Mode>().ok())
        {
            let same = |mode: &Mode| {
                (mode.width, mode.height, millihertz(mode))
                    == (current.width, current.height, millihertz(&current))
            };
            if let Some((_, object)) = self.modes.iter().find(|(mode, _)| same(mode)) {
                self.resource.current_mode(object);
            }
        }
        if before.is_none_or(|before| before.position != now.position)
            && let Some([x, y]) = now.position
        {
            self.resource.position(x, y);
        }
        if before.is_none_or(|before| before.scale != now.scale) {
            self.resource.scale(now.scale);
        }
        if before.is_none_or(|before| before.rotation != now.rotation) {
            self.resource.transform(turn(now.rotation).into());
        }
    }
}

impl GlobalDispatch2<ZwlrOutputManagerV1, Wlwm> for ManagerData {
    fn bind(
        &self,
        state: &mut Wlwm,
        display: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrOutputManagerV1>,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        let resource = data_init.init(resource, ManagerData);
        // Los que ya estaban también se enteran de lo que haya cambiado.
        state.tell_outputs();
        let management = &mut state.protocols.management;
        let mut manager = Manager {
            resource,
            heads: Vec::new(),
        };
        manager.update(&[], &management.told, display);
        manager.resource.done(management.serial);
        management.managers.push(manager);
    }
}

impl Dispatch2<ZwlrOutputManagerV1, Wlwm> for ManagerData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        resource: &ZwlrOutputManagerV1,
        request: manager::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        match request {
            manager::Request::CreateConfiguration { id, serial } => {
                let draft = Draft {
                    serial,
                    heads: Vec::new(),
                    used: false,
                };
                data_init.init(id, ConfigurationData(Mutex::new(draft)));
            }
            manager::Request::Stop => {
                let managers = &mut state.protocols.management.managers;
                managers.retain(|manager| manager.resource != *resource);
                resource.finished();
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Wlwm, _: ClientId, resource: &ZwlrOutputManagerV1) {
        let managers = &mut state.protocols.management.managers;
        managers.retain(|manager| manager.resource != *resource);
    }
}

impl Dispatch2<ZwlrOutputHeadV1, Wlwm> for HeadData {
    fn request(
        &self,
        _: &mut Wlwm,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: head::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Wlwm>,
    ) {
    }
}

impl Dispatch2<ZwlrOutputModeV1, Wlwm> for ModeData {
    fn request(
        &self,
        _: &mut Wlwm,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: mode::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Wlwm>,
    ) {
    }
}

impl Dispatch2<ZwlrOutputConfigurationV1, Wlwm> for ConfigurationData {
    fn request(
        &self,
        state: &mut Wlwm,
        _: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: configuration::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Wlwm>,
    ) {
        use configuration::{Error, Request};

        let (new, head, apply) = match request {
            Request::EnableHead { id, head } => (Some(id), Some(head), false),
            Request::DisableHead { head } => (None, Some(head), false),
            Request::Apply => (None, None, true),
            Request::Test => (None, None, false),
            _ => return,
        };
        let mut draft = lock(&self.0);
        if draft.used {
            resource.post_error(Error::AlreadyUsed, "la propuesta ya se usó");
            return;
        }
        let told = &state.protocols.management.told;
        if let Some(head) = head {
            let name = head
                .data::<HeadData>()
                .map(|data| data.0.clone())
                .unwrap_or_default();
            if draft
                .heads
                .iter()
                .any(|wanted| lock(wanted).settings.name == name)
            {
                resource.post_error(Error::AlreadyConfiguredHead, "el monitor ya estaba");
                return;
            }
            // Lo que no se pida queda como está.
            let known = told.iter().find(|output| output.settings.name == name);
            let mut settings = known.map_or_else(
                || OutputSettings {
                    name,
                    enabled: true,
                    mode: None,
                    scale: 1.0,
                    rotation: 0,
                    position: None,
                },
                |output| output.settings.clone(),
            );
            settings.enabled = new.is_some();
            let wanted = Arc::new(Mutex::new(Wanted {
                settings,
                impossible: false,
            }));
            draft.heads.push(wanted.clone());
            if let Some(new) = new {
                data_init.init(new, ConfigHeadData(wanted));
            }
            return;
        }
        draft.used = true;
        if draft.serial != state.protocols.management.serial {
            return resource.cancelled();
        }
        let missing = |output: &Output| {
            let name = &output.settings.name;
            !draft
                .heads
                .iter()
                .any(|wanted| lock(wanted).settings.name == *name)
        };
        if told.iter().any(missing) {
            resource.post_error(Error::UnconfiguredHead, "falta un monitor");
            return;
        }
        if state.use_draft(&draft.heads, apply) {
            resource.succeeded();
        } else {
            resource.failed();
        }
    }
}

impl Dispatch2<ZwlrOutputConfigurationHeadV1, Wlwm> for ConfigHeadData {
    fn request(
        &self,
        _: &mut Wlwm,
        _: &Client,
        resource: &ZwlrOutputConfigurationHeadV1,
        request: config_head::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Wlwm>,
    ) {
        use config_head::{Error, Request};

        let mut wanted = lock(&self.0);
        let wanted = &mut *wanted;
        let settings = &mut wanted.settings;
        match request {
            Request::SetMode { mode } => match mode.data::<ModeData>() {
                Some(ModeData(name, mode)) if *name == settings.name => {
                    settings.mode = Some(mode.to_string());
                }
                _ => resource.post_error(Error::InvalidMode, "el modo es de otro monitor"),
            },
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                let sides = u16::try_from(width).ok().zip(u16::try_from(height).ok());
                match sides.filter(|(width, height)| *width > 0 && *height > 0 && refresh >= 0) {
                    Some((width, height)) => {
                        let refresh = (refresh > 0).then(|| f64::from(refresh) / 1000.0);
                        let mode = Mode {
                            width,
                            height,
                            refresh,
                        };
                        settings.mode = Some(mode.to_string());
                    }
                    None => resource.post_error(Error::InvalidCustomMode, "modo imposible"),
                }
            }
            Request::SetPosition { x, y } => settings.position = Some([x, y]),
            Request::SetTransform { transform } => match transform {
                WEnum::Value(Transform::Normal) => settings.rotation = 0,
                WEnum::Value(Transform::_90) => settings.rotation = 270,
                WEnum::Value(Transform::_180) => settings.rotation = 180,
                WEnum::Value(Transform::_270) => settings.rotation = 90,
                WEnum::Value(_) => wanted.impossible = true,
                WEnum::Unknown(_) => resource.post_error(Error::InvalidTransform, "giro desconocido"),
            },
            Request::SetScale { scale } if scale > 0.0 => settings.scale = scale,
            Request::SetScale { .. } => {
                resource.post_error(Error::InvalidScale, "la escala tiene que ser positiva");
            }
            Request::SetAdaptiveSync { state } => match state {
                WEnum::Value(state) => {
                    wanted.impossible |= state == head::AdaptiveSyncState::Enabled;
                }
                WEnum::Unknown(_) => {
                    resource.post_error(Error::InvalidAdaptiveSyncState, "estado desconocido");
                }
            },
            _ => {}
        }
    }
}
