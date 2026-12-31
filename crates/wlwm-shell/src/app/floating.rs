//! Notificaciones en la esquina, volumen y brillo en pantalla, y avisos propios.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use smithay_client_toolkit::{
    compositor::Region,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        client::protocol::wl_output::WlOutput,
    },
    shell::{WaylandSurface, wlr_layer::Layer},
};
use tracing::warn;
use wlwm_ui::Image;
use wlwm_xdg::matching;

use super::{App, panels::Content, system::Waiting};
use crate::setup;
use crate::{
    bus::{
        self,
        notify::{DEFAULT, Event, Notice, OWN, Reason, Request, Urgency},
        tray::Icon,
    },
    flyout::{Kind, Slider},
    i18n::filled,
    notices,
    system::Saved,
    worker::Start,
};

/// Notificaciones a la vez en la esquina.
const MAX_TOASTS: usize = 3;
/// Entre dos.
const GAP: i32 = 12;
/// Lo que se muestra una, como en Windows.
const SHOWN: Duration = Duration::from_secs(5);
/// Un programa no puede dejarla más que esto sin que sea urgente.
const LONGEST: Duration = Duration::from_secs(25);
/// Lo que espera de más si el puntero está encima.
const LINGER: Duration = Duration::from_secs(1);
/// Lo que se ven el volumen y el brillo.
const DISPLAY: Duration = Duration::from_millis(2000);

/// Hasta cuándo se ve algo que se va solo. `None`: hasta que lo cierren.
pub type Until = Option<Instant>;

/// Dónde está el error y cuál es, sin el recorte del archivo que va en el medio.
fn brief(error: &str) -> String {
    let mut lines = error.lines().map(str::trim).filter(|line| !line.is_empty());
    match (lines.next(), lines.next_back()) {
        (Some(place), Some(cause)) => format!("{place}: {cause}"),
        (place, _) => place.unwrap_or_default().to_owned(),
    }
}

impl App {
    pub fn notified(&mut self, event: Event) {
        match event {
            Event::Show(notice) => self.show_notice(*notice),
            Event::Close(id) => self.forget_notices(&[id]),
        }
    }

    fn show_notice(&mut self, notice: Notice) {
        let id = notice.id;
        let quiet = self.model.store.do_not_disturb && notice.urgency != Urgency::Critical && id < OWN;
        let timeout = match (notice.urgency, notice.timeout) {
            (Urgency::Critical, _) | (_, Some(Duration::ZERO)) => None,
            (_, Some(timeout)) => Some(timeout.clamp(LINGER, LONGEST)),
            (_, None) => Some(SHOWN),
        };
        let time = Self::now();
        let forgotten = self.model.system.save(Saved { notice, time });
        if !forgotten.is_empty() {
            self.close_toasts_of(&forgotten);
            self.tell_closed(forgotten, Reason::Expired);
        }
        let reading = self
            .flyout()
            .is_some_and(|flyout| matches!(flyout.kind, Kind::Center | Kind::Notices | Kind::Calendar));
        if !reading {
            self.model.system.unread = true;
        }
        let until = timeout.map(|timeout| Instant::now() + timeout);
        self.close_toasts_of(&[id]);
        if !quiet && !reading {
            self.show_toast(id, until);
        }
        self.redraw_all();
    }

    fn show_toast(&mut self, id: u32, until: Until) {
        let Some(output) = self.primary() else {
            return;
        };
        let toasts = |app: &Self| {
            let toasts = app.floating.iter().enumerate();
            let toasts = toasts.filter(|(_, popup)| matches!(popup.content, Content::Toast(..)));
            toasts.map(|(index, _)| index).collect::<Vec<_>>()
        };
        // La más vieja deja su lugar; sigue en el centro de actividades.
        let shown = toasts(self);
        if shown.len() >= MAX_TOASTS {
            self.floating.remove(shown[0]);
        }
        let metrics = self.model.skin.notification;
        let size = (metrics.width, metrics.content);
        let popup = self.popup(
            Content::Toast(id, until),
            &output,
            (0, 0),
            size,
            Layer::Top,
            false,
        );
        self.floating.push(popup);
        self.place_toasts();
        self.expire_later(until);
    }

