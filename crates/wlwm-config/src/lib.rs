//! Configuración de wlwm.
//!
//! No depende de Wayland. Todo campo ausente toma su valor por defecto, así que un archivo
//! vacío, o ninguno, es una configuración válida.

mod save;
pub mod shortcuts;
mod watch;

use std::{
    collections::BTreeMap,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

pub use save::save;
pub use shortcuts::{Action, Binding, Shortcut};
pub use watch::{Watcher, watch, watch_folders};

/// Versión del formato que entiende este programa.
pub const VERSION: u32 = 1;
/// Tamaño máximo del archivo; uno mayor no es una configuración.
const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no se pudo leer {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("no se pudo escribir {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path}: {message}")]
    Invalid { path: PathBuf, message: String },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    /// Quién dibuja la pantalla. Se lee al iniciar la sesión.
    pub render: Render,
    pub appearance: Appearance,
    pub desktop: Desktop,
    pub taskbar: Taskbar,
    pub start_menu: StartMenu,
    pub programs: Programs,
    pub keyboard: Keyboard,
    pub mouse: Mouse,
    pub touchpad: Touchpad,
    pub clock: Clock,
    pub power: Power,
    pub lock: Lock,
    pub setup: Setup,
    pub outputs: Vec<Output>,
    /// Nadie los edita desde un programa, así que no se escriben.
    #[serde(skip_serializing)]
    pub shortcuts: BTreeMap<Shortcut, Binding>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            render: Render::default(),
            appearance: Appearance::default(),
            desktop: Desktop::default(),
            taskbar: Taskbar::default(),
            start_menu: StartMenu::default(),
            programs: Programs::default(),
            keyboard: Keyboard::default(),
            mouse: Mouse::default(),
            touchpad: Touchpad::default(),
            clock: Clock::default(),
            power: Power::default(),
            lock: Lock::default(),
            setup: Setup::default(),
            outputs: Vec::new(),
            shortcuts: BTreeMap::new(),
        }
    }
}

/// Lo que ya se hizo en el primer inicio: 1, hecho; 0, pendiente. Lo anota la barra, y con 1 no
/// vuelve a mirar si los archivos están.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setup {
    pub dependencies_installed: u8,
    pub icons_w10_downloaded: u8,
    /// Tema de GTK, cursor y letra de Windows 10.
    pub theme_w10_downloaded: u8,
    pub wallpaper_w10_downloaded: u8,
    pub icons_xp_downloaded: u8,
    pub wallpaper_xp_downloaded: u8,
    pub icons_w7_downloaded: u8,
    pub wallpaper_w7_downloaded: u8,
    pub icons_w11_downloaded: u8,
    pub wallpaper_w11_downloaded: u8,
    /// ArtCraft Launcher.
    pub launcher_downloaded: u8,
}

/// Con qué arma la pantalla el compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Render {
    /// La GPU si hay una; si no, el procesador.
    #[default]
    Auto,
    /// El procesador, aunque haya una GPU.
    Cpu,
    /// La GPU, aunque el entorno pida usar el procesador.
    Gpu,
}

impl Render {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Cpu, Self::Gpu];

    /// Como se escribe en la configuración y en la línea de comandos.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
        }
    }
}

impl std::str::FromStr for Render {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        Self::ALL
            .into_iter()
            .find(|render| render.name() == text)
            .ok_or(())
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// Carpeta de la skin, por ejemplo `win10`.
    pub skin: String,
    pub mode: ColorMode,
    /// Cambia también el tema, los íconos, el cursor y la fuente de los programas GTK; falso los
    /// devuelve a como estaban. Sin valor, los cambia. Dentro de otro escritorio cambia solo los que
    /// se abren en esa ventana, sin tocar la configuración de afuera.
    pub gtk: Option<bool>,
    /// Color de énfasis, `#rrggbb`. Vacío: el de la skin.
    pub accent: String,
    /// Deja ver lo que hay detrás de la barra y los paneles.
    pub transparency: bool,
    /// Con la transparencia, muestra borroso lo que hay detrás.
    pub blur: bool,
    /// Falso: pide a los programas que no usen animaciones. Las de wlwm no existen.
    pub animations: bool,
    /// Carpeta de un tema de íconos instalado. Vacío: el que pide la skin.
    pub icon_theme: String,
    /// Carpeta de un tema de GTK instalado. Vacío: el que pide la skin.
    pub gtk_theme: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            skin: "win10".into(),
            mode: ColorMode::Dark,
            gtk: None,
            accent: String::new(),
            transparency: false,
            blur: false,
            animations: true,
            icon_theme: String::new(),
            gtk_theme: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Light,
    Dark,
}

