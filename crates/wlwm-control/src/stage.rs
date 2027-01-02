//! Usa una ventana en las pruebas, con las mismas teclas y clics que llegan del compositor.

use smithay_client_toolkit::seat::keyboard::Keysym;
use wlwm_config::Config;
use wlwm_ui::{Fonts, Image, Region, Scene};

use crate::{
    app::{compose, fonts},
    applets::Applet,
    control::{Id, Kind, List, Ui, Value},
    data::Data,
    frame,
    i18n::Texts,
    icons::Icons,
    toolkit::{Modifiers, Toolkit},
    view::{Action, Cx, View},
};

pub struct Stage {
    pub config: Config,
    pub data: Data,
    pub texts: Texts,
    pub view: Box<dyn View>,
    /// Lo que pidió la ventana.
    pub actions: Vec<Action>,
    toolkit: Toolkit,
    size: (u32, u32),
    fonts: Fonts,
    icons: Icons,
}

impl Stage {
    pub fn new(view: Box<dyn View>, data: Data, texts: Texts) -> Self {
        let mut toolkit = Toolkit::default();
        toolkit.set_active(true);
        let mut stage = Self {
            config: Config::default(),
            data,
            texts,
            size: frame::size(view.as_ref()),
            view,
            actions: Vec::new(),
            toolkit,
            fonts: Fonts::new(&fonts()),
            icons: Icons::default(),
        };
        stage.scene();
        stage
    }

    pub fn applet(applet: Applet, data: Data, texts: Texts) -> Self {
        let config = Config::default();
        let view = applet.open(&mut Cx::new(&config, &data, &texts));
        Self::new(view, data, texts)
    }

    /// Dibuja, y con eso los controles quedan al día.
    fn scene(&mut self) -> Scene<()> {
        let size = (self.size.0 as f32, self.size.1 as f32);
        let cx = Cx::new(&self.config, &self.data, &self.texts);
        let mut ui = Ui::new(&mut self.fonts, &mut self.icons, 1.0);
        let root = compose(self.view.as_mut(), &mut self.toolkit, size, &cx, &mut ui);
        Scene::new(root, size, &mut self.fonts, None)
    }

    /// Los píxeles, con un cuadrado donde va cada ícono.
    pub fn draw(&mut self) -> (Vec<u8>, (u32, u32)) {
        self.scene();
        for wanted in self.icons.take_asked() {
            let square = [0xe0, 0x70, 0x20, 0xff].repeat((wanted.pixels * wanted.pixels) as usize);
            let image = Image::from_rgba(square, wanted.pixels, wanted.pixels);
            self.icons.arrived(wanted, image);
        }
        let scene = self.scene();
        let region = Region::new(0, 0, self.size.0 as i32, self.size.1 as i32);
        let canvas = scene.draw(region, 1.0, &mut self.fonts).unwrap();
        // `wl_shm` lleva los canales al revés.
        let pixels = canvas.data().as_chunks::<4>().0.iter();
        (pixels.flat_map(|p| [p[2], p[1], p[0], p[3]]).collect(), self.size)
    }

    /// Llegó algo a `data`.
    pub fn refresh(&mut self) {
        let mut cx = Cx::new(&self.config, &self.data, &self.texts);
        self.view.changed(&mut cx);
        self.actions.extend(cx.actions);
        self.scene();
    }

    fn deliver(&mut self, events: Vec<(Id, Value)>) {
        for (id, value) in events {
            let mut cx = Cx::new(&self.config, &self.data, &self.texts);
            self.view.event(id, value, &mut cx);
            for action in cx.actions {
                if let Action::Configure(config) = &action {
                    self.config = Config::clone(config);
                }
                self.actions.push(action);
            }
            let mut cx = Cx::new(&self.config, &self.data, &self.texts);
            self.view.changed(&mut cx);
            self.actions.extend(cx.actions);
        }
        self.scene();
    }

    pub fn key(&mut self, key: Keysym) {
        self.key_with(key, Modifiers::default());
    }

    pub fn key_with(&mut self, key: Keysym, modifiers: Modifiers) {
        let events = self.toolkit.key(key, None, modifiers);
        self.deliver(events);
    }

    pub fn typed(&mut self, text: &str) {
        for letter in text.chars() {
            let key = Keysym::from_char(letter);
            let events = self
                .toolkit
                .key(key, Some(&letter.to_string()), Modifiers::default());
            self.deliver(events);
        }
    }

    pub fn click(&mut self, x: f32, y: f32) {
        let events = self.toolkit.motion(Some((x, y)));
        self.deliver(events);
        let events = self.toolkit.pressed(&mut self.fonts);
        self.deliver(events);
        let events = self.toolkit.released();
        self.deliver(events);
    }

