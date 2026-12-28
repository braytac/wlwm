//! Skins de wlwm. Una skin es un directorio con `skin.toml`; no contiene código.
//!
//! No depende de Wayland. Ver `docs/skins.md`.

mod color;
mod fill;
mod wallpapers;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, de::DeserializeOwned};
use toml::{Table, Value};
use wlwm_config::{Appearance, ColorMode};

pub use color::Color;
pub use fill::{Fill, Gradient};
pub use wallpapers::Wallpaper;

/// Skin incluida en el programa. Es la que queda si las del disco fallan.
pub const DEFAULT: &str = "win10";
const BUILTIN: &[(&str, &str)] = &[
    (DEFAULT, include_str!("../../../skins/win10/skin.toml")),
    ("win11", include_str!("../../../skins/win11/skin.toml")),
    ("win7", include_str!("../../../skins/win7/skin.toml")),
    ("winxp", include_str!("../../../skins/winxp/skin.toml")),
];

/// Una cadena de herencia más larga es un error.
const MAX_DEPTH: usize = 8;
/// Tamaño máximo de un `skin.toml` o un `wallpapers.toml`.
const MAX_BYTES: u64 = 1 << 20;
/// Medidas razonables, en píxeles lógicos. Evita que una skin rota pida memoria sin límite.
const MAX_SIZE: i32 = 4096;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no existe la skin `{0}`")]
    NotFound(String),
    #[error("no se pudo leer {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("{path}: {message}")]
    Invalid { path: PathBuf, message: String },
}

/// Modo de color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Light,
    Dark,
}

/// Lo que elige la persona sobre una skin.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Look {
    pub mode: Mode,
    /// Reemplaza al color de énfasis de la skin.
    pub accent: Option<Color>,
    /// Aplica la opacidad que declara la skin; si no, todo va sólido.
    pub translucent: bool,
    /// Temas que van antes que los de la skin. Vacío: solo los de la skin.
    pub icon_theme: String,
    pub gtk_theme: String,
}

impl From<&Appearance> for Look {
    fn from(settings: &Appearance) -> Self {
        Self {
            mode: match settings.mode {
                ColorMode::Light => Mode::Light,
                ColorMode::Dark => Mode::Dark,
            },
            accent: settings.accent.parse().ok(),
            translucent: settings.transparency,
            icon_theme: settings.icon_theme.clone(),
            gtk_theme: settings.gtk_theme.clone(),
        }
    }
}

impl From<Mode> for Look {
    fn from(mode: Mode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }
}

/// Una skin que se puede elegir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
}

/// Opacidad con la transparencia activada, de 0 a 1.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Opacity {
    taskbar: f32,
    panel: f32,
}

/// Skin lista para usar, con la herencia resuelta y un solo modo de color.
#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub id: String,
    pub name: String,
    /// Clave de su fondo por defecto en `wallpapers.toml`; ver [`Wallpaper`]. Vacía: el que trae wlwm.
    pub wallpaper: String,
    /// Los que tuvo esa versión de Windows.
    pub modes: Vec<Mode>,
    /// El elegido, o el que tiene si no existe en esta skin.
    pub mode: Mode,
    pub fonts: Fonts,
    pub themes: Themes,
    pub radius: Radius,
    pub shadow: Shadows,
    pub window: Window,
    pub context_menu: ContextMenu,
    /// Los de la barra y el menú inicio.
    pub panel_menu: ContextMenu,
    pub overview: Overview,
    pub desktop: Desktop,
    pub taskbar: Taskbar,
    pub tray: Tray,
    /// Solo si los indicadores van agrupados.
    pub quick_settings: Option<QuickSettings>,
    pub notification_center: Option<NotificationCenter>,
    /// Solo si van separados.
    pub action_center: Option<ActionCenter>,
    pub volume_flyout: Option<VolumeFlyout>,
    pub network_flyout: NetworkFlyout,
    pub calendar: Calendar,
    pub notification: Notification,
    pub on_screen_display: OnScreenDisplay,
    pub lock_screen: LockScreen,
    pub start_menu: StartMenu,
    pub colors: Colors,
    pub fills: Fills,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    /// En orden de preferencia; la primera instalada gana.
    pub family: Vec<String>,
    pub size: f32,
}

/// Temas de otros programas y de íconos para el modo elegido. Cada lista va en orden de
/// preferencia y gana el primero instalado.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Themes {
    pub gtk: Vec<String>,
    pub icons: Vec<String>,
    pub cursor: Vec<String>,
}

/// Radio de las esquinas. Cero las deja rectas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radius {
    /// Ventanas flotantes. Acopladas o maximizadas no se redondean.
    pub window: i32,
    /// Menú inicio, miniaturas y otros paneles.
    pub panel: i32,
    pub menu: i32,
    /// Las ventanas tienen rectas las esquinas de abajo.
    #[serde(default)]
    pub window_square_bottom: bool,
    /// Botones, filas y cuadros de texto.
    pub control: i32,
}

/// Sombras que dibuja el compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadows {
    pub window: Shadow,
    /// Paneles de la barra y menús.
    pub panel: Shadow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    /// Cuánto se extiende. Cero: sin sombra.
    pub size: i32,
    /// Corrimiento hacia abajo.
    pub offset: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub titlebar_height: i32,
    pub caption_button_width: i32,
    pub border_width: i32,
    pub title_margin: i32,
    /// Ícono del programa, antes del título.
    pub icon_size: i32,
    #[serde(default)]
    pub title_bold: bool,
    /// El fondo del título llega hasta el borde de la ventana, en vez de quedar adentro del marco.
    #[serde(default)]
    pub title_covers_border: bool,
    /// Botones que no ocupan todo el alto del título.
    pub caption: Option<Caption>,
    /// Panel de diseños de acople al detenerse sobre «maximizar». Sin la sección, no aparece.
    pub snap_layouts: Option<SnapLayouts>,
}

