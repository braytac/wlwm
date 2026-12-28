//! Globales de Wayland y los protocolos que casi no necesitan lógica propia.

use std::time::Duration;

use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    input::{SeatState, pointer::PointerHandle},
    reexports::{
        calloop::LoopHandle,
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeMode,
        wayland_server::{Client, DisplayHandle, Resource, protocol::wl_surface::WlSurface},
    },
    utils::{Clock, IsAlive, Logical, Monotonic, Point},
    wayland::{
        compositor::CompositorState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        fractional_scale::{FractionalScaleHandler, FractionalScaleManagerState},
        idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState},
        idle_notify::{IdleNotifierHandler, IdleNotifierState},
        input_method::InputMethodManagerState,
        output::OutputManagerState,
        pointer_constraints::{
            ConstraintRemove, PointerConstraintsHandler, PointerConstraintsState, with_pointer_constraint,
        },
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        selection::{
            data_device::DataDeviceState,
            ext_data_control as ext_control,
            primary_selection::{PrimarySelectionHandler, PrimarySelectionState},
            wlr_data_control as wlr_control,
        },
        shell::{
            kde::decoration::KdeDecorationState,
            wlr_layer::WlrLayerShellState,
            xdg::{XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
        single_pixel_buffer::SinglePixelBufferState,
        text_input::TextInputManagerState,
        viewporter::ViewporterState,
        virtual_keyboard::VirtualKeyboardManagerState,
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xwayland_keyboard_grab::XWaylandKeyboardGrabState,
        xwayland_shell::XWaylandShellState,
    },
};
use tracing::debug;

use crate::{
    Wlwm, capture::CaptureState, foreign::ForeignState, lock::LockState, output_management::ManagementState,
    preview::PreviewState, state::Under, window,
};

/// Validez de un permiso de activación.
const TOKEN_LIFETIME: Duration = Duration::from_secs(10);

/// Programas que pueden traer su propia ventana al frente sin un permiso válido.
///
/// pcmanfm abre las carpetas en la ventana que ya tiene y no le pasa el permiso que recibió, o no
/// recibe ninguno si lo llaman desde una terminal. Solo pide el foco cuando el usuario abre algo.
const SELF_RAISING: [&str; 1] = ["pcmanfm"];

/// Marca de un permiso que no salió de una acción reciente del usuario.
struct Unproven;

pub struct Protocols {
    pub compositor: CompositorState,
    pub xdg_shell: XdgShellState,
    pub layer_shell: WlrLayerShellState,
    pub kde_decoration: KdeDecorationState,
    pub foreign: ForeignState,
    pub previews: PreviewState,
    pub capture: CaptureState,
    pub management: ManagementState,
    pub shm: ShmState,
    pub dmabuf: DmabufState,
    pub seat: SeatState<Wlwm>,
    pub data_device: DataDeviceState,
    pub primary_selection: PrimarySelectionState,
    pub ext_data_control: ext_control::DataControlState,
    pub wlr_data_control: wlr_control::DataControlState,
    pub activation: XdgActivationState,
    pub xwayland_shell: XWaylandShellState,
    pub lock: LockState,
    pub idle_notifier: IdleNotifierState<Wlwm>,
    /// Superficies que piden que la pantalla no se apague.
    pub idle_inhibitors: Vec<WlSurface>,
}

impl Protocols {
    pub fn new(
        display: &DisplayHandle,
        loop_handle: &LoopHandle<'static, Wlwm>,
        seat: SeatState<Wlwm>,
    ) -> Self {
        // Estos no guardan nada que haga falta después: el global vive en el servidor.
        XdgDecorationState::new::<Wlwm>(display);
        // Solo los ve Xwayland.
        XWaylandKeyboardGrabState::new::<Wlwm>(display);
        OutputManagerState::new_with_xdg_output::<Wlwm>(display);
        ViewporterState::new::<Wlwm>(display);
        FractionalScaleManagerState::new::<Wlwm>(display);
        SinglePixelBufferState::new::<Wlwm>(display);
        CursorShapeManagerState::new::<Wlwm>(display);
        RelativePointerManagerState::new::<Wlwm>(display);
        PointerConstraintsState::new::<Wlwm>(display);
        IdleInhibitManagerState::new::<Wlwm>(display);
        TextInputManagerState::new::<Wlwm>(display);
        InputMethodManagerState::new::<Wlwm, _>(display, |_| true);
        VirtualKeyboardManagerState::new::<Wlwm, _>(display, |_| true);
        PresentationState::new::<Wlwm>(display, Clock::<Monotonic>::new().id() as u32);

        let primary_selection = PrimarySelectionState::new::<Wlwm>(display);
        Self {
            compositor: CompositorState::new_v6::<Wlwm>(display),
            xdg_shell: XdgShellState::new::<Wlwm>(display),
            layer_shell: WlrLayerShellState::new::<Wlwm>(display),
            kde_decoration: KdeDecorationState::new::<Wlwm>(display, KdeMode::Server),
            foreign: ForeignState::new(display),
            previews: PreviewState::new(display),
            capture: CaptureState::new(display),
            management: ManagementState::new(display),
            shm: ShmState::new::<Wlwm>(display, vec![]),
            dmabuf: DmabufState::new(),
            seat,
            data_device: DataDeviceState::new::<Wlwm>(display),
            ext_data_control: ext_control::DataControlState::new::<Wlwm, _>(
                display,
                Some(&primary_selection),
                |_| true,
            ),
            wlr_data_control: wlr_control::DataControlState::new::<Wlwm, _>(
                display,
                Some(&primary_selection),
                |_| true,
            ),
            primary_selection,
            activation: XdgActivationState::new::<Wlwm>(display),
            xwayland_shell: XWaylandShellState::new::<Wlwm>(display),
            lock: LockState::new(display),
            idle_notifier: IdleNotifierState::new(display, loop_handle.clone()),
            idle_inhibitors: Vec::new(),
        }
    }
}

