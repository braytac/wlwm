//! Miniaturas y nombres que aparecen al dejar el puntero sobre la barra.

use std::time::Duration;

use jiff::ZonedDateTime;
use smithay_client_toolkit::reexports::{
    calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    client::protocol::wl_output::WlOutput,
};

use super::{App, panels::Content};
use crate::{i18n::Texts, preview::Hover, tray, view::Msg};

const SHOW: Duration = Duration::from_millis(400);
/// Alcanza para pasar del botón a la miniatura.
const HIDE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Hovering {
    /// Botón bajo el puntero.
    target: Option<(WlOutput, Msg)>,
    timer: Option<RegistrationToken>,
}

impl App {
    fn hover_shown(&self) -> bool {
        self.popups
            .iter()
            .any(|popup| matches!(popup.content, Content::Hover(_)))
    }

    /// El puntero está sobre `target`, en una barra.
    pub fn hover(&mut self, target: Option<(WlOutput, Msg)>) {
        if self.hovering.target == target {
            return;
        }
        self.hovering.target = target;
        let shown = self.hover_shown();
        // Con un menú abierto no molestan.
        if self.popups.len() > usize::from(shown) {
            return;
        }
        match &self.hovering.target {
            Some(_) if shown => self.show_hover(),
            Some(_) => self.hover_later(SHOW),
            None => self.hover_later(HIDE),
        }
    }

    fn hover_later(&mut self, delay: Duration) {
        self.cancel_hover();
        self.hovering.timer = self
            .handle
            .insert_source(Timer::from_duration(delay), |_, _, app| {
                app.hovering.timer = None;
                if app.hovering.target.is_some() {
                    app.show_hover();
                } else {
                    app.close_hover_popup();
                }
                TimeoutAction::Drop
            })
            .ok();
    }

    fn cancel_hover(&mut self) {
        if let Some(timer) = self.hovering.timer.take() {
            self.handle.remove(timer);
        }
    }

    /// El puntero llegó a las miniaturas, o salió de ellas.
    pub fn over_hover(&mut self, inside: bool) {
        if inside {
            self.cancel_hover();
        } else {
            self.hovering.target = None;
            self.hover_later(HIDE);
        }
    }

    /// Olvida el botón hasta que el puntero vaya a otro.
    pub fn stop_hovering(&mut self) {
        self.cancel_hover();
        self.close_hover_popup();
    }

    pub fn show_hover(&mut self) {
        self.cancel_hover();
        let Some((output, msg)) = self.hovering.target.clone() else {
            return;
        };
        let texts = &self.model.texts.bar;
        let hover = match &msg {
            Msg::ToggleStart => Hover::Tip(texts.start.clone()),
            Msg::Search => Hover::Tip(texts.search.clone()),
            Msg::TaskView => Hover::Tip(texts.task_view.clone()),
            Msg::ShowDesktop => Hover::Tip(texts.show_desktop.clone()),
            Msg::Task(key) => match self.task(key) {
                Some(task) if !task.windows.is_empty() => Hover::Task(task),
                Some(task) => {
                    let entry = self.model.catalog.apps.get(&task.key);
                    Hover::Tip(entry.map_or(task.key, |entry| entry.name.clone()))
                }
                None => return,
            },
            msg => {
                let date = |texts: &Texts| texts.long_date(ZonedDateTime::now().date(), true);
                match tray::tip(msg, &self.model.ctx(), date) {
                    Some(tip) if !tip.is_empty() => Hover::Tip(tip),
                    _ => return,
                }
            }
        };
        let place = self
            .bars
            .iter()
            .find(|bar| bar.output == output)
            .and_then(|bar| bar.panel.surface.scene().place_of(&msg));
        if let Some(place) = place {
            self.show_hover_popup(hover, &output, place.x + place.width / 2.0);
        }
    }

    /// Cambiaron las ventanas mientras se mostraban.
    pub fn refresh_hover(&mut self) {
        let shown = self.popups.iter().find_map(|popup| match &popup.content {
            Content::Hover(Hover::Task(task)) => {
                let center = popup.origin.0 as f32 + popup.size.0 as f32 / 2.0;
                Some((task.clone(), popup.output.clone(), center))
            }
            _ => None,
        });
        let Some((old, output, center)) = shown else {
            return;
        };
        match self.task(&old.key) {
            Some(task) if task == old => {}
            Some(task) if !task.windows.is_empty() => {
                self.show_hover_popup(Hover::Task(task), &output, center);
            }
            _ => self.close_hover_popup(),
        }
    }
}