/// Fondo e íconos del escritorio.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Desktop {
    /// Ruta absoluta de una imagen. Vacía: el fondo que trae wlwm.
    pub wallpaper: PathBuf,
    pub fit: Fit,
    /// Muestra íconos: los del sistema y los archivos de la carpeta Escritorio.
    pub icons: bool,
    /// Ícono de la papelera.
    pub trash: bool,
    /// Ícono de la carpeta personal.
    pub home: bool,
    /// Ícono del sistema de archivos.
    pub computer: bool,
    /// Ícono del panel de control.
    pub control_panel: bool,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            wallpaper: PathBuf::new(),
            fit: Fit::Fill,
            icons: true,
            trash: true,
            home: false,
            computer: false,
            control_panel: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Taskbar {
    pub monitors: Monitors,
    /// Se esconde y vuelve al llevar el puntero al borde.
    pub autohide: bool,
    /// Botones junto al de inicio.
    pub search: bool,
    pub task_view: bool,
    pub alignment: Alignment,
    /// Un botón por programa. Si no, uno por ventana.
    pub group: bool,
}

/// Dónde van los botones de la barra y el menú inicio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    /// Donde los pone la skin.
    Skin,
    Left,
    Center,
}

impl Default for Taskbar {
    fn default() -> Self {
        Self {
            monitors: Monitors::All,
            autohide: false,
            search: true,
            task_view: true,
            alignment: Alignment::Skin,
            group: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct StartMenu {
    pub programs: ProgramList,
    /// Muestra los programas recién instalados y los archivos abiertos hace poco.
    pub recent: bool,
}

/// Cómo se listan todos los programas en el menú inicio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgramList {
    /// Agrupados según las categorías de sus `.desktop`.
    #[default]
    Categories,
    /// Todos juntos, por orden alfabético.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Monitors {
    All,
    Primary,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Programs {
    /// Comando que abre los programas de consola; el programa va al final.
    pub terminal: Vec<String>,
    /// Abrir al iniciar sesión el agente de polkit, que pide la contraseña para los permisos.
    pub polkit: bool,
    /// Cuál. Vacío: el primero instalado.
    pub polkit_agent: Vec<String>,
    /// Administrador de tareas, con sus argumentos.
    pub task_manager: Vec<String>,
}

impl Default for Programs {
    fn default() -> Self {
        Self {
            terminal: vec!["foot".into()],
            polkit: true,
            polkit_agent: Vec::new(),
            task_manager: vec!["lxtask".into()],
        }
    }
}

/// Cómo se acomoda un fondo que no tiene la forma del monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Cubre todo y recorta lo que sobra.
    Fill,
    /// Entra completo y deja franjas.
    Contain,
    Stretch,
    /// Tamaño original, centrado.
    Center,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keyboard {
    /// Distribuciones de xkb separadas por coma, por ejemplo `latam,us`. Vacío: la del sistema.
    pub layout: String,
    pub variant: String,
    pub options: String,
    /// Milisegundos antes de repetir.
    pub repeat_delay: u16,
    /// Repeticiones por segundo; 0 las desactiva.
    pub repeat_rate: u16,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            layout: String::new(),
            variant: String::new(),
            options: String::new(),
            repeat_delay: 500,
            repeat_rate: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mouse {
    /// De -1 a 1.
    pub speed: f64,
    pub acceleration: bool,
    pub left_handed: bool,
    pub natural_scroll: bool,
    /// Milisegundos máximos entre los dos clics de un doble clic.
    pub double_click: u16,
}

impl Default for Mouse {
    fn default() -> Self {
        Self {
            speed: 0.0,
            acceleration: true,
            left_handed: false,
            natural_scroll: false,
            double_click: 500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Touchpad {
    pub speed: f64,
    pub tap: bool,
    pub natural_scroll: bool,
}

impl Default for Touchpad {
    fn default() -> Self {
        Self {
            speed: 0.0,
            tap: true,
            natural_scroll: true,
        }
    }
}

/// Cómo se escriben la hora y la fecha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clock {
    pub hours: Hours,
    pub date: DateOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum Hours {
    /// Como en el país de la sesión.
    #[default]
    #[serde(rename = "locale")]
    Locale,
    #[serde(rename = "12")]
    Twelve,
    #[serde(rename = "24")]
    TwentyFour,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum DateOrder {
    #[default]
    #[serde(rename = "locale")]
    Locale,
    /// 31/12/2026.
    #[serde(rename = "dmy")]
    DayFirst,
    /// 12/31/2026.
    #[serde(rename = "mdy")]
    MonthFirst,
    /// 2026-12-31.
    #[serde(rename = "ymd")]
    YearFirst,
}

impl Clock {
    /// Verdadero para mostrar 2:05 PM en vez de 14:05. `locale` es el de [`time_locale`].
    pub fn twelve_hours(self, locale: &str) -> bool {
        match self.hours {
            Hours::Locale => locale.starts_with("en_US"),
            Hours::Twelve => true,
            Hours::TwentyFour => false,
        }
    }
}

/// Con qué costumbres se escriben la hora y la fecha, por ejemplo `es_AR.UTF-8`.
pub fn time_locale() -> String {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// Qué hacer cuando nadie usa el equipo. Los tiempos van en minutos; 0 es nunca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Power {
    pub screen_off: u16,
    pub suspend: u16,
    /// Los mismos, sin estar enchufado.
    pub screen_off_battery: u16,
    pub suspend_battery: u16,
    pub button: PowerAction,
    pub lid: PowerAction,
}

impl Default for Power {
    fn default() -> Self {
        Self {
            screen_off: 15,
            suspend: 0,
            screen_off_battery: 5,
            suspend_battery: 20,
            button: PowerAction::System,
            lid: PowerAction::System,
        }
    }
}

/// Lo que hacen el botón de encendido y la tapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerAction {
    /// Lo que tenga configurado systemd-logind.
    #[default]
    System,
    Nothing,
    Suspend,
    ShutDown,
}

/// Bloqueo y protector de pantalla.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lock {
    /// Programa que bloquea, por `ext-session-lock`.
    pub command: Vec<String>,
    /// Bloquear antes de suspender.
    pub on_suspend: bool,
    pub saver: Saver,
    /// Minutos sin uso hasta que aparece el protector.
    pub wait: u16,
    /// Pedir la contraseña al salir del protector.
    pub password: bool,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            command: vec![LOCKER.into()],
            on_suspend: true,
            saver: Saver::None,
            wait: 10,
            password: true,
        }
    }
}

/// El bloqueador de wlwm.
const LOCKER: &str = "wlwm-lock";

impl Lock {
    /// Otro bloqueador no tiene protector: se usa como está.
    pub fn saver_command(&self) -> Vec<String> {
        let mut command = self.command.clone();
        if command.first().is_some_and(|program| program.ends_with(LOCKER)) {
            command.push("--saver".into());
        }
        command
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Saver {
    #[default]
    None,
    /// Pantalla en negro.
    Blank,
    /// La hora sobre el fondo de pantalla.
    Clock,
}

/// Ajustes de un monitor. Los que no figuran usan su modo preferido, a la derecha del anterior.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    /// Nombre del conector, por ejemplo `HDMI-A-1`.
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// `ancho x alto`, con frecuencia opcional en Hz: `1920x1080` o `1920x1080@60`.
    #[serde(default, deserialize_with = "mode", skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(default = "one")]
    pub scale: f64,
    /// Cuánto se gira la imagen hacia la derecha, en grados: 0, 90, 180 o 270.
    #[serde(default, skip_serializing_if = "upright")]
    pub rotation: u16,
    /// Esquina superior izquierda, en píxeles lógicos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[i32; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub width: u16,
    pub height: u16,
    /// Hz.
    pub refresh: Option<f64>,
}

impl std::str::FromStr for Mode {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        parse_mode(text).ok_or(())
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)?;
        self.refresh.map_or(Ok(()), |refresh| write!(f, "@{refresh}"))
    }
}

impl Serialize for Mode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // Así la pide serde.
fn upright(rotation: &u16) -> bool {
    *rotation == 0
}

fn mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Mode>, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_mode(&text)
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom(format!("modo inválido `{text}`; se espera 1920x1080@60")))
}

fn parse_mode(text: &str) -> Option<Mode> {
    let (size, refresh) = match text.split_once('@') {
        Some((size, refresh)) => (size, Some(refresh.trim().parse().ok()?)),
        None => (text, None),
    };
    let (width, height) = size.split_once('x')?;
    let mode = Mode {
        width: width.trim().parse().ok()?,
        height: height.trim().parse().ok()?,
        refresh,
    };
    let valid = mode.width > 0 && mode.height > 0 && refresh.is_none_or(|hz| hz > 0.0 && hz < 1000.0);
    valid.then_some(mode)
}

impl Config {
    /// Verdadero si `other` solo cambia `[setup]`, lo que anota el primer inicio: no se ve.
    pub fn differs_only_in_setup(&self, other: &Self) -> bool {
        self.setup != other.setup
            && Self {
                setup: self.setup,
                ..other.clone()
            } == *self
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        config.validate()?;
        Ok(config)
    }

