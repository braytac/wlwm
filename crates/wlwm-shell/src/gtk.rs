//! Aspecto de los programas GTK: tema, íconos, cursor y fuente.
//!
//! Se escribe por dos vías. Los programas abiertos cambian al momento con las claves de GSettings;
//! `settings.ini` vale donde no están. Lo que había antes queda en un archivo aparte, para volver.

use std::{
    collections::BTreeMap,
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};
use wlwm_theme::{Fonts, Themes};
use wlwm_xdg::{dirs::Dirs, themes};

use crate::store;

const SCHEMA: &str = "org.gnome.desktop.interface";
const SECTION: &str = "[Settings]";
const DEFAULT_CURSOR_SIZE: u32 = 24;
/// Empieza con punto para no figurar entre los temas que se pueden elegir.
const LIGHT_COPY: &str = ".wlwm-light-";
/// Lo que se le da a Qt para que vea un cambio antes del siguiente.
const RELOAD_PAUSE: Duration = Duration::from_millis(200);

/// Lo que se pide a los programas.
#[derive(Debug, Clone)]
pub struct Look {
    pub themes: Themes,
    pub fonts: Fonts,
    pub dark: bool,
    pub animations: bool,
}

pub enum Request {
    Apply(Look),
    /// Vuelve a lo que había antes del primer `Apply`.
    Restore,
}

/// Atiende los pedidos en un hilo aparte: escribe en el disco y espera a otros programas.
pub fn start(dirs: Dirs, backup: PathBuf) -> Sender<Request> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let gtk = Gtk {
            file: dirs.config.join("gtk-3.0/settings.ini"),
            dirs,
            backup,
            keys: GSettings,
            nested: std::env::var_os(wlwm_ipc::NESTED).is_some(),
        };
        while let Ok(mut request) = receiver.recv() {
            // Si se acumularon, solo importa el último.
            while let Ok(newer) = receiver.try_recv() {
                request = newer;
            }
            let result = match request {
                Request::Apply(look) => gtk.apply(&look),
                Request::Restore => gtk.restore(),
            };
            if let Err(error) = result {
                error!(%error, "no se pudo cambiar el aspecto de los programas GTK");
            }
        }
    });
    sender
}

/// Claves de `SCHEMA`. Los valores van como texto de GVariant.
trait Keys {
    /// `None` si nadie la cambió.
    fn get(&self, key: &str) -> io::Result<Option<String>>;
    /// `None` la deja como si nadie la hubiera cambiado.
    fn set(&self, key: &str, value: Option<&str>) -> io::Result<()>;
}

struct GSettings;

impl GSettings {
    fn run(&self, defaults: bool, args: &[&str]) -> io::Result<String> {
        let mut command = Command::new("gsettings");
        command.args(args).stdin(Stdio::null());
        if defaults {
            // Empieza vacío, así que da los valores de fábrica.
            command.env("GSETTINGS_BACKEND", "memory");
        }
        let output = command.output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            return Err(io::Error::other(format!("gsettings: {}", message.trim())));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}

impl Keys for GSettings {
    fn get(&self, key: &str) -> io::Result<Option<String>> {
        let value = self.run(false, &["get", SCHEMA, key])?;
        Ok((value != self.run(true, &["get", SCHEMA, key])?).then_some(value))
    }

    fn set(&self, key: &str, value: Option<&str>) -> io::Result<()> {
        match value {
            Some(value) => self.run(false, &["set", SCHEMA, key, value]),
            None => self.run(false, &["reset", SCHEMA, key]),
        }
        .map(drop)
    }
}

/// Lo que había antes. Una clave que falta no estaba puesta.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Backup {
    /// Existía `settings.ini`.
    file: bool,
    settings: BTreeMap<String, String>,
    /// `None` si GSettings no andaba. Entonces no se lo toca.
    gsettings: Option<BTreeMap<String, String>>,
}