/// Forma de los botones del título.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    pub height: i32,
    pub close_width: i32,
    /// Del borde de arriba de la ventana.
    pub top: i32,
    /// Hasta el borde derecho del contenido.
    pub right: i32,
    pub gap: i32,
    pub radius: i32,
    /// Lado del dibujo y grosor de sus líneas.
    pub glyph: (i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapLayouts {
    /// Cada diseño.
    pub width: i32,
    pub height: i32,
    pub columns: i32,
    /// Entre un diseño y otro.
    pub gap: i32,
    pub padding: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenu {
    pub width: i32,
    pub text_size: u16,
    pub row_height: i32,
    pub padding_y: i32,
    pub separator_height: i32,
    pub text_margin: i32,
    /// Espacio antes del ícono de una fila.
    pub icon_margin: i32,
    /// Lo que se achica por lado el fondo de la fila elegida, a lo ancho y a lo alto.
    pub inset: (i32, i32),
    /// Si la línea que separa cruza todo el menú o empieza donde el texto.
    pub full_separator: bool,
}

/// Alt+Tab y vista de tareas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overview {
    /// Alto de una miniatura si hay lugar para todas.
    pub thumbnail_height: i32,
    /// Alrededor de cada miniatura.
    pub padding: i32,
    pub title_height: i32,
    /// Entre una tarjeta y otra.
    pub gap: i32,
    pub margin: i32,
    pub desktop_height: i32,
}

/// Cuadrícula de íconos del escritorio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Desktop {
    pub cell_width: i32,
    pub cell_height: i32,
    pub icon_size: i32,
    /// Líneas de texto como máximo cuando el ícono no está seleccionado.
    pub label_lines: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Taskbar {
    pub height: i32,
    /// Antes del primer botón, si van a la izquierda.
    pub margin: i32,
    pub button_width: i32,
    /// Lo que se achica por lado el fondo de un botón, a lo ancho y a lo alto.
    pub button_inset: (i32, i32),
    /// Entre los botones del sistema y los de programas.
    pub task_margin: i32,
    /// Entre un botón de programa y otro.
    pub task_gap: i32,
    pub icon_size: i32,
    /// Ícono de inicio, búsqueda y vista de tareas.
    pub symbol_size: i32,
    pub alignment: Alignment,
    pub indicator: Indicator,
    pub clock_width: i32,
    pub clock_align: ClockAlign,
    /// Altura del centro de la hora y del de la fecha.
    pub clock_lines: (i32, i32),
    /// Botón «Mostrar escritorio», en el extremo.
    pub show_desktop_width: i32,
    pub preview: Preview,
    /// Botones de búsqueda y de vista de tareas. Versiones viejas no los tuvieron.
    pub extra_buttons: bool,
    /// Ancho de un programa abierto, con su título. Cero: solo el ícono.
    pub label_width: i32,
    /// Botón inicio con forma propia. Sin la sección es como los demás.
    pub start: Option<StartButton>,
    /// Logotipo del botón inicio, en vez del que traiga el tema de íconos.
    pub start_logo: Option<StartLogo>,
}

/// Logotipos que vienen con wlwm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum StartLogo {
    #[serde(rename = "windows-11")]
    Windows11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartButton {
    /// Lugar que ocupa en la barra.
    pub width: i32,
    /// Fondo: izquierda, arriba, ancho y alto. Puede empezar fuera de la pantalla.
    pub shape: [i32; 4],
    pub radius: i32,
    /// Izquierda del ícono y del texto.
    pub icon_left: i32,
    pub text_left: i32,
    /// Letra de la palabra «Inicio». Cero: sin ella.
    pub text_size: u16,
}

/// Miniatura de una ventana, con su título arriba.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    /// Ancho total, con el margen de los dos lados.
    pub width: i32,
    /// Alto de la imagen.
    pub height: i32,
    pub padding: i32,
    /// Entre el panel y la barra.
    pub gap: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockAlign {
    Center,
    Right,
}

/// Dónde van los botones de la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    Left,
    Center,
}

/// Marca de un programa abierto, abajo de su ícono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Indicator {
    pub open_width: i32,
    pub active_width: i32,
    pub height: i32,
    /// Distancia al borde de la barra.
    pub bottom: i32,
    pub rounded: bool,
    /// Un corte distingue a un programa con varias ventanas.
    pub split: bool,
}

/// Diseño del menú inicio y sus medidas, que valida el propio diseño.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StartMenu {
    pub layout: String,
    #[serde(flatten)]
    pub options: Table,
}

/// Lo que está junto al reloj.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tray {
    pub layout: TrayLayout,
    /// Ancho que ocupa cada ícono.
    pub cell: i32,
    pub icon_size: i32,
    /// Flecha de los íconos ocultos.
    pub chevron_width: i32,
    pub language_width: i32,
    /// A cada lado de los indicadores agrupados.
    pub padding: i32,
    /// Entre el borde de la barra y el fondo de un botón.
    pub inset: i32,
    /// Entre los indicadores y el reloj.
    pub gap: i32,
    /// Botón o marca de las notificaciones.
    pub notices_width: i32,
    /// Lado de un ícono en el panel de los ocultos.
    pub hidden_cell: i32,
    pub hidden_columns: i32,
}