    /// Clic en el medio de un control.
    pub fn rect(&self, id: &'static str) -> wlwm_ui::Rect {
        self.toolkit.control(id).rect
    }

    pub fn click_on(&mut self, id: impl Into<Id>) {
        let rect = self.toolkit.control(id).rect;
        self.click(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    }

    /// Avanza con Tab hasta un control.
    pub fn tab_to(&mut self, id: &'static str) {
        self.tab_until(|focus| focus.0 == id);
    }

    /// Lo mismo, hasta uno de varios con el mismo nombre.
    pub fn tab_to_id(&mut self, id: Id) {
        self.tab_until(|focus| focus == id);
    }

    fn tab_until(&mut self, found: impl Fn(Id) -> bool) {
        for _ in 0..60 {
            if self.toolkit.focused().is_some_and(&found) {
                return;
            }
            self.key(Keysym::Tab);
        }
        panic!("con Tab no se llega");
    }

    /// Le contesta un cuadro que abrió la ventana.
    pub fn answer(&mut self, answer: &crate::view::Answer) {
        let mut cx = Cx::new(&self.config, &self.data, &self.texts);
        self.view.answered(answer, &mut cx);
        self.actions.extend(cx.actions);
        self.refresh();
    }

    /// Deja el puntero quieto en un lugar, y dice si aparece un texto al lado.
    pub fn hover(&mut self, x: f32, y: f32) -> Option<String> {
        let events = self.toolkit.motion(Some((x, y)));
        self.deliver(events);
        let mut ui = Ui::new(&mut self.fonts, &mut self.icons, 1.0);
        self.toolkit.tip_text(&mut ui)
    }

    pub fn is_enabled(&self, id: &'static str) -> bool {
        self.toolkit.control(id).enabled
    }

    pub fn list(&self, id: &'static str) -> &List {
        match &self.toolkit.control(id).kind {
            Kind::List(list) => list,
            _ => panic!("{id} no es una lista"),
        }
    }

    /// Controles que se pueden usar, pero a los que el teclado no llega.
    pub fn unreachable(&mut self) -> Vec<Id> {
        let mut reached = Vec::new();
        for _ in 0..60 {
            reached.extend(self.toolkit.focused());
            self.key(Keysym::Tab);
        }
        let grouped = |kind: &Kind| matches!(kind, Kind::Radio { .. } | Kind::Tab { .. });
        self.toolkit
            .usable()
            .filter(|control| !reached.contains(&control.id) && !grouped(&control.kind))
            .map(|control| control.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::{Found, Layout},
        dialogs::KeepScreens,
        panel::Panel,
        services,
        view::Answer,
    };

    fn applet(applet: Applet, data: Data) -> Stage {
        Stage::applet(applet, data, Texts::new(false))
    }

    fn layouts() -> Data {
        let layout = |id: &str, name: &str| Layout {
            layout: id.into(),
            variant: String::new(),
            name: name.into(),
        };
        Data {
            layouts: Found::Ready(vec![
                layout("de", "German"),
                layout("ro", "Romanian"),
                layout("ru", "Russian"),
                layout("us", "English (US)"),
            ]),
            ..Data::default()
        }
    }

    #[test]
    fn a_change_waits_for_apply() {
        let mut stage = applet(Applet::Mouse, Data::default());
        assert!(!stage.is_enabled("apply"));
        stage.tab_to("swap");
        stage.key(Keysym::space);
        assert!(!stage.config.mouse.left_handed && stage.is_enabled("apply"));
        stage.click_on("apply");
        assert!(stage.config.mouse.left_handed && !stage.is_enabled("apply"));
    }

    #[test]
    fn the_start_menu_can_list_every_program() {
        use wlwm_config::ProgramList;
        let mut stage = applet(Applet::Taskbar, Data::default());
        stage.key_with(
            Keysym::Tab,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
        assert!(!stage.is_enabled("apply"));
        stage.click_on(Id("programs", 0));
        assert_eq!(stage.config.start_menu.programs, ProgramList::Categories);
        stage.click_on("apply");
        assert_eq!(stage.config.start_menu.programs, ProgramList::All);
    }

    #[test]
    fn recent_items_are_hidden_until_asked() {
        let mut stage = applet(Applet::Taskbar, Data::default());
        stage.click_on(Id("tab", 1));
        stage.click_on("clear_recent");
        let asked = |action: &Action| matches!(action, Action::Ask(crate::worker::Request::ClearRecent));
        assert!(stage.actions.iter().any(asked) && !stage.is_enabled("clear_recent"));
        // Borrar la lista no es un cambio de la configuración.
        assert!(!stage.is_enabled("apply") && !stage.config.start_menu.recent);
        stage.click_on("recent");
        stage.click_on("ok");
        assert!(stage.config.start_menu.recent);
    }

    #[test]
    fn enter_accepts_and_escape_discards() {
        for (key, saved) in [(Keysym::Return, true), (Keysym::Escape, false)] {
            let mut stage = applet(Applet::Mouse, Data::default());
            stage.click_on("swap");
            stage.key(key);
            assert_eq!(stage.config.mouse.left_handed, saved);
            assert!(matches!(stage.actions.last(), Some(Action::Close)));
        }
    }

    #[test]
    fn typing_finds_a_layout() {
        let mut stage = applet(Applet::Keyboard, layouts());
        stage.key_with(
            Keysym::Tab,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
        for open in [false, true] {
            stage.tab_to("known");
            if open {
                stage.key(Keysym::F4);
            }
            stage.typed(if open { "ro" } else { "ru" });
            if open {
                stage.key(Keysym::Return);
            }
            stage.tab_to("add");
            stage.key(Keysym::space);
        }
        stage.click_on("apply");
        assert_eq!(stage.config.keyboard.layout, "us,ru,ro");
    }

    #[test]
    fn unanswered_screens_go_back() {
        let ask = || Stage::new(Box::new(KeepScreens::new()), Data::default(), Texts::new(false));
        // Intro y Escape son lo seguro.
        for key in [Keysym::Return, Keysym::Escape] {
            let mut stage = ask();
            stage.key(key);
            let answer = stage.actions.first();
            assert!(matches!(answer, Some(Action::Answer(Answer::KeepScreens(false)))));
        }
        let mut stage = ask();
        stage.tab_to("keep");
        stage.key(Keysym::Return);
        let answer = stage.actions.first();
        assert!(matches!(answer, Some(Action::Answer(Answer::KeepScreens(true)))));
    }

    #[test]
    fn turning_a_monitor_is_tried_first() {
        let output = |name: &str, x| wlwm_ipc::Output {
            settings: wlwm_ipc::OutputSettings {
                name: name.into(),
                enabled: true,
                mode: Some("1920x1080@60".into()),
                scale: 1.0,
                rotation: 0,
                position: Some([x, 0]),
            },
            modes: vec!["1920x1080@60".into()],
            size: (1920, 1080),
        };
        let data = Data {
            outputs: Found::Ready(vec![output("A", 0), output("B", 1920)]),
            ..Data::default()
        };
        let mut stage = applet(Applet::Display, data);
        stage.click_on(Id("tab", 2));
        stage.tab_to("rotation");
        stage.key(Keysym::Down);
        stage.click_on("ok");
        let tried = stage.actions.iter().find_map(|action| match action {
            Action::Compositor(wlwm_ipc::Request::TryOutputs(outputs)) => Some(outputs),
            _ => None,
        });
        let tried: Vec<_> = tried
            .unwrap()
            .iter()
            .map(|output| (output.rotation, output.position))
            .collect();
        // El de al lado se corre para seguir pegado.
        assert_eq!(tried, [(90, Some([0, 0])), (0, Some([1080, 0]))]);
        assert_eq!(stage.config.outputs, []);
    }

    #[test]
    fn changing_who_draws_asks_to_sign_in_again() {
        let now = |mode: &str| Data {
            render: Found::Ready(wlwm_ipc::Render {
                mode: mode.into(),
                software: false,
                driver: String::new(),
            }),
            ..Data::default()
        };
        // Volver a lo que ya usa esta sesión no pide nada.
        for (running, asks) in [("auto", true), ("cpu", false)] {
            let mut stage = applet(Applet::Display, now(running));
            stage.click_on(Id("tab", 3));
            stage.click_on(Id("render", 1));
            stage.click_on("ok");
            assert_eq!(stage.config.render, wlwm_config::Render::Cpu);
            let notice = stage.actions.iter().find_map(|action| match action {
                Action::Show(view) => Some(view.outlives_parent()),
                _ => None,
            });
            assert_eq!(notice, asks.then_some(true), "{running}");
        }
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        for applet in Applet::ALL {
            let mut stage = self::applet(applet, layouts());
            assert_eq!(stage.unreachable(), [], "{applet:?}");
        }
        for classic in [false, true] {
            let texts = Texts::new(false);
            let panel = Panel::new(classic, &texts);
            let mut stage = Stage::new(Box::new(panel), Data::default(), texts);
            assert_eq!(stage.unreachable(), [], "clásica: {classic}");
        }
    }

    #[test]
    fn missing_services_are_not_changes() {
        assert!(!services::Request::Start(crate::data::Need::Clock).is_change());
        assert!(services::Request::Clock(Vec::new()).is_change());
    }
}
