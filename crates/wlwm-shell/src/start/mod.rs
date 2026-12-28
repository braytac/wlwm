//! Menú inicio. Cada diseño implementa [`StartMenuLayout`] y se registra por su nombre; la skin
//! elige cuál usar.

mod columns;
mod common;
mod finder;
mod grid;
mod tiles;

use toml::Table;
use wlwm_ui::{Fonts, Node};

pub use common::{FOLDER, categories};

use crate::{
    catalog::Category,
    field::Edit,
    store::Store,
    view::{Ctx, Msg},
};

/// Lo que pasa adentro del menú y solo le importa a su diseño.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMsg {
    /// Despliega o pliega el riel.
    Rail,
    /// Muestra u oculta el abecedario.
    Letters,
    Letter(char),
    /// Empieza a cambiar el nombre de un grupo.
    Rename(usize),
    /// Pasa a escribir en el cuadro de búsqueda.
    Search,
    /// Páginas del menú.
    Home,
    AllApps,
    Recommended,
    /// Despliega o pliega una categoría.
    Category(Category),
    /// Página de anclados.
    PinPage(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Tab,
    Enter,
    Backspace,
    Delete,
    Escape,
}

impl Key {
    pub fn edit(self) -> Option<Edit> {
        Some(match self {
            Self::Left => Edit::Left,
            Self::Right => Edit::Right,
            Self::Home => Edit::Home,
            Self::End => Edit::End,
            Self::Backspace => Edit::Backspace,
            Self::Delete => Edit::Delete,
            _ => return None,
        })
    }
}

/// Qué hacer después de una tecla o de soltar algo.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Nothing,
    Close,
    Do(Msg),
    /// Cambió lo que hay que guardar.
    Save(Store),
}

/// Lo que el resto de la barra tiene que saber de un diseño.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Traits {
    /// Entre el menú y la barra o el borde del monitor.
    pub margin: i32,
    /// Se agranda arrastrando sus bordes.
    pub resizable: bool,
    /// Los anclados tienen distintos tamaños.
    pub tile_sizes: bool,
}

pub trait StartMenuLayout {
    fn traits(&self) -> Traits;

    /// El menú se abre: vuelve a su estado inicial.
    fn open(&mut self);

    /// Muestra la búsqueda aunque todavía no se haya escrito nada.
    fn search(&mut self);

    /// Pide los íconos de todo lo que se puede llegar a ver, para que el menú abra completo.
    fn preload(&self, ctx: &mut Ctx);

    /// Lo que está elegido con el teclado.
    fn selected(&self, size: (i32, i32), ctx: &Ctx) -> Option<Msg>;

    /// Tamaño del menú si dispone de `room`. `wanted` es el que eligió el usuario.
    fn size(&self, wanted: Option<(i32, i32)>, room: (i32, i32)) -> (i32, i32);

    fn view(&mut self, size: (i32, i32), ctx: &mut Ctx, fonts: &mut Fonts) -> Node<Msg>;

    fn handle(&mut self, msg: StartMsg, size: (i32, i32), ctx: &Ctx);

    fn key(&mut self, key: Key, size: (i32, i32), ctx: &Ctx) -> Outcome;

    /// Se escribió `text`.
    fn insert(&mut self, text: &str, ctx: &Ctx);

    fn scroll(&mut self, at: (f64, f64), amount: f64, size: (i32, i32), ctx: &Ctx);

    /// Se arrastra lo que estaba en `from`. Falso si no se puede mover.
    fn drag(&mut self, from: (f64, f64), to: (f64, f64), size: (i32, i32), ctx: &Ctx) -> bool;

    /// Se soltó lo que se arrastraba.
    fn finish_drag(&mut self, size: (i32, i32), ctx: &Ctx) -> Outcome;
}

type Build = fn(&Table) -> Result<Box<dyn StartMenuLayout>, toml::de::Error>;

const LAYOUTS: &[(&str, Build)] = &[
    (tiles::NAME, tiles::build),
    (grid::NAME, grid::build),
    (columns::NAME, columns::build),
];

/// Diseño que pide la skin. El error nombra el campo.
pub fn layout(start_menu: &wlwm_theme::StartMenu) -> Result<Box<dyn StartMenuLayout>, String> {
    let (_, build) = LAYOUTS
        .iter()
        .find(|(name, _)| *name == start_menu.layout)
        .ok_or_else(|| format!("start_menu.layout: no existe el diseño `{}`", start_menu.layout))?;
    build(&start_menu.options)
        .map_err(|error| format!("start_menu: {}", error.to_string().trim().replace('\n', " ")))
}