/// Qué abre cada indicador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayLayout {
    /// Un panel cada uno, y un centro de actividades con las notificaciones.
    Separate,
    /// Un solo panel de ajustes rápidos, y las notificaciones con el calendario.
    Grouped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickSettings {
    pub width: i32,
    pub side: i32,
    pub button: QuickButton,
    /// Fila de cada control deslizante.
    pub slider_height: i32,
    /// Lo que sobra entre los controles y el pie.
    pub slider_margin: i32,
    pub footer: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickButton {
    pub width: i32,
    pub height: i32,
    /// Del comienzo de uno al del siguiente.
    pub pitch_x: i32,
    pub pitch_y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationCenter {
    pub width: i32,
    /// Hasta el calendario, que va abajo.
    pub gap: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionCenter {
    pub width: i32,
    pub side: i32,
    pub bottom: i32,
    pub tile: ActionTile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionTile {
    pub width: i32,
    pub height: i32,
    pub gap: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VolumeFlyout {
    pub width: i32,
    pub height: i32,
}

/// Lista de redes. También la usan la de Bluetooth y la de salidas de sonido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkFlyout {
    pub width: i32,
    pub height: i32,
    pub row_height: i32,
}

/// Las alturas son del centro de cada renglón.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub width: i32,
    pub height: i32,
    /// Dónde va la línea que separa la fecha.
    pub header: i32,
    /// Letra de la hora con segundos. Cero: solo la fecha.
    pub time_size: u16,
    pub month: i32,
    pub weekdays: i32,
    pub first_week: i32,
    pub row: i32,
    pub column: f32,
    /// Centro de la primera columna.
    pub left: i32,
    /// Ancho y alto de la marca de hoy.
    pub today: (i32, i32),
    /// Centro de las flechas de mes anterior y siguiente.
    pub arrows: (i32, i32),
    pub filled_arrows: bool,
}

/// Aviso que aparece en una esquina.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notification {
    pub width: i32,
    /// Hasta el borde de la pantalla y hasta la barra.
    pub right: i32,
    pub bottom: i32,
    pub side: i32,
    /// Centro del renglón con el nombre del programa.
    pub header: i32,
    /// Dónde empieza el título.
    pub content: i32,
    pub line: i32,
    pub text_size: u16,
    pub button_height: i32,
    /// Entre el texto y los botones.
    pub button_margin: i32,
    pub button_gap: i32,
    /// Debajo de lo último.
    pub padding: i32,
}

/// Aviso al cambiar el volumen o el brillo con el teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnScreenDisplay {
    pub width: i32,
    pub height: i32,
    /// Vertical va arriba a la izquierda; horizontal, abajo y centrado.
    pub vertical: bool,
    pub margin: i32,
}

/// Pantalla de bloqueo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockScreen {
    /// Hora y fecha centradas arriba. Si no, abajo a la izquierda.
    pub centered: bool,
    /// Del borde a la hora y la fecha.
    pub margin: [i32; 2],
    pub time_size: u16,
    pub date_size: u16,
    /// Lado de la imagen del usuario.
    pub picture: i32,
    pub name_size: u16,
    /// Ancho y alto del campo de la contraseña.
    pub field: [i32; 2],
}

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident,)*) => {
        /// Colores del modo elegido. Todos son obligatorios.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Colors {
            $($(#[$doc])* pub $name: Color,)*
        }

        impl Colors {
            fn new(section: &str, values: &BTreeMap<String, String>) -> Result<Self, String> {
                Ok(Self {
                    $($name: resolve(section, values, stringify!($name))?,)*
                })
            }
        }
    };
}

colors! {
    accent,
    /// Sobre el color de acento.
    accent_text,
    window_title_background,
    window_title_background_inactive,
    window_title_text,
    window_title_text_inactive,
    window_title_shadow,
    window_border,
    window_border_inactive,
    /// Línea fina en el contorno del marco.
    window_outline,
    window_outline_inactive,
    /// Con la opacidad máxima de la sombra.
    shadow,
    caption_button,
    caption_button_hover,
    /// Los de una ventana que no está en uso.
    caption_button_inactive,
    caption_button_border,
    caption_button_glyph,
    caption_button_glyph_inactive,
    close_button,
    close_button_hover,
    close_button_inactive,
    close_button_glyph_hover,
    menu_background,
    menu_border,
    menu_row_hover,
    menu_text,
    menu_text_hover,
    menu_text_disabled,
    snap_preview,
    /// Lugar para elegir en el panel de diseños de acople.
    snap_zone,
    snap_zone_border,
    /// Detrás de las miniaturas de Alt+Tab y la vista de tareas.
    overview_background,
    overview_text,
    /// Borde de la ventana elegida.
    overview_selected,
    overview_hover,
    /// Se ve hasta que carga el fondo de pantalla.
    desktop_background,
    desktop_text,
    desktop_text_shadow,
    desktop_item_hover,
    desktop_item_selected,
    desktop_item_border,
    taskbar_background,
    /// Línea entre la barra y lo que tiene arriba.
    taskbar_border,
    taskbar_text,
    taskbar_start,
    /// Programa abierto que no está en uso.
    taskbar_button,
    taskbar_button_border,
    taskbar_button_hover,
    taskbar_button_active,
    /// Botón inicio con el menú abierto.
    taskbar_button_open,
    taskbar_indicator,
    /// El de un programa abierto que no está en uso.
    taskbar_indicator_open,
    taskbar_separator,
    /// Detrás de los íconos junto al reloj, y la línea antes de ellos.
    tray_background,
    tray_border,
    start_button,
    start_button_hover,
    start_button_open,
    /// Menú inicio de dos columnas: marco, encabezado, columna de lugares y sus filas.
    start_frame,
    start_header,
    start_header_text,
    start_places,
    start_places_text,
    start_places_line,
    start_places_hover,
    start_places_text_hover,
    start_row_hover,
    start_row_text_hover,
    /// Flecha de «Todos los programas».
    start_arrow,
    start_power,
    start_power_hover,
    start_power_border,
    start_power_text,
    panel_background,
    panel_text,
    panel_text_secondary,
    panel_border,
    /// Franja de abajo del menú inicio.
    panel_footer,
    /// Texto que se puede tocar.
    panel_link,
    /// Línea que separa partes de un panel.
    panel_line,
    /// Botón apagado del centro de actividades o los ajustes rápidos.
    quick_tile,
    slider_track,
    /// Notificación guardada.
    notification_card,
    notification_button,
    notification_button_border,
    /// Botones de los paneles.
    control_background,
    /// Cuadro de búsqueda.
    field_background,
    control_border,
    row_hover,
    /// Fila elegida con el teclado, o mejor resultado de una búsqueda.
    row_selected,
    /// Riel del menú inicio desplegado.
    rail_background,
    tile_background,
    tile_text,
    tile_border_hover,
    /// Detalle de un resultado de búsqueda y su cuadro de texto.
    search_card,
}