impl DmabufHandler for Wlwm {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.protocols.dmabuf
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        let usable = self
            .with_backend(|backend, _| backend.import_dmabuf(&dmabuf))
            .unwrap_or(false);
        if usable {
            if let Err(error) = notifier.successful::<Self>() {
                debug!(%error, "el cliente se fue antes de recibir su búfer");
            }
        } else {
            notifier.failed();
        }
    }
}

/// La escala la manda `update_scales` en cuanto se sabe en qué monitor está la superficie.
impl FractionalScaleHandler for Wlwm {}

impl smithay::input::tablet::TabletSeatHandler for Wlwm {
    type ToolFocus = WlSurface;
}

impl PrimarySelectionHandler for Wlwm {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.protocols.primary_selection
    }
}

impl ext_control::DataControlHandler for Wlwm {
    fn data_control_state(&mut self) -> &mut ext_control::DataControlState {
        &mut self.protocols.ext_data_control
    }
}

impl wlr_control::DataControlHandler for Wlwm {
    fn data_control_state(&mut self) -> &mut wlr_control::DataControlState {
        &mut self.protocols.wlr_data_control
    }
}

impl XdgActivationHandler for Wlwm {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// Solo vale el permiso de quien recibió la última pulsación: así una ventana no le roba
    /// el foco a otra.
    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let last_enter = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.last_enter());
        let proven = matches!((data.serial, last_enter), (Some((serial, _)), Some(last_enter))
            if serial.is_no_older_than(&last_enter));
        if !proven {
            // Se decide al usarlo, cuando se sabe para qué ventana es.
            self.drop_old_tokens();
            data.user_data.insert_if_missing_threadsafe(|| Unproven);
        }
        true
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.protocols.activation.remove_token(&token);
        self.drop_old_tokens();
        if token_data.timestamp.elapsed() < TOKEN_LIFETIME
            && let Some(window) = self.window_for(&surface).cloned()
            && (token_data.user_data.get::<Unproven>().is_none()
                || SELF_RAISING.contains(&window::names(&window).1.as_str()))
        {
            self.activate(&window);
        }
    }
}

impl IdleNotifierHandler for Wlwm {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.protocols.idle_notifier
    }
}

impl IdleInhibitHandler for Wlwm {
    fn inhibit(&mut self, surface: WlSurface) {
        self.protocols.idle_inhibitors.push(surface);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.protocols.idle_inhibitors.retain(|other| *other != surface);
    }
}

impl Wlwm {
    fn drop_old_tokens(&mut self) {
        self.protocols
            .activation
            .retain_tokens(|_, data| data.timestamp.elapsed() < TOKEN_LIFETIME);
    }

    /// El protocolo solo cuenta a quien está a la vista.
    pub(crate) fn update_idle_inhibition(&mut self) {
        self.protocols.idle_inhibitors.retain(IsAlive::alive);
        let inhibited = self.protocols.idle_inhibitors.iter().any(|surface| {
            self.layer_for(surface).is_some() || self.window_for(surface).is_some_and(|w| self.is_shown(w))
        });
        self.protocols.idle_notifier.set_is_inhibited(inhibited);
    }

    pub(crate) fn notify_activity(&mut self) {
        self.turn_screens_on();
        let seat = self.seat.clone();
        self.protocols.idle_notifier.notify_activity(&seat);
    }

    /// Activa el bloqueo o confinamiento del puntero que haya pedido la superficie enfocada.
    pub(crate) fn activate_constraint(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let location = pointer.current_location();
        let Under::Window(window, surface, origin) = self.under(location) else {
            return;
        };
        if self.active.as_ref() != Some(&window) || pointer.is_grabbed() {
            return;
        }
        with_pointer_constraint(&surface, &pointer, |constraint| {
            if let Some(constraint) = constraint
                && !constraint.is_active()
                && constraint
                    .region()
                    .is_none_or(|region| region.contains((location - origin).to_i32_round()))
            {
                constraint.activate();
            }
        });
    }
}

impl PointerConstraintsHandler for Wlwm {
    fn new_constraint(&mut self, _surface: &WlSurface, _pointer: &PointerHandle<Self>) {
        self.activate_constraint();
    }

    fn remove_constraint(
        &mut self,
        _surface: &WlSurface,
        _pointer: &PointerHandle<Self>,
        _remove: ConstraintRemove,
    ) {
    }

    /// El cliente propone dónde dejar el puntero cuando lo suelte.
    fn cursor_position_hint(
        &mut self,
        surface: &WlSurface,
        pointer: &PointerHandle<Self>,
        location: Point<f64, Logical>,
    ) {
        let active = with_pointer_constraint(surface, pointer, |constraint| {
            constraint.is_some_and(|constraint| constraint.is_active())
        });
        let Under::Window(_, under, origin) = self.under(pointer.current_location()) else {
            return;
        };
        if active && under == *surface {
            let target = origin + location;
            // No puede sacar el puntero de su propia superficie.
            if matches!(self.under(target), Under::Window(_, other, _) if other == *surface) {
                pointer.set_location(target);
            }
        }
    }
}

/// Cliente dueño de una superficie.
pub(crate) fn client_of(display: &DisplayHandle, surface: Option<&WlSurface>) -> Option<Client> {
    display.get_client(surface?.id()).ok()
}
