//! Lo que tiene en común todo lo que se muestra en una ventana.

use std::{path::PathBuf, time::Duration};

use wlwm_config::Config;
use wlwm_system::audio;

use crate::{
    applets::Applet,
    control::{Id, Ui, Value},
    data::{Data, Need},
    i18n::Texts,
    services,
    unit_items::Scope,
    units, worker,
};

/// Lo que una ventana puede mirar y pedir.
pub struct Cx<'a> {
    pub config: &'a Config,
    pub data: &'a Data,
    pub texts: &'a Texts,
    /// Lo que se hace al terminar de atender el evento.
    pub actions: Vec<Action>,
}

impl<'a> Cx<'a> {
    pub fn new(config: &'a Config, data: &'a Data, texts: &'a Texts) -> Self {
        Self {
            config,
            data,
            texts,
            actions: Vec::new(),
        }
    }

    pub fn t(&self, name: &'a str) -> &'a str {
        self.texts.get(name)
    }

    pub fn act(&mut self, action: Action) {
        self.actions.push(action);
    }

    /// Guarda la configuración con un cambio.
    pub fn configure(&mut self, change: impl FnOnce(&mut Config)) {
        let mut config = self.config.clone();
        // Varios cambios del mismo evento se suman.
        if let Some(Action::Configure(last)) = self
            .actions
            .iter()
            .rfind(|action| matches!(action, Action::Configure(_)))
        {
            config = (**last).clone();
        }
        change(&mut config);
        if config != *self.config {
            self.act(Action::Configure(Box::new(config)));
        }
    }
}

/// Lo que un cuadro le contesta a la ventana que lo abrió.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Un archivo o una carpeta.
    Path(PathBuf),
    /// Contraseña de una red, por su id.
    Password(String, String),
    /// Qué hacer con los monitores a prueba.
    KeepScreens(bool),
    /// Lo que se eligió de una lista, por su nombre.
    Names(Vec<String>),
    /// La unidad de systemd que se guardó.
    Saved(Scope, String),
    /// Se confirmó lo que se preguntó.
    Yes,
}

pub enum Action {
    /// Cierra la ventana que lo pide.
    Close,
    Open(Applet),
    /// Abre un cuadro que tapa a la ventana que lo pide.
    Show(Box<dyn View>),
    Answer(Answer),
    Configure(Box<Config>),
    Ask(worker::Request),
    Service(services::Request),
    Units(units::Request),
    Audio(audio::Command),
    Compositor(wlwm_ipc::Request),
    /// Abre un programa por su id.
    Launch(String),
    /// Abre lo que se escribió.
    Typed(String),
    Focus(Id),
    /// Corre una lista para que se vea una fila.
    Reveal(Id, usize),
}

pub trait View {
    fn title(&self, texts: &Texts) -> String;
    /// Tamaño inicial. El de un diálogo no cambia, y cuenta el marco que tenía en XP (ver [`crate::frame`]).
    fn size(&self) -> (u32, u32);
    /// La ventana principal: se agranda y se minimiza.
    fn is_main(&self) -> bool {
        false
    }
    /// Un cuadro que se agranda y se maximiza.
    fn is_resizable(&self) -> bool {
        false
    }
    fn needs(&self) -> &'static [Need] {
        &[]
    }
    /// Agrega los controles, en las coordenadas de [`View::size`].
    fn build(&mut self, ui: &mut Ui, size: (f32, f32), cx: &Cx);
    fn event(&mut self, id: Id, value: Value, cx: &mut Cx);
    /// Cambió la configuración o algo de [`Data`].
    fn changed(&mut self, _: &mut Cx) {}
    fn answered(&mut self, _: &Answer, _: &mut Cx) {}
    /// Cada cuánto hay que llamar a [`View::tick`], si hace falta.
    fn wakes(&self) -> Option<Duration> {
        None
    }
    fn tick(&mut self, _: &mut Cx) {}
    /// Sigue abierto aunque se cierre la ventana que lo abrió.
    fn outlives_parent(&self) -> bool {
        false
    }
    /// Para no abrir dos veces lo mismo.
    fn applet(&self) -> Option<Applet> {
        None
    }
}

/// Algo de la configuración que se edita sin aplicarlo todavía.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft<T> {
    pub value: T,
    base: T,
}

impl<T: Clone + PartialEq> Draft<T> {
    pub fn new(value: T) -> Self {
        Self {
            base: value.clone(),
            value,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.value != self.base
    }

    /// Cambió lo guardado. Lo que se estaba editando no se pierde.
    pub fn sync(&mut self, saved: &T) {
        if !self.is_dirty() {
            self.value.clone_from(saved);
        }
        self.base.clone_from(saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_survives_an_outside_change() {
        let mut draft = Draft::new(1);
        draft.sync(&2);
        assert_eq!((draft.value, draft.is_dirty()), (2, false));
        draft.value = 5;
        draft.sync(&3);
        assert_eq!((draft.value, draft.is_dirty()), (5, true));
        draft.sync(&5);
        assert!(!draft.is_dirty());
    }

    #[test]
    fn changes_of_one_event_add_up() {
        let (config, data, texts) = (Config::default(), Data::default(), Texts::new(true));
        let mut cx = Cx::new(&config, &data, &texts);
        cx.configure(|config| config.mouse.left_handed = true);
        cx.configure(|config| config.keyboard.repeat_rate = 7);
        cx.configure(|_| {});
        let Some(Action::Configure(last)) = cx.actions.pop() else {
            panic!("no se guardó");
        };
        assert!(last.mouse.left_handed && last.keyboard.repeat_rate == 7);
    }
}