macro_rules! fills {
    ($($name:ident,)*) => {
        /// Colores de [`Colors`] que una skin puede cambiar por un degradado.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Fills {
            $(pub $name: Fill,)*
        }

        impl Fills {
            fn new(colors: &Colors, section: &str, mut gradients: Table) -> Result<Self, String> {
                let fills = Self {
                    $($name: match gradients.remove(stringify!($name)) {
                        Some(value) => Gradient::parse(&value)
                            .map(Fill::Gradient)
                            .map_err(|error| format!("{section}.{}: {error}", stringify!($name)))?,
                        None => colors.$name.into(),
                    },)*
                };
                match gradients.keys().next() {
                    Some(key) => Err(format!("{section}.{key}: no admite un degradado")),
                    None => Ok(fills),
                }
            }
        }
    };
}

fills! {
    window_title_background,
    window_title_background_inactive,
    caption_button,
    caption_button_hover,
    caption_button_inactive,
    close_button,
    close_button_hover,
    close_button_inactive,
    taskbar_background,
    taskbar_button,
    taskbar_button_hover,
    taskbar_button_active,
    tray_background,
    start_button,
    start_button_hover,
    start_button_open,
    start_frame,
    start_header,
    start_places,
    start_row_hover,
    start_places_hover,
    start_power,
    start_power_hover,
    panel_footer,
}

/// Un color es un valor o el nombre de otro color de la misma sección.
fn resolve(section: &str, values: &BTreeMap<String, String>, name: &str) -> Result<Color, String> {
    let mut current = name;
    for _ in 0..=values.len() {
        let value = values.get(current).ok_or_else(|| {
            if current == name {
                format!("falta {section}.{name}")
            } else {
                format!("{section}.{name}: no existe el color `{current}`")
            }
        })?;
        if value.starts_with('#') {
            return Color::from_str(value)
                .map_err(|()| format!("{section}.{current} = \"{value}\": se espera #rrggbb o #rrggbbaa"));
        }
        current = value;
    }
    Err(format!("{section}.{name}: los colores se nombran en círculo"))
}

impl Skin {
    /// Carga la skin `id` de la primera carpeta de `folders` que la tenga, o la incluida.
    pub fn load(id: &str, look: impl Into<Look>, folders: &[PathBuf]) -> Result<Self, Error> {
        let mut chain: Vec<String> = Vec::new();
        let mut merged = Table::new();
        let mut path = PathBuf::new();
        let mut next = Some(id.to_owned());
        while let Some(id) = next {
            let (file, mut table) = read(&id, folders)?;
            let invalid = |message| Error::Invalid {
                path: file.clone(),
                message,
            };
            let declared = table.get("id").and_then(Value::as_str);
            if declared != Some(&id) {
                return Err(invalid(format!(
                    "id: se espera \"{id}\", el nombre de la carpeta"
                )));
            }
            chain.push(id);
            next = match table.remove("inherits") {
                None => None,
                Some(Value::String(parent)) if chain.contains(&parent) => {
                    return Err(invalid(format!(
                        "inherits: herencia en círculo, {} → {parent}",
                        chain.join(" → ")
                    )));
                }
                Some(Value::String(parent)) if chain.len() < MAX_DEPTH => Some(parent),
                Some(Value::String(_)) => {
                    return Err(invalid(format!("inherits: más de {MAX_DEPTH} niveles")));
                }
                Some(_) => return Err(invalid("inherits: se espera el id de otra skin".into())),
            };
            if path.as_os_str().is_empty() {
                path = file;
            }
            merge(&mut merged, table);
        }
        Self::build(merged, look.into()).map_err(|message| Error::Invalid { path, message })
    }