    fn expire_later(&mut self, until: Until) {
        let Some(until) = until else {
            return;
        };
        let timer = Timer::from_deadline(until);
        let added = self.handle.insert_source(timer, |_, _, app| {
            app.expire();
            TimeoutAction::Drop
        });
        if let Err(error) = added {
            warn!(%error, "una notificación no se va a ir sola");
        }
    }

    /// Quita lo que ya cumplió su tiempo.
    fn expire(&mut self) {
        let now = Instant::now();
        let over = self.input.pointer_at.as_ref().map(|(surface, _)| surface.clone());
        let mut gone = Vec::new();
        let mut later = None;
        self.floating.retain_mut(|popup| {
            let hovered = over.as_ref() == Some(popup.panel.surface.wl_surface());
            match &mut popup.content {
                Content::Toast(_, Some(until)) if *until <= now && hovered => {
                    *until = now + LINGER;
                    later = Some(*until);
                    true
                }
                Content::Toast(id, Some(until)) if *until <= now => {
                    gone.push(*id);
                    false
                }
                Content::Display(_, until) => *until > now,
                _ => true,
            }
        });
        self.expire_later(later);
        // Las que no se guardan terminan acá.
        let notices = &self.model.system.notices;
        let passing = notices.iter().filter(|saved| saved.notice.transient);
        let passing: Vec<u32> = passing
            .map(|saved| saved.notice.id)
            .filter(|id| gone.contains(id))
            .collect();
        if !passing.is_empty() {
            self.dismiss(passing, Reason::Expired);
        }
        self.place_toasts();
    }

    /// Acomoda las notificaciones de abajo hacia arriba, la más nueva abajo.
    pub fn place_toasts(&mut self) {
        let metrics = self.model.skin.notification;
        let mut bottom: Option<i32> = None;
        for index in (0..self.floating.len()).rev() {
            let popup = &self.floating[index];
            let Content::Toast(id, _) = popup.content else {
                continue;
            };
            let output = popup.output.clone();
            let room = self.room(&output);
            self.model.images.set_scale(popup.panel.surface.scale());
            let height = self.toast(id).map_or(1, |(height, _)| height);
            // Arriba del panel que esté abierto, si queda lugar.
            let panels = self
                .popups
                .iter()
                .filter(|other| matches!(other.content, Content::Flyout(_)) && other.output == output);
            let top = panels.map(|panel| panel.origin.1 - GAP).min();
            let free = room.1 - metrics.bottom;
            let free = top.filter(|top| *top >= height).map_or(free, |top| top.min(free));
            let floor = bottom.unwrap_or(free);
            let origin = (room.0 - metrics.right - metrics.width, floor - height);
            bottom = Some(origin.1 - GAP);
            self.floating[index].place(origin, (metrics.width, height));
        }
    }

    pub fn toast(&mut self, id: u32) -> Option<(i32, wlwm_ui::Node<crate::view::Msg>)> {
        let notices = &self.model.system.notices;
        let notice = notices.iter().find(|saved| saved.notice.id == id)?.notice.clone();
        Some(notices::toast(&notice, &mut self.model.ctx(), &mut self.fonts))
    }

    fn close_toasts_of(&mut self, ids: &[u32]) {
        self.floating
            .retain(|popup| !matches!(popup.content, Content::Toast(id, _) if ids.contains(&id)));
        self.place_toasts();
    }

    pub fn close_toasts(&mut self) {
        self.floating
            .retain(|popup| !matches!(popup.content, Content::Toast(..)));
    }

    pub fn tell_closed(&self, ids: Vec<u32>, reason: Reason) {
        let ids: Vec<u32> = ids.into_iter().filter(|id| *id < OWN).collect();
        if !ids.is_empty() {
            self.bus.ask(bus::Request::Notify(Request::Closed(ids, reason)));
        }
    }

    pub fn dismiss(&mut self, ids: Vec<u32>, reason: Reason) {
        self.forget_notices(&ids);
        self.tell_closed(ids, reason);
    }