    /// Lee `path`. Si no existe, devuelve los valores por defecto.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let read = |source| Error::Read {
            path: path.to_owned(),
            source,
        };
        match fs::metadata(path) {
            Ok(data) if data.len() > MAX_BYTES => {
                return Err(read(io::Error::other("el archivo es demasiado grande")));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(read(error)),
            Ok(_) => {}
        }
        let text = fs::read_to_string(path).map_err(read)?;
        Self::parse(&text).map_err(|message| Error::Invalid {
            path: path.to_owned(),
            message,
        })
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!(
                "version = {}: este programa entiende la versión {VERSION}",
                self.version
            ));
        }
        if self.lock.command.first().is_none_or(String::is_empty) {
            return Err("lock.command: falta el programa que bloquea".into());
        }
        let wallpaper = &self.desktop.wallpaper;
        if !wallpaper.as_os_str().is_empty() && !wallpaper.is_absolute() {
            return Err(format!(
                "desktop.wallpaper = \"{}\": se espera una ruta absoluta",
                wallpaper.display()
            ));
        }
        for (field, speed) in [
            ("mouse.speed", self.mouse.speed),
            ("touchpad.speed", self.touchpad.speed),
        ] {
            if !(-1.0..=1.0).contains(&speed) {
                return Err(format!("{field} = {speed}: tiene que estar entre -1 y 1"));
            }
        }
        let accent = &self.appearance.accent;
        let digits = accent.strip_prefix('#').unwrap_or_default();
        if !accent.is_empty() && (digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())) {
            return Err(format!("appearance.accent = \"{accent}\": se espera #rrggbb"));
        }
        for output in &self.outputs {
            if !(0.5..=4.0).contains(&output.scale) {
                return Err(format!(
                    "outputs, {}: scale = {} tiene que estar entre 0.5 y 4",
                    output.name, output.scale
                ));
            }
            if !matches!(output.rotation, 0 | 90 | 180 | 270) {
                return Err(format!(
                    "outputs, {}: rotation = {} tiene que ser 0, 90, 180 o 270",
                    output.name, output.rotation
                ));
            }
            if output
                .position
                .is_some_and(|p| p.iter().any(|v| v.unsigned_abs() > 65_535))
            {
                return Err(format!("outputs, {}: position está fuera de rango", output.name));
            }
        }
        Ok(())
    }

    /// La misma, con los monitores de `outputs` en lugar de los suyos.
    pub fn with_outputs(&self, outputs: Vec<Output>) -> Result<Self, String> {
        let mut config = self.clone();
        for output in outputs {
            match config.outputs.iter_mut().find(|other| other.name == output.name) {
                Some(other) => *other = output,
                None => config.outputs.push(output),
            }
        }
        config.validate()?;
        Ok(config)
    }

    /// Atajos por defecto con los del usuario encima.
    pub fn bindings(&self) -> BTreeMap<Shortcut, Binding> {
        let mut all = shortcuts::defaults();
        all.extend(self.shortcuts.clone());
        all.retain(|_, binding| *binding != Binding::Action(Action::None));
        all
    }

    pub fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|output| output.name == name)
    }
}