    /// La skin incluida.
    pub fn builtin(look: impl Into<Look>) -> Self {
        #[expect(
            clippy::expect_used,
            reason = "el archivo está en el binario y tiene una prueba"
        )]
        Self::load(DEFAULT, look, &[]).expect("la skin incluida es válida")
    }

    fn build(mut table: Table, look: Look) -> Result<Self, String> {
        let modes = optional(&mut table, "modes")?.unwrap_or_else(|| vec![Mode::Light, Mode::Dark]);
        let wanted = modes.iter().find(|mode| **mode == look.mode);
        let mode = *wanted.or(modes.first()).ok_or("modes: falta al menos uno")?;
        let section = match mode {
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        let colors = {
            let mut both: BTreeMap<String, BTreeMap<String, String>> = field(&mut table, "colors")?;
            let mut values = both
                .remove(section)
                .ok_or_else(|| format!("falta colors.{section}"))?;
            if let Some(accent) = look.accent {
                values.insert("accent".into(), accent.to_string());
                values.insert("accent_text".into(), accent.readable().to_string());
            }
            Colors::new(&format!("colors.{section}"), &values)?
        };
        let mut gradients: BTreeMap<String, Table> = optional(&mut table, "gradients")?.unwrap_or_default();
        let gradients = gradients.remove(section).unwrap_or_default();
        let fills = Fills::new(&colors, &format!("gradients.{section}"), gradients)?;
        let mut skin = Self {
            id: field(&mut table, "id")?,
            name: field(&mut table, "name")?,
            wallpaper: optional(&mut table, "wallpaper")?.unwrap_or_default(),
            modes,
            mode,
            fonts: field(&mut table, "fonts")?,
            themes: {
                let mut both: BTreeMap<String, Themes> = field(&mut table, "themes")?;
                both.remove(section)
                    .ok_or_else(|| format!("falta themes.{section}"))?
            },
            radius: field(&mut table, "radius")?,
            shadow: field(&mut table, "shadow")?,
            window: field(&mut table, "window")?,
            context_menu: field(&mut table, "context_menu")?,
            panel_menu: field(&mut table, "panel_menu")?,
            overview: field(&mut table, "overview")?,
            desktop: field(&mut table, "desktop")?,
            taskbar: field(&mut table, "taskbar")?,
            tray: field(&mut table, "tray")?,
            quick_settings: optional(&mut table, "quick_settings")?,
            notification_center: optional(&mut table, "notification_center")?,
            action_center: optional(&mut table, "action_center")?,
            volume_flyout: optional(&mut table, "volume_flyout")?,
            network_flyout: field(&mut table, "network_flyout")?,
            calendar: field(&mut table, "calendar")?,
            notification: field(&mut table, "notification")?,
            on_screen_display: field(&mut table, "on_screen_display")?,
            lock_screen: field(&mut table, "lock_screen")?,
            start_menu: field(&mut table, "start_menu")?,
            colors,
            fills,
        };
        let opacity: Opacity = field(&mut table, "opacity")?;
        for (name, value) in [("taskbar", opacity.taskbar), ("panel", opacity.panel)] {
            if !(0.0..=1.0).contains(&value) {
                return Err(format!("opacity.{name} = {value}: tiene que estar entre 0 y 1"));
            }
        }
        let _version: String = field(&mut table, "version")?;
        if let Some(key) = table.keys().next() {
            return Err(format!("{key}: sección desconocida"));
        }
        // Lo que no tenga el tema elegido sale de los de la skin.
        for (chosen, themes) in [
            (look.icon_theme, &mut skin.themes.icons),
            (look.gtk_theme, &mut skin.themes.gtk),
        ] {
            if !chosen.is_empty() {
                themes.insert(0, chosen);
            }
        }
        if look.translucent {
            let (colors, fills) = (&mut skin.colors, &mut skin.fills);
            colors.panel_background = colors.panel_background.faded(opacity.panel);
            colors.taskbar_background = colors.taskbar_background.faded(opacity.taskbar);
            fills.taskbar_background = fills.taskbar_background.faded(opacity.taskbar);
            fills.panel_footer = fills.panel_footer.faded(opacity.panel);
            fills.start_frame = fills.start_frame.faded(opacity.panel);
        }
        skin.validate()?;
        Ok(skin)
    }

    /// Medidas de lo que se abre junto al reloj, con el mínimo de cada una.
    fn panel_sizes(&self) -> Vec<(&'static str, i32, i32)> {
        let (tray, calendar) = (&self.tray, &self.calendar);
        let (toast, display) = (&self.notification, &self.on_screen_display);
        let lock = &self.lock_screen;
        let mut sizes = vec![
            ("lock_screen.margin", lock.margin[0].min(lock.margin[1]), 0),
            ("lock_screen.time_size", lock.time_size.into(), 8),
            ("lock_screen.date_size", lock.date_size.into(), 8),
            ("lock_screen.picture", lock.picture, 16),
            ("lock_screen.name_size", lock.name_size.into(), 8),
            ("lock_screen.field.width", lock.field[0], 120),
            ("lock_screen.field.height", lock.field[1], 20),
            ("tray.cell", tray.cell, 16),
            ("tray.icon_size", tray.icon_size, 8),
            ("tray.chevron_width", tray.chevron_width, 8),
            ("tray.language_width", tray.language_width, 8),
            ("tray.padding", tray.padding, 0),
            ("tray.gap", tray.gap, 0),
            ("tray.inset", tray.inset, 0),
            ("tray.notices_width", tray.notices_width, 16),
            ("tray.hidden_cell", tray.hidden_cell, 16),
            ("tray.hidden_columns", tray.hidden_columns, 1),
            ("network_flyout.width", self.network_flyout.width, 200),
            ("network_flyout.height", self.network_flyout.height, 200),
            ("network_flyout.row_height", self.network_flyout.row_height, 24),
            ("calendar.width", calendar.width, 200),
            ("calendar.height", calendar.height, 200),
            ("calendar.header", calendar.header, 0),
            ("calendar.time_size", calendar.time_size.into(), 0),
            ("calendar.month", calendar.month, 0),
            ("calendar.weekdays", calendar.weekdays, 0),
            ("calendar.first_week", calendar.first_week, 0),
            ("calendar.row", calendar.row, 16),
            ("calendar.column", calendar.column as i32, 16),
            ("calendar.left", calendar.left, 0),
            ("calendar.today", calendar.today.0.min(calendar.today.1), 8),
            ("calendar.arrows", calendar.arrows.0.min(calendar.arrows.1), 0),
            ("notification.width", toast.width, 200),
            ("notification.right", toast.right, 0),
            ("notification.bottom", toast.bottom, 0),
            ("notification.side", toast.side, 0),
            ("notification.header", toast.header, 8),
            ("notification.content", toast.content, 16),
            ("notification.line", toast.line, 8),
            ("notification.text_size", toast.text_size.into(), 4),
            ("notification.button_height", toast.button_height, 16),
            ("notification.button_margin", toast.button_margin, 0),
            ("notification.button_gap", toast.button_gap, 0),
            ("notification.padding", toast.padding, 0),
            ("on_screen_display.width", display.width, 40),
            ("on_screen_display.height", display.height, 40),
            ("on_screen_display.margin", display.margin, 0),
        ];
        if let Some(quick) = &self.quick_settings {
            sizes.extend([
                ("quick_settings.width", quick.width, 200),
                ("quick_settings.side", quick.side, 0),
                ("quick_settings.button.width", quick.button.width, 32),
                ("quick_settings.button.height", quick.button.height, 16),
                ("quick_settings.button.pitch_x", quick.button.pitch_x, 32),
                ("quick_settings.button.pitch_y", quick.button.pitch_y, 32),
                ("quick_settings.slider_height", quick.slider_height, 24),
                ("quick_settings.slider_margin", quick.slider_margin, 0),
                ("quick_settings.footer", quick.footer, 24),
            ]);
        }
        if let Some(center) = &self.notification_center {
            sizes.extend([
                ("notification_center.width", center.width, 200),
                ("notification_center.gap", center.gap, 0),
            ]);
        }
        if let Some(center) = &self.action_center {
            sizes.extend([
                ("action_center.width", center.width, 200),
                ("action_center.side", center.side, 0),
                ("action_center.bottom", center.bottom, 0),
                ("action_center.tile.width", center.tile.width, 32),
                ("action_center.tile.height", center.tile.height, 32),
                ("action_center.tile.gap", center.tile.gap, 0),
            ]);
        }
        if let Some(volume) = &self.volume_flyout {
            sizes.extend([
                ("volume_flyout.width", volume.width, 200),
                ("volume_flyout.height", volume.height, 80),
            ]);
        }
        sizes
    }

    fn validate(&self) -> Result<(), String> {
        let missing = match self.tray.layout {
            TrayLayout::Separate if self.action_center.is_none() => Some("action_center"),
            TrayLayout::Separate if self.volume_flyout.is_none() => Some("volume_flyout"),
            TrayLayout::Grouped if self.quick_settings.is_none() => Some("quick_settings"),
            TrayLayout::Grouped if self.notification_center.is_none() => Some("notification_center"),
            _ => None,
        };
        if let Some(section) = missing {
            return Err(format!("falta {section}, que necesita tray.layout"));
        }
        let (window, menu, desktop) = (&self.window, &self.context_menu, &self.desktop);
        let panel = &self.panel_menu;
        let bar = &self.taskbar;
        let start = bar.start.unwrap_or(StartButton {
            width: 8,
            shape: [0, 0, 1, 1],
            radius: 0,
            icon_left: 0,
            text_left: 0,
            text_size: 0,
        });
        let caption = window.caption.unwrap_or(Caption {
            height: 8,
            close_width: 8,
            top: 0,
            right: 0,
            gap: 0,
            radius: 0,
            glyph: (4, 1),
        });
        // Sin la sección se revisan valores que siempre son válidos.
        let snap = window.snap_layouts.unwrap_or(SnapLayouts {
            width: 80,
            height: 60,
            columns: 1,
            gap: 0,
            padding: 0,
        });
        for (name, value, least) in [
            ("radius.window", self.radius.window, 0),
            ("radius.panel", self.radius.panel, 0),
            ("radius.menu", self.radius.menu, 0),
            ("radius.control", self.radius.control, 0),
            ("shadow.window.size", self.shadow.window.size, 0),
            ("shadow.window.offset", self.shadow.window.offset, 0),
            ("shadow.panel.size", self.shadow.panel.size, 0),
            ("shadow.panel.offset", self.shadow.panel.offset, 0),
            ("window.caption.height", caption.height, 8),
            ("window.caption.close_width", caption.close_width, 8),
            ("window.caption.top", caption.top, 0),
            ("window.caption.right", caption.right, 0),
            ("window.caption.gap", caption.gap, 0),
            ("window.caption.radius", caption.radius, 0),
            ("window.caption.glyph", caption.glyph.0, 4),
            ("window.caption.glyph", caption.glyph.1, 1),
            ("taskbar.label_width", bar.label_width, 0),
            ("taskbar.start.width", start.width, 8),
            ("taskbar.start.shape", start.shape[0], -MAX_SIZE),
            ("taskbar.start.shape", start.shape[1], 0),
            ("taskbar.start.shape", start.shape[2].min(start.shape[3]), 1),
            ("taskbar.start.radius", start.radius, 0),
            ("taskbar.start.icon_left", start.icon_left, 0),
            ("taskbar.start.text_left", start.text_left, 0),
            ("taskbar.start.text_size", start.text_size.into(), 0),
            ("window.snap_layouts.width", snap.width, 16),
            ("window.snap_layouts.height", snap.height, 16),
            ("window.snap_layouts.columns", snap.columns, 1),
            ("window.snap_layouts.gap", snap.gap, 0),
            ("window.snap_layouts.padding", snap.padding, 0),
            ("context_menu.text_size", menu.text_size.into(), 4),
            ("panel_menu.text_size", panel.text_size.into(), 4),
            (
                "taskbar.button_inset",
                bar.button_inset.0.min(bar.button_inset.1),
                0,
            ),
            ("taskbar.symbol_size", bar.symbol_size, 8),
            ("taskbar.indicator.bottom", bar.indicator.bottom, 0),
            ("taskbar.preview.gap", bar.preview.gap, 0),
            ("window.titlebar_height", window.titlebar_height, 8),
            ("window.caption_button_width", window.caption_button_width, 8),
            ("window.border_width", window.border_width, 0),
            ("window.title_margin", window.title_margin, 0),
            ("window.icon_size", window.icon_size, 0),
            ("overview.thumbnail_height", self.overview.thumbnail_height, 32),
            ("overview.padding", self.overview.padding, 0),
            ("overview.title_height", self.overview.title_height, 16),
            ("overview.gap", self.overview.gap, 0),
            ("overview.margin", self.overview.margin, 0),
            ("overview.desktop_height", self.overview.desktop_height, 16),
            ("context_menu.width", menu.width, 32),
            ("context_menu.row_height", menu.row_height, 8),
            ("context_menu.padding_y", menu.padding_y, 0),
            ("context_menu.separator_height", menu.separator_height, 1),
            ("context_menu.text_margin", menu.text_margin, 0),
            ("context_menu.icon_margin", menu.icon_margin, 0),
            ("context_menu.inset", menu.inset.0.min(menu.inset.1), 0),
            ("panel_menu.width", panel.width, 32),
            ("panel_menu.row_height", panel.row_height, 8),
            ("panel_menu.padding_y", panel.padding_y, 0),
            ("panel_menu.separator_height", panel.separator_height, 1),
            ("panel_menu.text_margin", panel.text_margin, 0),
            ("panel_menu.icon_margin", panel.icon_margin, 0),
            ("panel_menu.inset", panel.inset.0.min(panel.inset.1), 0),
            ("desktop.cell_width", desktop.cell_width, 16),
            ("desktop.cell_height", desktop.cell_height, 16),
            ("desktop.icon_size", desktop.icon_size, 8),
            ("desktop.label_lines", desktop.label_lines, 1),
            ("taskbar.height", bar.height, 8),
            ("taskbar.margin", bar.margin, 0),
            ("taskbar.clock_lines", bar.clock_lines.0.min(bar.clock_lines.1), 0),
            ("taskbar.button_width", bar.button_width, 8),
            ("taskbar.task_margin", bar.task_margin, 0),
            ("taskbar.task_gap", bar.task_gap, 0),
            ("taskbar.icon_size", bar.icon_size, 8),
            ("taskbar.indicator.open_width", bar.indicator.open_width, 0),
            ("taskbar.indicator.active_width", bar.indicator.active_width, 0),
            ("taskbar.indicator.height", bar.indicator.height, 0),
            ("taskbar.clock_width", bar.clock_width, 8),
            ("taskbar.show_desktop_width", bar.show_desktop_width, 0),
            ("taskbar.preview.width", bar.preview.width, 80),
            ("taskbar.preview.height", bar.preview.height, 8),
            ("taskbar.preview.padding", bar.preview.padding, 0),
        ]
        .into_iter()
        .chain(self.panel_sizes())
        {
            if !(least..=MAX_SIZE).contains(&value) {
                return Err(format!(
                    "{name} = {value}: tiene que estar entre {least} y {MAX_SIZE}"
                ));
            }
        }
        if !(4.0..=96.0).contains(&self.fonts.size) {
            return Err(format!(
                "fonts.size = {}: tiene que estar entre 4 y 96",
                self.fonts.size
            ));
        }
        Ok(())
    }
}

