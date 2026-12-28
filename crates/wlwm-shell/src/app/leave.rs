//! Cerrar sesión, reiniciar y apagar: primero se cierran las ventanas, por si falta guardar algo.

use std::time::Duration;

use smithay_client_toolkit::{
    reexports::calloop::timer::{TimeoutAction, Timer},
    shell::wlr_layer::Layer,
};
use tracing::error;
use wlwm_ipc::Request;
use wlwm_ui::{Label, Node};

use super::{App, panels::Content};
use crate::{
    bus::{self, power::Power},
    images::Symbol,
    run::{button, window},
    view::{Ctx, Msg, text},
};

/// Lo que tienen los programas para cerrarse antes de preguntar.
const PATIENCE: Duration = Duration::from_secs(4);
const SIZE: (i32, i32) = (420, 172);
/// Nombres de ventanas que entran en el cuadro.
const NAMES: usize = 3;

/// Lo que se va a hacer cuando no queden ventanas.
#[derive(Default)]
pub struct Leaving {
    power: Option<Power>,
    /// Distingue un pedido de otro que se canceló.
    turn: u32,
}

impl App {
    /// Pide cerrar todas las ventanas y después hace `power`.
    pub fn leave(&mut self, power: Power) {
        self.close_popups();
        if power == Power::Suspend {
            return self.bus.ask(bus::Request::Power(power));
        }
        self.stay();
        self.leaving.power = Some(power);
        self.leaving.turn += 1;
        let turn = self.leaving.turn;
        self.toplevels.close_all();
        self.check_leaving();
        if self.leaving.power.is_none() {
            return;
        }
        let timer = Timer::from_duration(PATIENCE);
        let added = self.handle.insert_source(timer, move |_, _, app| {
            if app.leaving.turn == turn && app.leaving.power.is_some() {
                app.ask_to_leave();
            }
            TimeoutAction::Drop
        });
        if let Err(error) = added {
            error!(%error, "no se puede esperar a las ventanas");
            self.ask_to_leave();
        }
    }

    /// Sigue si ya no quedan ventanas.
    pub fn check_leaving(&mut self) {
        if self.leaving.power.is_some() && self.toplevels.titles().is_empty() {
            self.leave_now();
        }
    }

    /// Cierra aunque queden ventanas.
    pub fn leave_now(&mut self) {
        match self.leaving.power {
            Some(Power::SignOut) => self.tell(&Request::Quit),
            Some(power) => self.bus.ask(bus::Request::Power(power)),
            None => {}
        }
        self.stay();
    }

    /// Cancela.
    pub fn stay(&mut self) {
        self.leaving.power = None;
        self.floating
            .retain(|popup| !matches!(popup.content, Content::Leaving(_)));
    }

    fn ask_to_leave(&mut self) {
        let (Some(power), Some(output)) = (self.leaving.power, self.current_output()) else {
            return;
        };
        let room = self.room(&output);
        let origin = ((room.0 - SIZE.0) / 2, (room.1 - SIZE.1) / 2);
        // No toma el teclado: puede haber un programa preguntando si guarda.
        let content = Content::Leaving(power);
        let popup = self.popup(content, &output, origin, SIZE, Layer::Overlay, false);
        self.floating.push(popup);
    }

    /// Las ventanas que quedan pueden cambiar mientras se pregunta.
    pub fn refresh_leaving(&mut self) {
        self.check_leaving();
        for popup in &mut self.floating {
            popup.panel.dirty |= matches!(popup.content, Content::Leaving(_));
        }
    }
}

pub fn view(power: Power, titles: &[String], ctx: &mut Ctx) -> Node<Msg> {
    let colors = ctx.skin.colors;
    let texts = &ctx.texts.leave;
    let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
    let (title, anyway) = match power {
        Power::Restart => (&ctx.texts.power.restart, &texts.restart),
        Power::ShutDown => (&ctx.texts.power.shut_down, &texts.shut_down),
        _ => (&ctx.texts.power.sign_out, &texts.sign_out),
    };
    let mut names = titles.iter().take(NAMES).cloned().collect::<Vec<_>>();
    if titles.len() > NAMES {
        names.push(texts.more.replace("{}", &(titles.len() - NAMES).to_string()));
    }
    let label = |content: &str| Label::new(content, colors.panel_text);
    let icon = ctx.symbol(Symbol::Warning, 32, colors.accent);
    let anyway = button(ctx, anyway, 160.0, colors.accent, Msg::Leave(true));
    let cancel = button(ctx, &texts.cancel, 80.0, colors.panel_border, Msg::Leave(false));
    let mut children = vec![
        ((14.0, 44.0), icon),
        ((60.0, 42.0), text(label(&texts.open), width - 76.0, 18.0)),
        ((width - 268.0, height - 38.0), anyway),
        ((width - 98.0, height - 38.0), cancel),
    ];
    for (index, name) in names.iter().enumerate() {
        let y = 62.0 + 17.0 * index as f32;
        children.push(((60.0, y), text(label(name), width - 76.0, 17.0)));
    }
    window(ctx, title, SIZE, Msg::Leave(false), children)
}