    fn forget_notices(&mut self, ids: &[u32]) {
        let system = &mut self.model.system;
        system.notices.retain(|saved| !ids.contains(&saved.notice.id));
        system.unread &= !system.notices.is_empty();
        self.close_toasts_of(ids);
        self.redraw_all();
    }

    fn notice(&self, id: u32) -> Option<&Notice> {
        let notices = &self.model.system.notices;
        notices
            .iter()
            .map(|saved| &saved.notice)
            .find(|notice| notice.id == id)
    }

    /// Tocar una notificación avisa al programa, o lo trae al frente si no lo pide.
    pub fn open_notice(&mut self, id: u32) {
        let Some(notice) = self.notice(id) else {
            return;
        };
        if let Some(path) = notice.file.clone() {
            self.forget_notices(&[id]);
            return self.launch(Start::Path(path));
        }
        if notice.clickable {
            return self.use_notice(id, DEFAULT.to_owned());
        }
        let name = notice.entry.clone().unwrap_or_else(|| notice.app.clone());
        let app = matching::find(&name, &self.model.catalog.apps);
        let task = app.and_then(|app| self.tasks.iter().find(|task| task.key == app));
        if let Some(window) = task.and_then(|task| task.windows.first()) {
            self.activate(window.id);
        }
        self.dismiss(vec![id], Reason::Dismissed);
    }

    pub fn use_notice(&mut self, id: u32, key: String) {
        let resident = self.notice(id).is_some_and(|notice| notice.resident);
        self.with_permission(Waiting::Notice(id, key, !resident));
        if resident {
            self.close_toasts_of(&[id]);
        } else {
            self.forget_notices(&[id]);
        }
    }

    /// Muestra un aviso de wlwm, en lugar del que tenga el mismo título.
    pub fn warn(&mut self, title: String, body: String) {
        self.unwarn(&title);
        let notice = self.own_notice(title, body);
        self.show_notice(notice);
    }

    /// Avisa que se guardó una captura de pantalla. Tocar el aviso la abre.
    pub fn show_captured(&mut self, path: PathBuf, picture: Image) {
        let texts = &self.model.texts.notices;
        let mut notice = self.own_notice(texts.captured.clone(), texts.captured_body.clone());
        notice.picture = Icon::Pixels(picture);
        notice.file = Some(path);
        self.show_notice(notice);
    }

    fn own_notice(&mut self, title: String, body: String) -> Notice {
        self.warnings = (self.warnings + 1) % (u32::MAX - OWN);
        Notice {
            id: OWN + self.warnings,
            app: "wlwm".into(),
            entry: None,
            title,
            body,
            icon: Icon::None,
            picture: Icon::None,
            urgency: Urgency::Normal,
            actions: Vec::new(),
            clickable: false,
            resident: false,
            transient: false,
            timeout: Some(LONGEST / 2),
            file: None,
        }
    }

    fn unwarn(&mut self, title: &str) {
        let notices = self.model.system.notices.iter().map(|saved| &saved.notice);
        let same = notices.filter(|notice| notice.id >= OWN && notice.title == title);
        let ids: Vec<u32> = same.map(|notice| notice.id).collect();
        if !ids.is_empty() {
            self.forget_notices(&ids);
        }
    }

    /// Lo que va pasando con las descargas del primer inicio.
    pub fn setup_event(&mut self, event: setup::Event) {
        let texts = self.model.texts.setup.clone();
        match event {
            setup::Event::Missing(names) => self.ask_to_install(names),
            setup::Event::Downloading => self.warn(texts.downloading, texts.downloading_body),
            setup::Event::Changed => {
                self.scan();
                self.dress_programs();
            }
            setup::Event::Ready => {
                self.unwarn(&texts.downloading);
                self.warn(texts.ready, texts.ready_body);
            }
            setup::Event::Failed => {
                self.unwarn(&texts.downloading);
                self.warn(texts.failed, texts.failed_body);
            }
        }
    }