/// Saca `key` y lo convierte. El error nombra la sección; el de TOML, el campo.
fn field<T: DeserializeOwned>(table: &mut Table, key: &str) -> Result<T, String> {
    let value = table.remove(key).ok_or_else(|| format!("falta {key}"))?;
    value
        .try_into()
        .map_err(|error: toml::de::Error| format!("{key}: {}", error.to_string().trim().replace('\n', " ")))
}

/// Como [`field`], pero puede faltar.
fn optional<T: DeserializeOwned>(table: &mut Table, key: &str) -> Result<Option<T>, String> {
    if table.contains_key(key) {
        field(table, key).map(Some)
    } else {
        Ok(None)
    }
}

/// Completa `child` con lo que solo tiene `parent`.
fn merge(child: &mut Table, parent: Table) {
    for (key, value) in parent {
        // Las medidas de un diseño no sirven para otro.
        if let Some(own) = child.get(&key).and_then(|own| own.get("layout"))
            && value.get("layout") != Some(own)
        {
            continue;
        }
        match (child.get_mut(&key), value) {
            (Some(Value::Table(child)), Value::Table(parent)) => merge(child, parent),
            (Some(_), _) => {}
            (None, value) => {
                child.insert(key, value);
            }
        }
    }
}

fn read(id: &str, folders: &[PathBuf]) -> Result<(PathBuf, Table), Error> {
    // El id sale de un archivo y termina en una ruta.
    let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    if !valid {
        return Err(Error::NotFound(id.to_owned()));
    }
    for folder in folders {
        let path = folder.join(id).join("skin.toml");
        match read_text(&path) {
            Ok(text) => return parse(path, &text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(Error::Read { path, source }),
        }
    }
    let (_, text) = BUILTIN
        .iter()
        .find(|(name, _)| *name == id)
        .ok_or_else(|| Error::NotFound(id.to_owned()))?;
    parse(PathBuf::from(format!("(incluida)/{id}/skin.toml")), text)
}

fn read_text(path: &Path) -> io::Result<String> {
    if fs::metadata(path)?.len() > MAX_BYTES {
        return Err(io::Error::other("el archivo es demasiado grande"));
    }
    fs::read_to_string(path)
}

fn parse(path: PathBuf, text: &str) -> Result<(PathBuf, Table), Error> {
    match text.parse() {
        Ok(table) => Ok((path, table)),
        Err(error) => Err(Error::Invalid {
            path,
            message: error.to_string(),
        }),
    }
}

/// Las skins que hay en `folders` y las incluidas, por nombre. Las que no se pueden leer no figuran.
pub fn installed(folders: &[PathBuf]) -> Vec<Installed> {
    let found = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let ids: BTreeSet<String> = found
        .chain(BUILTIN.iter().map(|(id, _)| (*id).to_owned()))
        .collect();
    let mut all: Vec<Installed> = ids
        .into_iter()
        .filter_map(|id| {
            let name = Skin::load(&id, Mode::Light, folders).ok()?.name;
            Some(Installed { id, name })
        })
        .collect();
    all.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    all
}

/// Carpetas donde se buscan skins: la del usuario y las del sistema.
pub fn folders() -> Vec<PathBuf> {
    let folders = data_folders().into_iter();
    folders.map(|folder| folder.join("skins")).collect()
}

/// Carpetas de datos de wlwm: la del usuario y las del sistema.
fn data_folders() -> Vec<PathBuf> {
    let absolute = |path: PathBuf| path.is_absolute().then_some(path);
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let user = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .and_then(absolute)
        .or_else(|| Some(PathBuf::from(var("HOME")?).join(".local/share")));
    let system = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    user.into_iter()
        .chain(std::env::split_paths(&system).filter_map(absolute))
        .map(|folder| folder.join("wlwm"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una condición por skin obligaría a tocar código para sumar otra.
    #[test]
    fn the_code_does_not_name_skins() {
        /// Acá está el valor de fábrica, y estos son solo para pruebas.
        const ALLOWED: [&str; 4] = [
            "wlwm-theme/src/lib.rs",
            "wlwm-config/src/lib.rs",
            "wlwm-shell/src/pictures.rs",
            "wlwm-shell/src/testing.rs",
        ];
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut folders: Vec<PathBuf> = fs::read_dir(&crates)
            .unwrap()
            .map(|entry| entry.unwrap().path().join("src"))
            .collect();
        let mut read = 0;
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if !ALLOWED.iter().any(|allowed| path.ends_with(allowed)) {
                    let text = fs::read_to_string(&path).unwrap();
                    let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
                    for (id, _) in BUILTIN {
                        assert!(!code.contains(&format!("\"{id}\"")), "{}: {id}", path.display());
                    }
                    read += 1;
                }
            }
        }
        assert!(read > 50, "{read}");
    }

    /// Carpeta con las skins `(id, texto)`.
    fn skins(files: &[(&str, &str)]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        for (id, text) in files {
            fs::create_dir(dir.path().join(id)).unwrap();
            let head = format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1\"\n");
            fs::write(dir.path().join(id).join("skin.toml"), head + text).unwrap();
        }
        let folders = vec![dir.path().to_owned()];
        (dir, folders)
    }

    #[test]
    fn builtin_is_valid_in_both_modes() {
        for (id, _) in BUILTIN {
            for mode in [Mode::Light, Mode::Dark] {
                Skin::load(id, mode, &[]).unwrap();
            }
        }
        let light = Skin::builtin(Mode::Light);
        let dark = Skin::builtin(Mode::Dark);
        assert_eq!(light.window.caption_button_width, 46);
        assert_ne!(
            light.colors.window_title_background,
            dark.colors.window_title_background
        );
    }

    #[test]
    fn child_overrides_only_what_it_names() {
        let (_dir, folders) = skins(&[
            ("a", "inherits = \"b\"\n[window]\nborder_width = 3\n"),
            (
                "b",
                "inherits = \"win10\"\n[window]\nborder_width = 2\ntitle_margin = 20\n[colors.light]\naccent = \"#ff0000\"\n",
            ),
        ]);
        let skin = Skin::load("a", Mode::Light, &folders).unwrap();
        let base = Skin::builtin(Mode::Light);
        assert_eq!((skin.id.as_str(), skin.name.as_str()), ("a", "a"));
        assert_eq!((skin.window.border_width, skin.window.title_margin), (3, 20));
        assert_eq!(skin.window.titlebar_height, base.window.titlebar_height);
        // El borde nombra al acento: cambia con él.
        assert_eq!(skin.colors.window_border, Color::rgb(255, 0, 0));
        assert_eq!(skin.colors.menu_text, base.colors.menu_text);
    }

    #[test]
    fn another_start_layout_does_not_inherit_the_old_measures() {
        let (_dir, folders) = skins(&[
            (
                "a",
                "inherits = \"win10\"\n[start_menu]\nlayout = \"otro\"\nalto = 3\n",
            ),
            (
                "b",
                "inherits = \"win10\"\n[start_menu]\nlayout = \"tiles\"\nwidth = 3\n",
            ),
        ]);
        let options = |id| Skin::load(id, Mode::Light, &folders).unwrap().start_menu.options;
        assert_eq!(options("a").keys().collect::<Vec<_>>(), ["alto"]);
        assert!(options("b").contains_key("rail_width"));
    }

    #[test]
    fn disk_wins_over_the_builtin_one() {
        let (_dir, folders) = skins(&[("win10", "")]);
        assert!(
            Skin::load("win10", Mode::Light, &folders).is_err(),
            "está incompleta"
        );
        assert!(Skin::load("win10", Mode::Light, &[]).is_ok());
    }

    #[test]
    fn errors_name_the_file_and_the_field() {
        for (text, expected) in [
            ("inherits = \"a\"", "círculo"),
            ("inherits = \"b\"", "a → b → a"),
            ("inherits = \"no-existe\"", "no-existe"),
            ("inherits = \"../../etc\"", "../../etc"),
            ("inherits = 3", "inherits"),
            ("", "falta colors"),
            (
                "inherits = \"win10\"\n[window]\nborder_width = -1",
                "window.border_width",
            ),
            (
                "inherits = \"win10\"\n[window]\nborder_width = \"uno\"",
                "border_width",
            ),
            ("inherits = \"win10\"\n[window]\nborde = 1", "borde"),
            ("inherits = \"win10\"\n[ventana]\nborde = 1", "ventana"),
            (
                "inherits = \"win10\"\n[colors.light]\naccent = \"rojo\"",
                "`rojo`",
            ),
            (
                "inherits = \"win10\"\n[colors.light]\naccent = \"#12\"",
                "colors.light.accent",
            ),
            (
                "inherits = \"win10\"\n[colors.light]\naccent = \"window_border\"",
                "círculo",
            ),
            ("[window", "line 4"),
        ] {
            let (_dir, folders) = skins(&[("a", text), ("b", "inherits = \"a\"")]);
            let error = Skin::load("a", Mode::Light, &folders).unwrap_err();
            assert!(error.to_string().contains(expected), "{text:?}: {error}");
            if let Error::Invalid { path, .. } = error {
                assert!(path.ends_with("skin.toml"));
            }
        }
    }

    #[test]
    fn id_matches_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        fs::write(dir.path().join("a/skin.toml"), "id = \"b\"").unwrap();
        let error = Skin::load("a", Mode::Light, &[dir.path().to_owned()]).unwrap_err();
        assert!(error.to_string().contains("nombre de la carpeta"), "{error}");
    }
}
