//! Nombre e imagen de la cuenta de esta sesión.

use std::path::PathBuf;

use wlwm_system::account::Request;
use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    art::color,
    control::{Id, Ui, Value, label},
    data::Need,
    dialogs::{Chooser, Pages, missing},
    services,
    view::{Action, Answer, Cx},
};

/// Lo mismo que admite AccountsService.
const LONGEST: usize = 256;

pub struct Users {
    /// Lo que se escribió, si se tocó.
    name: Option<String>,
    picture: Option<PathBuf>,
    /// La imagen ya se mandó. El servicio la guarda siempre con el mismo nombre, así que se
    /// sigue mostrando el archivo elegido.
    sent: bool,
}

impl Users {
    pub fn new(cx: &mut Cx) -> Self {
        if cx.data.account.ready().is_some() {
            // Otro programa pudo haberla cambiado.
            cx.act(Action::Service(services::Request::Refresh(Need::Account)));
        }
        Self {
            name: None,
            picture: None,
            sent: false,
        }
    }

    fn new_name<'a>(&'a self, cx: &Cx) -> Option<&'a str> {
        let account = cx.data.account.ready()?;
        let name = self.name.as_deref()?.trim();
        (!name.is_empty() && name != account.name).then_some(name)
    }
}

impl Pages for Users {
    fn applet(&self) -> Applet {
        Applet::Users
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Account]
    }

    fn height(&self) -> u32 {
        330
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["users.account"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        let Some(account) = cx.data.account.ready() else {
            missing(ui, &cx.data.account, cx.t("users.asking"), cx.t("users.missing"));
            return;
        };
        ui.fill(Rect::new(23.0, 19.0, 52.0, 52.0), color::FIELD_BORDER);
        ui.fill(Rect::new(24.0, 20.0, 50.0, 50.0), color::WHITE);
        let path = self
            .picture
            .as_ref()
            .map_or(account.picture.clone().into(), |path| path.to_string_lossy());
        let picture = ui
            .icons
            .find(&[&path, "avatar-default", "system-users"], None, 48, ui.scale);
        ui.image(Rect::new(25.0, 21.0, 48.0, 48.0), picture);
        let shown = if account.name.is_empty() {
            &account.login
        } else {
            &account.name
        };
        let mut title = label(shown, color::BLACK);
        title.bold = true;
        ui.label(Rect::new(88.0, 26.0, 280.0, 15.0), title);
        let kind = if account.administrator {
            "users.administrator"
        } else {
            "users.limited"
        };
        ui.text(88.0, 44.0, 280.0, cx.t(kind));
        ui.group(15.0, 86.0, 354.0, 56.0, cx.t("users.name"));
        ui.field(
            "name",
            27.0,
            108.0,
            330.0,
            self.name.as_deref().unwrap_or(&account.name),
            false,
        );
        ui.group(15.0, 150.0, 354.0, 72.0, cx.t("users.picture"));
        ui.paragraph(27.0, 169.0, 220.0, 3, cx.t("users.picture_note"));
        ui.button("browse", 262.0, 180.0, 95.0, cx.t("users.browse"));
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        match (id.0, value) {
            ("name", Value::Text(text)) => {
                // El servicio no admite dos puntos ni saltos de renglón.
                let clean = text.chars().filter(|c| *c != ':' && !c.is_control());
                self.name = Some(clean.take(LONGEST).collect());
            }
            ("browse", _) => {
                let chooser = Chooser::new(cx.data.pictures.clone(), cx);
                cx.act(Action::Show(chooser));
            }
            _ => {}
        }
    }

    fn is_dirty(&self, cx: &Cx) -> bool {
        self.new_name(cx).is_some() || (self.picture.is_some() && !self.sent)
    }

    fn apply(&mut self, cx: &mut Cx) {
        if let Some(name) = self.new_name(cx) {
            let request = Request::Name(name.to_owned());
            cx.act(Action::Service(services::Request::Account(request)));
        }
        if let Some(path) = self.picture.as_ref().filter(|_| !self.sent) {
            let request = Request::Picture(path.to_string_lossy().into_owned());
            cx.act(Action::Service(services::Request::Account(request)));
            self.sent = true;
        }
    }

    fn answered(&mut self, answer: &Answer, _: &mut Cx) {
        if let Answer::Picture(path) = answer {
            self.picture = Some(path.clone());
            self.sent = false;
        }
    }
}