/// Valores nuevos para cada vía.
struct Values {
    settings: Vec<(&'static str, Option<String>)>,
    gsettings: Vec<(&'static str, Option<String>)>,
}

struct Gtk<K> {
    dirs: Dirs,
    file: PathBuf,
    backup: PathBuf,
    keys: K,
    /// Dentro de otro escritorio solo se escribe en GSettings, que ahí es propio: `settings.ini` y el
    /// respaldo son los de afuera.
    nested: bool,
}

impl<K: Keys> Gtk<K> {
    fn apply(&self, look: &Look) -> io::Result<()> {
        let mut values = self.values(look);
        if self.nested {
            if !look.dark && self.outside_prefers_dark() {
                self.use_light_copy(&mut values);
            }
            let before = self.keys.get("icon-theme")?;
            self.reload_icons(before.as_deref().map(|name| name.trim_matches('\'')), &values);
            self.set_keys(&values);
            info!(icons = ?values.settings[1].1, "se cambió el aspecto de los programas GTK de la ventana");
            return Ok(());
        }
        let text = self.read()?;
        let backup = self.back_up(text.as_deref(), &values)?;
        let text = text.unwrap_or_default();
        let new = edit(&text, &values.settings);
        if new != text {
            self.write(&new)?;
        }
        if backup.gsettings.is_some() {
            self.reload_icons(value(&text, "gtk-icon-theme-name"), &values);
            self.set_keys(&values);
        }
        info!(theme = ?values.settings[0].1, "se cambió el aspecto de los programas GTK");
        Ok(())
    }

    /// `settings.ini` es el del escritorio de afuera.
    fn outside_prefers_dark(&self) -> bool {
        let text = self.read().ok().flatten().unwrap_or_default();
        matches!(
            value(&text, "gtk-application-prefer-dark-theme"),
            Some("1" | "true")
        )
    }

    /// Con `prefer-dark` puesto, GTK da la variante oscura de cualquier tema, y por GSettings no se
    /// puede pedir otra cosa. Una copia sin esa variante se ve clara igual.
    fn use_light_copy(&self, values: &mut Values) {
        let Some(theme) = values.settings[0].1.clone() else {
            return;
        };
        match self.light_copy(&theme) {
            Ok(Some(copy)) => {
                values.gsettings[0].1 = Some(quote(&copy));
                values.settings[0].1 = Some(copy);
            }
            Ok(None) => {}
            Err(error) => warn!(%error, theme, "el tema va a usar su variante oscura"),
        }
    }

    /// Nombre de la copia: un tema que solo trae el CSS claro de `theme`.
    fn light_copy(&self, theme: &str) -> io::Result<Option<String>> {
        let (Some(css), Some(data)) = (themes::gtk_css(&self.dirs, theme), self.dirs.data.first()) else {
            return Ok(None);
        };
        let name = format!("{LIGHT_COPY}{theme}");
        let folder = data.join("themes").join(&name).join("gtk-3.0");
        fs::create_dir_all(&folder)?;
        let escaped = css.replace('\\', "\\\\").replace('"', "\\\"");
        store::write(&folder.join("gtk.css"), &format!("@import url(\"{escaped}\");\n"))?;
        // GTK carga los recursos de un tema solo si están al lado del CSS que abre.
        let resources = Path::new(&css).with_file_name("gtk.gresource");
        let link = folder.join("gtk.gresource");
        match fs::remove_file(&link) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if resources.is_file() {
            symlink(resources, link)?;
        }
        Ok(Some(name))
    }

    /// Los programas Qt abiertos releen los íconos solo cuando cambia el nombre del tema de GTK, y con
    /// los que haya en ese momento. Por eso, cuando cambian los íconos, van primero, después otro tema
    /// y, al escribir el resto, el definitivo. Hace falta también si el definitivo es el mismo de antes,
    /// como entre XP y 7.
    fn reload_icons(&self, before: Option<&str>, values: &Values) {
        let new = |key| {
            values
                .settings
                .iter()
                .find(|(name, _)| *name == key)?
                .1
                .as_deref()
        };
        let (Some(theme), Some(icons)) = (new("gtk-theme-name"), new("gtk-icon-theme-name")) else {
            return;
        };
        // La primera vez no hay con qué comparar.
        if before.is_none_or(|before| before == icons) {
            return;
        }
        for (key, value) in [("icon-theme", icons), ("gtk-theme", stand_in(theme))] {
            if let Err(error) = self.keys.set(key, Some(&quote(value))) {
                warn!(key, %error, "no se pudo cambiar");
            }
            thread::sleep(RELOAD_PAUSE);
        }
    }

    fn set_keys(&self, values: &Values) {
        for (key, value) in &values.gsettings {
            if value.is_some()
                && let Err(error) = self.keys.set(key, value.as_deref())
            {
                warn!(key, %error, "no se pudo cambiar");
            }
        }
    }

    /// Los temas que no están instalados quedan como estaban.
    fn values(&self, look: &Look) -> Values {
        let owned = |name: Option<&str>| name.map(str::to_owned);
        let gtk = owned(themes::gtk(&self.dirs, &look.themes.gtk));
        let icons = owned(themes::icons(&self.dirs, &look.themes.icons));
        let cursor = owned(themes::cursor(&self.dirs, &look.themes.cursor));
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .unwrap_or(DEFAULT_CURSOR_SIZE);
        // La skin mide en píxeles; GTK, en puntos de 1/72 de pulgada con 96 píxeles por pulgada.
        let points = look.fonts.size * 72.0 / 96.0;
        let font = format!("{}, {points}", look.fonts.family.join(","));
        // Un programa abierto no vuelve a leer `prefer-dark`: si el tema ya es oscuro, no se pide, para
        // que al pasar a claro no siga usando la variante oscura.
        let prefer_dark = look.dark && !gtk.as_deref().is_some_and(is_dark);
        let scheme = if look.dark { "prefer-dark" } else { "default" };
        let quoted = |value: &Option<String>| value.as_deref().map(quote);
        Values {
            gsettings: vec![
                ("gtk-theme", quoted(&gtk)),
                ("icon-theme", quoted(&icons)),
                ("cursor-theme", quoted(&cursor)),
                ("cursor-size", Some(size.to_string())),
                ("font-name", Some(quote(&font))),
                ("color-scheme", Some(quote(scheme))),
                ("enable-animations", Some(look.animations.to_string())),
            ],
            settings: vec![
                ("gtk-theme-name", gtk),
                ("gtk-icon-theme-name", icons),
                ("gtk-cursor-theme-name", cursor),
                ("gtk-cursor-theme-size", Some(size.to_string())),
                ("gtk-font-name", Some(font)),
                (
                    "gtk-application-prefer-dark-theme",
                    Some(u8::from(prefer_dark).to_string()),
                ),
                (
                    "gtk-enable-animations",
                    Some(u8::from(look.animations).to_string()),
                ),
            ],
        }
    }

    /// Guarda lo que hay, salvo que ya esté guardado. Sin respaldo no se cambia nada.
    fn back_up(&self, text: Option<&str>, values: &Values) -> io::Result<Backup> {
        let saved = self.saved()?;
        let new = saved.is_none();
        let mut backup = saved.unwrap_or_else(|| Backup {
            file: text.is_some(),
            settings: values
                .settings
                .iter()
                .filter_map(|(key, _)| Some((key.to_string(), value(text?, key)?.to_owned())))
                .collect(),
            gsettings: None,
        });
        let missing = backup.gsettings.is_none();
        if missing {
            backup.gsettings = self
                .read_keys(values)
                .inspect_err(|error| warn!(%error, "los programas GTK abiertos no van a cambiar"))
                .ok();
        }
        if new || (missing && backup.gsettings.is_some()) {
            let text = toml::to_string(&backup).map_err(io::Error::other)?;
            store::write(&self.backup, &text)?;
        }
        Ok(backup)
    }

    fn read_keys(&self, values: &Values) -> io::Result<BTreeMap<String, String>> {
        let mut found = BTreeMap::new();
        for (index, (key, _)) in values.gsettings.iter().enumerate() {
            match self.keys.get(key) {
                Ok(Some(value)) => drop(found.insert(key.to_string(), value)),
                Ok(None) => {}
                // Las versiones viejas no tienen todas las claves, pero la primera sí.
                Err(error) if index == 0 => return Err(error),
                Err(error) => warn!(key, %error, "no se pudo leer"),
            }
        }
        Ok(found)
    }

    fn saved(&self) -> io::Result<Option<Backup>> {
        match fs::read_to_string(&self.backup) {
            Ok(text) => toml::from_str(&text).map(Some).map_err(|error| {
                let path = self.backup.display();
                io::Error::other(format!("{path}: {}", error.message()))
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn restore(&self) -> io::Result<()> {
        let Some(backup) = self.saved()? else {
            return Ok(());
        };
        let before = |saved: &BTreeMap<String, String>, keys: &[&'static str]| {
            let values = keys.iter().map(|key| (*key, saved.get(*key).cloned()));
            values.collect::<Vec<_>>()
        };
        let text = self.read()?.unwrap_or_default();
        let old = edit(
            &text,
            &before(
                &backup.settings,
                &[
                    "gtk-theme-name",
                    "gtk-icon-theme-name",
                    "gtk-cursor-theme-name",
                    "gtk-cursor-theme-size",
                    "gtk-font-name",
                    "gtk-application-prefer-dark-theme",
                    "gtk-enable-animations",
                ],
            ),
        );
        if !backup.file && old.trim() == SECTION {
            fs::remove_file(&self.file)?;
        } else if old != text {
            self.write(&old)?;
        }
        if let Some(saved) = &backup.gsettings {
            let keys = [
                "gtk-theme",
                "icon-theme",
                "cursor-theme",
                "cursor-size",
                "font-name",
                "color-scheme",
                "enable-animations",
            ];
            for (key, value) in before(saved, &keys) {
                self.keys.set(key, value.as_deref())?;
            }
        }
        // Al final: si algo falló, se puede volver a intentar.
        fs::remove_file(&self.backup)?;
        info!("volvió el aspecto anterior de los programas GTK");
        Ok(())
    }

    fn read(&self) -> io::Result<Option<String>> {
        match fs::read_to_string(&self.file) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Si es un enlace, escribe donde apunta.
    fn write(&self, text: &str) -> io::Result<()> {
        let real = fs::canonicalize(&self.file);
        store::write(real.as_deref().unwrap_or(&self.file), text)
    }
}

/// Un tema que es oscuro aunque no se pida la variante oscura.
fn is_dark(theme: &str) -> bool {
    theme.to_lowercase().contains("dark")
}

/// Otro tema, claro u oscuro como `theme`, para pasar por él un momento.
fn stand_in(theme: &str) -> &'static str {
    // `wlwm-dark` viene con wlwm; `Default` es otro nombre del Adwaita que trae GTK.
    let [first, second] = if is_dark(theme) {
        ["wlwm-dark", "Adwaita-dark"]
    } else {
        ["Adwaita", "Default"]
    };
    if theme == first { second } else { first }
}

/// Texto de GVariant.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Clave y valor de una línea `clave=valor`.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim())).filter(|(key, _)| !key.starts_with(['#', ';']))
}

/// Líneas de la sección `[Settings]`: índices de la primera y de la que sigue a la última.
fn section(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|line| line.trim() == SECTION)? + 1;
    let length = lines[start..]
        .iter()
        .position(|line| line.trim_start().starts_with('['));
    Some((start, length.map_or(lines.len(), |length| start + length)))
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let lines: Vec<&str> = text.lines().collect();
    let (start, end) = section(&lines)?;
    let mut entries = lines[start..end].iter().rev().filter_map(|line| entry(line));
    entries.find(|(name, _)| *name == key).map(|(_, value)| value)
}

/// Cambia o quita claves de `[Settings]` y deja lo demás como estaba.
fn edit(text: &str, changes: &[(&str, Option<String>)]) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    if section(&lines).is_none() {
        lines.push(SECTION);
    }
    let (start, mut end) = section(&lines).unwrap_or((lines.len(), lines.len()));
    // Lo nuevo va antes de las líneas en blanco que separan de la sección siguiente.
    while end > start && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let mut new: Vec<String> = lines[..start].iter().map(|line| line.to_string()).collect();
    let mut placed = Vec::new();
    for line in &lines[start..end] {
        let change = entry(line).and_then(|(key, _)| changes.iter().find(|(name, _)| *name == key));
        match change {
            None => new.push(line.to_string()),
            Some((key, value)) => {
                if let Some(value) = value
                    && !placed.contains(key)
                {
                    new.push(format!("{key}={value}"));
                }
                placed.push(key);
            }
        }
    }
    for (key, value) in changes {
        if let Some(value) = value
            && !placed.contains(key)
        {
            new.push(format!("{key}={value}"));
        }
    }
    new.extend(lines[end..].iter().map(|line| line.to_string()));
    new.join("\n") + "\n"
}

/// Dónde se guarda lo que había antes.
pub fn backup_path(store: &Path) -> PathBuf {
    store.with_file_name("gtk-backup.toml")
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct Memory {
        broken: bool,
        values: RefCell<BTreeMap<String, String>>,
        /// Lo que se fue cambiando, en orden.
        log: RefCell<Vec<(String, Option<String>)>>,
    }

    impl Keys for Memory {
        fn get(&self, key: &str) -> io::Result<Option<String>> {
            if self.broken {
                return Err(io::Error::other("no anda"));
            }
            Ok(self.values.borrow().get(key).cloned())
        }

        fn set(&self, key: &str, value: Option<&str>) -> io::Result<()> {
            assert!(!self.broken);
            self.log.borrow_mut().push((key.into(), value.map(str::to_owned)));
            let mut values = self.values.borrow_mut();
            match value {
                Some(value) => values.insert(key.into(), value.into()),
                None => values.remove(key),
            };
            Ok(())
        }
    }

    fn gtk(home: &Path) -> Gtk<Memory> {
        let dirs = Dirs {
            home: home.to_owned(),
            config: home.join("config"),
            data: vec![home.join("data")],
            config_system: Vec::new(),
        };
        Gtk {
            file: dirs.config.join("gtk-3.0/settings.ini"),
            backup: home.join("state/gtk-backup.toml"),
            dirs,
            keys: Memory::default(),
            nested: false,
        }
    }

    fn look(theme: &str, dark: bool) -> Look {
        Look {
            themes: Themes {
                gtk: vec!["Falta".into(), theme.into()],
                icons: vec!["Falta".into()],
                cursor: Vec::new(),
            },
            fonts: Fonts {
                family: vec!["Una".into(), "Otra".into()],
                size: 12.0,
            },
            dark,
            animations: !dark,
        }
    }

    #[test]
    fn what_was_there_comes_back() {
        let home = tempfile::tempdir().unwrap();
        let gtk = gtk(home.path());
        let before = "# mío\n[Settings]\ngtk-theme-name = Viejo\ngtk-menu-images=1\n\n[Otra]\nx=1\n";
        fs::create_dir_all(gtk.file.parent().unwrap()).unwrap();
        fs::write(&gtk.file, before).unwrap();
        gtk.keys.set("gtk-theme", Some("'Viejo'")).unwrap();
        gtk.keys.set("scaling-factor", Some("2")).unwrap();
        let keys = gtk.keys.values.borrow().clone();

        // Cambiar dos veces no pisa el respaldo.
        gtk.apply(&look("Adwaita", false)).unwrap();
        let dark = home.path().join("data/themes/Uno-Dark/gtk-3.0/gtk.css");
        fs::create_dir_all(dark.parent().unwrap()).unwrap();
        fs::write(dark, "").unwrap();
        gtk.apply(&look("Uno-Dark", true)).unwrap();
        let text = fs::read_to_string(&gtk.file).unwrap();
        assert_eq!(value(&text, "gtk-theme-name"), Some("Uno-Dark"));
        assert_eq!(value(&text, "gtk-font-name"), Some("Una,Otra, 9"));
        assert_eq!(value(&text, "gtk-application-prefer-dark-theme"), Some("0"));
        assert_eq!(value(&text, "gtk-enable-animations"), Some("0"));
        assert_eq!(value(&text, "gtk-icon-theme-name"), None);
        assert!(text.starts_with("# mío\n") && text.ends_with("\n\n[Otra]\nx=1\n"));
        let now = gtk.keys.values.borrow().clone();
        assert_eq!(now["gtk-theme"], "'Uno-Dark'");
        assert_eq!(now["color-scheme"], "'prefer-dark'");
        assert_eq!(now["enable-animations"], "false");
        assert_eq!(now["scaling-factor"], "2");
        assert!(!now.contains_key("icon-theme"));

        gtk.restore().unwrap();
        let text = fs::read_to_string(&gtk.file).unwrap();
        assert_eq!(text, before.replace(" = ", "="));
        assert_eq!(*gtk.keys.values.borrow(), keys);
        assert!(!gtk.backup.exists());
        // Sin respaldo no hay nada que hacer.
        gtk.restore().unwrap();
    }

    #[test]
    fn a_theme_for_both_modes_is_asked_for_its_dark_variant() {
        let home = tempfile::tempdir().unwrap();
        let gtk = gtk(home.path());
        for dark in [true, false] {
            gtk.apply(&look("Adwaita", dark)).unwrap();
            let text = fs::read_to_string(&gtk.file).unwrap();
            let expected = if dark { "1" } else { "0" };
            assert_eq!(value(&text, "gtk-application-prefer-dark-theme"), Some(expected));
        }
    }

    #[test]
    fn a_file_that_did_not_exist_goes_away() {
        let home = tempfile::tempdir().unwrap();
        let gtk = gtk(home.path());
        gtk.apply(&look("Adwaita", false)).unwrap();
        assert!(gtk.file.exists());
        gtk.restore().unwrap();
        assert!(!gtk.file.exists());
        assert!(gtk.keys.values.borrow().is_empty());
    }

    #[test]
    fn without_gsettings_only_the_file_changes() {
        let home = tempfile::tempdir().unwrap();
        let mut gtk = gtk(home.path());
        gtk.keys.broken = true;
        gtk.apply(&look("Adwaita", false)).unwrap();
        assert!(gtk.file.exists());
        gtk.restore().unwrap();
        // Si aparece después, se guarda lo que tenía antes de tocarlo.
        gtk.apply(&look("Adwaita", false)).unwrap();
        gtk.keys.broken = false;
        gtk.keys.set("gtk-theme", Some("'Viejo'")).unwrap();
        gtk.apply(&look("Adwaita", false)).unwrap();
        gtk.restore().unwrap();
        assert_eq!(gtk.keys.values.borrow()["gtk-theme"], "'Viejo'");
    }

    #[test]
    fn nested_only_changes_its_own_keys() {
        let home = tempfile::tempdir().unwrap();
        let mut gtk = gtk(home.path());
        gtk.nested = true;
        fs::create_dir_all(gtk.file.parent().unwrap()).unwrap();
        let outside = "[Settings]\ngtk-icon-theme-name=breeze-dark\n";
        fs::write(&gtk.file, outside).unwrap();
        gtk.apply(&look("Adwaita", false)).unwrap();
        assert_eq!(gtk.keys.values.borrow()["gtk-theme"], "'Adwaita'");
        assert_eq!(fs::read_to_string(&gtk.file).unwrap(), outside);
        assert!(!gtk.backup.exists());
    }

    #[test]
    fn nested_stays_light_when_the_outer_desktop_prefers_dark() {
        let home = tempfile::tempdir().unwrap();
        let mut gtk = gtk(home.path());
        gtk.nested = true;
        fs::create_dir_all(gtk.file.parent().unwrap()).unwrap();
        fs::write(&gtk.file, "[Settings]\ngtk-application-prefer-dark-theme=1\n").unwrap();
        let theme = home.path().join("data/themes/Uno/gtk-3.20");
        fs::create_dir_all(&theme).unwrap();
        for name in ["gtk.css", "gtk-dark.css", "gtk.gresource"] {
            fs::write(theme.join(name), "").unwrap();
        }
        let old = theme.with_file_name("gtk-3.0");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("gtk.css"), "").unwrap();
        let copy = home.path().join("data/themes/.wlwm-light-Uno/gtk-3.0");
        // Dos veces: la copia ya existe.
        for _ in 0..2 {
            gtk.apply(&look("Uno", false)).unwrap();
            assert_eq!(gtk.keys.values.borrow()["gtk-theme"], "'.wlwm-light-Uno'");
        }
        let css = fs::read_to_string(copy.join("gtk.css")).unwrap();
        assert_eq!(
            css,
            format!("@import url(\"{}\");\n", theme.join("gtk.css").display())
        );
        assert!(copy.join("gtk.gresource").is_symlink());
        assert!(!copy.join("gtk-dark.css").exists());
        // En oscuro, el tema tal cual.
        gtk.apply(&look("Uno", true)).unwrap();
        assert_eq!(gtk.keys.values.borrow()["gtk-theme"], "'Uno'");
    }

    #[test]
    fn nothing_changes_without_a_backup() {
        let home = tempfile::tempdir().unwrap();
        let gtk = gtk(home.path());
        fs::create_dir_all(gtk.backup.parent().unwrap()).unwrap();
        fs::write(&gtk.backup, "esto no es un respaldo").unwrap();
        assert!(gtk.apply(&look("Adwaita", false)).is_err());
        assert!(!gtk.file.exists() && gtk.keys.values.borrow().is_empty());
    }

    #[test]
    fn new_icons_go_through_another_theme() {
        let home = tempfile::tempdir().unwrap();
        let gtk = gtk(home.path());
        for name in ["Unos", "Otros"] {
            let index = home.path().join(format!("data/icons/{name}/index.theme"));
            fs::create_dir_all(index.parent().unwrap()).unwrap();
            fs::write(index, format!("[Icon Theme]\nName={name}\n")).unwrap();
        }
        let with = |icons: &str| {
            let mut look = look("Adwaita", false);
            look.themes.icons = vec![icons.into()];
            gtk.keys.log.borrow_mut().clear();
            gtk.apply(&look).unwrap();
            let log = gtk.keys.log.borrow();
            let themes = log
                .iter()
                .filter(|(key, _)| key == "gtk-theme" || key == "icon-theme");
            themes.filter_map(|(_, value)| value.clone()).collect::<Vec<_>>()
        };
        assert_eq!(with("Unos"), ["'Adwaita'", "'Unos'"]);
        // Sin cambios no hace falta.
        assert_eq!(with("Unos"), ["'Adwaita'", "'Unos'"]);
        assert_eq!(with("Otros"), ["'Otros'", "'Default'", "'Adwaita'", "'Otros'"]);
        // Si además cambia el tema, los íconos van antes que el definitivo.
        let theme = home.path().join("data/themes/Nuevo/gtk-3.0/gtk.css");
        fs::create_dir_all(theme.parent().unwrap()).unwrap();
        fs::write(theme, "").unwrap();
        let mut both = look("Nuevo", false);
        both.themes.icons = vec!["Unos".into()];
        gtk.keys.log.borrow_mut().clear();
        gtk.apply(&both).unwrap();
        let log = gtk.keys.log.borrow();
        let order: Vec<_> = log.iter().take(3).map(|(key, _)| key.as_str()).collect();
        assert_eq!(order, ["icon-theme", "gtk-theme", "gtk-theme"]);
        assert_eq!(gtk.keys.values.borrow()["gtk-theme"], "'Nuevo'");
    }

    #[test]
    fn the_stand_in_is_another_theme_of_the_same_shade() {
        for theme in ["Windows-10", "Windows-10-Dark", "Adwaita", "wlwm-dark"] {
            assert_ne!(stand_in(theme), theme);
            assert_eq!(is_dark(stand_in(theme)), is_dark(theme));
        }
    }

    #[test]
    fn quotes_are_escaped() {
        assert_eq!(quote(r"a'b\c"), r"'a\'b\\c'");
    }
}