/// `$XDG_CONFIG_HOME/wlwm/config.toml`, o su equivalente en `~/.config`.
pub fn default_path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")))?;
    Some(base.join("wlwm/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_first_start_notes_is_not_a_change() {
        let old = Config::default();
        let mut new = old.clone();
        assert!(!old.differs_only_in_setup(&new));
        new.setup.icons_xp_downloaded = 1;
        assert!(old.differs_only_in_setup(&new));
        new.programs.terminal = vec!["qterminal".into()];
        assert!(!old.differs_only_in_setup(&new));
    }

    #[test]
    fn empty_file_is_the_default() {
        assert_eq!(Config::parse(""), Ok(Config::default()));
    }

    #[test]
    fn missing_file_is_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Config::load(&dir.path().join("no-existe.toml")).unwrap(),
            Config::default()
        );
    }

    #[test]
    fn full_example() {
        let config = Config::parse(include_str!("../../../docs/config.example.toml")).unwrap();
        assert_eq!(config.keyboard.layout, "latam");
        let output = config.output("HDMI-A-1").unwrap();
        assert_eq!(output.scale, 1.25);
        assert_eq!(output.position, Some([1920, 0]));
        assert_eq!(
            output.mode,
            Some(Mode {
                width: 1920,
                height: 1080,
                refresh: Some(60.0)
            })
        );
        let bindings = config.bindings();
        assert_eq!(
            bindings.get(&"Super+T".parse().unwrap()),
            Some(&Binding::Run {
                run: vec!["foot".into()]
            })
        );
        assert!(!bindings.contains_key(&"Super+D".parse().unwrap()));
        assert_eq!(
            bindings.get(&"Alt+F4".parse().unwrap()),
            Some(&Binding::Action(Action::Close))
        );
    }

    #[test]
    fn errors_name_the_problem() {
        for (text, expected) in [
            ("version = 9", "version"),
            ("render = \"placa\"", "placa"),
            ("[appearance]\nmode = \"gris\"", "gris"),
            ("[desktop]\nwallpaper = \"fondo.png\"", "absoluta"),
            ("[mouse]\nspeed = 3.0", "mouse.speed"),
            ("[mouse]\nsped = 0.1", "sped"),
            ("[[outputs]]\nname = \"X\"\nscale = 0", "scale"),
            ("[[outputs]]\nname = \"X\"\nrotation = 45", "rotation"),
            ("[[outputs]]\nname = \"X\"\nmode = \"grande\"", "grande"),
            ("[shortcuts]\n\"Super+\" = \"close\"", "Super+"),
            ("[shortcuts]\n\"Hiper+A\" = \"close\"", "Hiper"),
            ("[shortcuts]\n\"Super+A\" = \"volar\"", "volar"),
            ("[shortcuts]\n\"Super+A\" = { run = [] }", "run"),
            ("[mouse", "line 1"),
        ] {
            let error = Config::parse(text).unwrap_err();
            assert!(error.contains(expected), "{text:?}: {error}");
        }
    }

    #[test]
    fn render_modes_are_written_the_same_everywhere() {
        for render in Render::ALL {
            let config = Config::parse(&format!("render = \"{}\"", render.name())).unwrap();
            assert_eq!(config.render, render);
            assert_eq!(render.name().parse(), Ok(render));
        }
        assert_eq!("CPU".parse::<Render>(), Err(()));
    }

    #[test]
    fn invalid_file_names_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "version = \"uno\"").unwrap();
        let error = Config::load(&path).unwrap_err().to_string();
        assert!(
            error.contains("config.toml") && error.contains("line 1"),
            "{error}"
        );
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(matches!(Config::load(&path), Err(Error::Read { .. })));
    }
}