    /// Cuadro con lo que falta instalar, en el medio de la pantalla.
    fn ask_to_install(&mut self, names: Vec<String>) {
        let Some(output) = self.current_output() else {
            return;
        };
        let room = self.room(&output);
        let size = setup::size(&names);
        let origin = ((room.0 - size.0) / 2, (room.1 - size.1) / 2);
        let popup = self.popup(
            Content::Missing(names),
            &output,
            origin,
            size,
            Layer::Overlay,
            false,
        );
        self.floating.push(popup);
    }

    /// La configuración tiene un error, o dejó de tenerlo.
    pub fn warn_config(&mut self, error: Option<String>) {
        let texts = &self.model.texts.notices;
        let title = texts.bad_config.clone();
        match error {
            Some(error) => self.warn(title, filled(&texts.bad_config_body, &[&brief(&error)])),
            None => self.unwarn(&title),
        }
    }

    pub fn warn_skin(&mut self, error: Option<String>) {
        let title = self.model.texts.notices.bad_skin.clone();
        match error {
            Some(error) => self.warn(title, error),
            None => self.unwarn(&title),
        }
    }

    pub fn warn_not_opened(&mut self, name: &str) {
        let texts = &self.model.texts.notices;
        let (title, body) = (filled(&texts.not_opened, &[name]), texts.not_opened_body.clone());
        self.warn(title, body);
    }

    pub fn warn_file_failed(&mut self, name: &str) {
        let texts = &self.model.texts.notices;
        let (title, body) = (
            filled(&texts.file_failed, &[name]),
            texts.file_failed_body.clone(),
        );
        self.warn(title, body);
    }

    /// Muestra el volumen o el brillo un momento.
    pub fn show_display(&mut self, slider: Slider) {
        let Some(output) = self.current_output().filter(|_| self.display(slider).is_some()) else {
            return;
        };
        let until = Instant::now() + DISPLAY;
        self.expire_later(Some(until));
        for popup in &mut self.floating {
            if let Content::Display(shown, end) = &mut popup.content {
                *shown = slider;
                *end = until;
                popup.panel.dirty = true;
                return;
            }
        }
        let metrics = self.model.skin.on_screen_display;
        let size = (metrics.width, metrics.height);
        let room = self.room(&output);
        let origin = if metrics.vertical {
            (metrics.margin, metrics.margin)
        } else {
            ((room.0 - size.0) / 2, room.1 - metrics.margin - size.1)
        };
        let content = Content::Display(slider, until);
        let popup = self.popup(content, &output, origin, size, Layer::Overlay, false);
        self.floating.push(popup);
    }

    pub fn refresh_display(&mut self) {
        for popup in &mut self.floating {
            popup.panel.dirty |= matches!(popup.content, Content::Display(..));
        }
    }

    /// El ícono que se arrastra, para seguir al puntero. No responde a nada.
    pub fn show_drag(&mut self, icon: Icon, output: &WlOutput) {
        let side = self.model.skin.tray.hidden_cell;
        let popup = self.popup(
            Content::Drag(icon),
            output,
            (-side, 0),
            (side, side),
            Layer::Overlay,
            false,
        );
        match Region::new(&self.compositor) {
            Ok(nothing) => popup
                .panel
                .layer
                .wl_surface()
                .set_input_region(Some(nothing.wl_region())),
            Err(error) => warn!(%error, "el ícono puede tapar lo que tiene debajo"),
        }
        self.floating.push(popup);
    }

    pub fn move_drag(&mut self, at: (i32, i32)) {
        for popup in &mut self.floating {
            if matches!(popup.content, Content::Drag(_)) {
                let size = popup.size;
                popup.place((at.0 - size.0 / 2, at.1 - size.1 / 2), size);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_errors_are_summed_up() {
        let error =
            "a.toml: TOML parse error at line 5, column 1\n  |\n5 | mode = 3\n  | ^^^^\nduplicate key\n";
        assert_eq!(
            brief(error),
            "a.toml: TOML parse error at line 5, column 1: duplicate key"
        );
        assert_eq!(brief("no se puede leer"), "no se puede leer");
        assert_eq!(brief(""), "");
    }
}
