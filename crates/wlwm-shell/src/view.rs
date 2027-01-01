//! Lo que comparten las partes de la interfaz.

use std::path::PathBuf;

use wlwm_config::ProgramList;
use wlwm_theme::{Color, Fill, Skin};
use wlwm_ui::{Fonts, Image, Label, Length, Node, Style};
use wlwm_xdg::dirs::Dirs;

use crate::{
    bus::power::Power,
    catalog::Catalog,
    field::Field,
    flyout::{Do, Kind, Page},
    i18n::Texts,
    images::{Images, Symbol},
    recent::Recent,
    start::StartMsg,
    store::{Store, TileSize},
    system::System,
};

/// Lo que se puede pedir desde cualquier parte de la barra, el menú inicio o un menú.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// No hace nada, pero no deja pasar el clic a lo que está atrás.
    Nothing,
    ToggleStart,
    /// Abre el menú inicio listo para buscar.
    Search,
    ShowDesktop,
    TaskView,
    /// Botón de la barra, por su `id`.
    Task(String),
    Launch {
        app: String,
        action: Option<String>,
    },
    Activate(u32),
    Close(Vec<u32>),
    ToggleTaskbarPin(String),
    PinToStart(String),
    UnpinFromStart(String),
    /// Crea en el escritorio un acceso directo a un programa.
    SendToDesktop(String),
    MoveToFront(String),
    ResizeTile(String, TileSize),
    OpenFolder(PathBuf),
    OpenFile(PathBuf),
    PowerMenu,
    UserMenu,
    Power(Power),
    Lock,
    /// Respuesta si quedan ventanas al cerrar sesión: seguir igual o cancelar.
    Leave(bool),
    RunDialog,
    TaskManager,
    RunAccept,
    CloseRun,
    /// Cierra el cuadro de lo que falta instalar.
    CloseMissing,
    /// Elemento de un menú: cuál de los abiertos y su número.
    MenuItem(usize, usize),
    /// Abre o cierra un panel de los que están junto al reloj.
    Flyout(Kind, Page),
    /// Ícono de otro programa.
    TrayIcon(String),
    /// Elemento del menú de un ícono.
    TrayMenu(i32),
    /// Menú con las distribuciones de teclado.
    Layouts,
    Layout(usize),
    System(Do),
    Terminal,
    Start(StartMsg),
    /// Abre los programas en menús desplegables, al costado del menú inicio.
    ProgramMenus,
}

impl User {
    pub fn from_env(dirs: &Dirs) -> Self {
        let login = std::env::var("USER").unwrap_or_default();
        let users = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
        Self {
            name: full_name(&users, &login).unwrap_or(login),
            home: std::env::var_os("HOME").map(PathBuf::from),
            music: dirs.user("MUSIC", "Music"),
            documents: dirs.user("DOCUMENTS", "Documents"),
            pictures: dirs.user("PICTURES", "Pictures"),
        }
    }
}

/// Nombre completo de `login`, según el formato de `/etc/passwd`.
fn full_name(users: &str, login: &str) -> Option<String> {
    let line = users.lines().find(|line| line.split(':').next() == Some(login))?;
    let name = line.split(':').nth(4)?.split(',').next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Quién usa la sesión y sus carpetas.
#[derive(Debug, Clone, Default)]
pub struct User {
    pub name: String,
    pub home: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
}

/// Archivo `.desktop` del panel de control de wlwm.
pub const CONTROL_PANEL: &str = "wlwm-control.desktop";

/// Lo que necesita una parte de la interfaz para dibujarse.
pub struct Ctx<'a> {
    pub skin: &'a Skin,
    pub texts: &'a Texts,
    pub catalog: &'a Catalog,
    pub store: &'a Store,
    pub images: &'a mut Images,
    pub user: &'a User,
    pub system: &'a System,
    pub recent: &'a [Recent],
    /// Cómo se listan todos los programas.
    pub programs: ProgramList,
    /// Se muestran los programas nuevos y los archivos recientes.
    pub show_recent: bool,
    /// Segundos desde 1970.
    pub now: i64,
    /// Puntero, si está sobre el panel que se dibuja.
    pub pointer: Option<(f64, f64)>,
}

impl Ctx<'_> {
    /// Ícono de `size`, o su lugar vacío mientras se lee.
    pub fn app_icon(&mut self, app: Option<&str>, size: i32) -> Node<Msg> {
        let name = app
            .and_then(|id| self.catalog.apps.get(id))
            .and_then(|entry| entry.icon.as_deref())
            .unwrap_or("application-x-executable");
        self.named_icon(name, size)
    }

    /// Ícono del tema.
    pub fn named_icon(&mut self, name: &str, size: i32) -> Node<Msg> {
        image(self.images.icon(name, size), size)
    }

    pub fn symbol(&mut self, symbol: Symbol, size: i32, color: Color) -> Node<Msg> {
        image(self.images.symbol(symbol, size, color), size)
    }
}

pub fn image(image: Option<Image>, size: i32) -> Node<Msg> {
    let size = size as f32;
    match image {
        Some(image) => Node::image(image)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size)),
        None => Node::space(size, size),
    }
}

pub fn fill(fill: impl Into<Fill>) -> Style {
    Style::fill(fill)
}

/// Caja de tamaño fijo con cada hijo en su lugar.
pub fn area(width: f32, height: f32, children: Vec<((f32, f32), Node<Msg>)>) -> Node<Msg> {
    Node::stack(children)
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
}

/// Texto de un renglón, centrado en vertical en una caja.
pub fn text(label: Label, width: f32, height: f32) -> Node<Msg> {
    Node::label(label)
        .width(Length::Fixed(width.max(0.0)))
        .height(Length::Fixed(height))
}

/// Texto editable con su cursor. Si no entra, se corre para que el cursor se vea.
pub fn editable(
    field: &Field,
    color: Color,
    size: u16,
    width: f32,
    height: f32,
    fonts: &mut Fonts,
) -> Node<Msg> {
    let (before, after) = field.parts();
    let label = |text: &str| Label::new(text, color).size(size);
    // Un espacio al final no cuenta en el ancho del texto, y el cursor tiene que moverse igual.
    let measure = |fonts: &mut Fonts, text: &str| fonts.measure(&label(text), f32::MAX).0;
    let mut shown = before;
    let bar = measure(fonts, "|");
    let mut position = measure(fonts, &format!("{shown}|")) - bar;
    while position > width - 2.0 {
        let Some(c) = shown.chars().next() else { break };
        shown = &shown[c.len_utf8()..];
        position = measure(fonts, &format!("{shown}|")) - bar;
    }
    let caret = f32::from(size) + 4.0;
    let children = vec![
        ((0.0, 0.0), text(label(shown), position + bar, height)),
        (
            (position, (height - caret) / 2.0),
            Node::space(1.0, caret).style(fill(color)),
        ),
        (
            (position + 1.0, 0.0),
            text(label(after), width - position - 1.0, height),
        ),
    ];
    area(width, height, children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_passwd() {
        let users = "root:x:0:0:root:/root:/bin/sh\nana:x:1000:1000:Ana Paz,,,:/home/ana:/bin/sh\nluz:x:1001:1001::/:\n";
        assert_eq!(full_name(users, "ana").as_deref(), Some("Ana Paz"));
        assert_eq!(full_name(users, "luz"), None);
        assert_eq!(full_name(users, "otro"), None);
    }
}
