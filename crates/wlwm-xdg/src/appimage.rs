//! Asocia tipos de archivo a los AppImage de Craft que haya en `~/Applications`.
//!
//! Un AppImage no instala nada, y ni ArtCraft Launcher ni el propio programa dejan declarado qué
//! abre. Acá se saca esa lista de adentro del AppImage y se la publica en la carpeta del usuario,
//! en una entrada aparte que no sale en el menú. Solo se declaran los tipos que no abre ningún otro
//! programa instalado.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

use tracing::{info, warn};

use crate::{apps::Apps, dirs::Dirs, entry::Entry, locale::Locale, read_text, write_text};

/// Los únicos que se miran: sacar la lista ejecuta el comienzo del archivo.
const CRAFT: [&str; 18] = [
    "anicraft",
    "artcraft",
    "cadcraft",
    "craft-anything",
    "deckcraft",
    "designcraft",
    "effectcraft",
    "figcraft",
    "filmcraft",
    "gridcraft",
    "lightcraft",
    "materialcraft",
    "pdfcraft",
    "photocraft",
    "soundcraft",
    "texturecraft",
    "vectorcraft",
    "wordcraft",
];
const PREFIX: &str = "wlwm-craft-";
/// Id de las entradas que escriben los propios programas y su lanzador.
const THEIRS: &str = "ai.storyteller.";
const MAX_BYTES: u64 = 1 << 20;
const PATIENCE: Duration = Duration::from_secs(20);

/// Si la entrada es de un programa de Craft, propia o de wlwm.
pub(crate) fn is_craft(id: &str) -> bool {
    id.starts_with(PREFIX) || id.starts_with(THEIRS)
}

/// Donde los dejan ArtCraft Launcher y, por costumbre, el resto.
pub fn folder(dirs: &Dirs) -> PathBuf {
    dirs.home.join("Applications")
}

/// Pone las asociaciones de acuerdo con lo que hay en [`folder`].
pub fn associate(dirs: &Dirs, locale: &Locale) {
    let data = &dirs.data[0];
    let found = newest(&folder(dirs));
    let others = handled(dirs, locale);
    let mut changed = false;
    for app in CRAFT {
        let files = Files::new(data, app);
        match found.get(app) {
            Some(appimage) => match publish(data, &files, appimage, &others, locale) {
                Ok(wrote) => changed |= wrote,
                Err(error) => warn!(path = %appimage.display(), %error, "no se pudo asociar"),
            },
            None => changed |= files.remove(),
        }
    }
    if changed {
        // Sin estas dos cachés, GLib (y con ella pcmanfm) no ve lo nuevo. Si faltan, wlwm igual.
        update("update-mime-database", &data.join("mime"));
        update("update-desktop-database", &data.join("applications"));
    }
}

/// El AppImage ejecutable más nuevo de cada programa.
fn newest(folder: &Path) -> BTreeMap<&'static str, PathBuf> {
    let mut found: BTreeMap<&'static str, (SystemTime, PathBuf)> = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(app) = name.to_str().and_then(app_of) else {
            continue;
        };
        let path = entry.path();
        let Ok(data) = fs::metadata(&path) else {
            continue;
        };
        // Sin permiso de ejecución todavía no es un programa que el usuario haya querido usar.
        if !data.is_file() || data.permissions().mode() & 0o111 == 0 {
            continue;
        }
        let modified = data.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if found.get(app).is_none_or(|(time, _)| modified > *time) {
            found.insert(app, (modified, path));
        }
    }
    found.into_iter().map(|(app, (_, path))| (app, path)).collect()
}

/// `photocraft-0.25.0-linux-x86_64.AppImage` es de `photocraft`.
fn app_of(name: &str) -> Option<&'static str> {
    let stem = name.strip_suffix(".AppImage")?.to_ascii_lowercase();
    CRAFT.into_iter().find(|app| {
        stem.strip_prefix(app).is_some_and(|rest| {
            rest.is_empty()
                || rest.strip_prefix(['-', '_']).is_some_and(|version| {
                    version
                        .trim_start_matches('v')
                        .starts_with(|c: char| c.is_ascii_digit())
                })
        })
    })
}

/// Tipos que ya abre algún programa que no es de Craft.
fn handled(dirs: &Dirs, locale: &Locale) -> HashSet<String> {
    Apps::scan(dirs, locale)
        .iter()
        .filter(|(id, _)| !is_craft(id))
        .flat_map(|(_, entry)| entry.mime_types.clone())
        .collect()
}

/// Lo que se escribe por cada programa.
struct Files {
    app: &'static str,
    /// La entrada apunta a este enlace y no al AppImage: el `AppRun` de cada programa no crea su
    /// entrada del menú si otra nombra el archivo.
    link: PathBuf,
    desktop: PathBuf,
    types: PathBuf,
}

impl Files {
    fn new(data: &Path, app: &'static str) -> Self {
        Self {
            app,
            link: data.join("wlwm/craft").join(app),
            desktop: data.join(format!("applications/{PREFIX}{app}.desktop")),
            types: data.join(format!("mime/packages/{PREFIX}{app}.xml")),
        }
    }

    /// Verdadero si había algo.
    fn remove(&self) -> bool {
        let link = fs::remove_file(&self.link).is_ok();
        let desktop = fs::remove_file(&self.desktop).is_ok();
        let types = fs::remove_file(&self.types).is_ok();
        link || desktop || types
    }
}

/// Verdadero si cambió algo.
fn publish(
    data: &Path,
    files: &Files,
    appimage: &Path,
    others: &HashSet<String>,
    locale: &Locale,
) -> io::Result<bool> {
    let scratch = Scratch::new(data.join(format!("wlwm/craft/.{}.{}", files.app, std::process::id())))?;
    let inside = format!("{THEIRS}{}", files.app);
    let desktop = format!("usr/share/applications/{inside}.desktop");
    let types = format!("usr/share/mime/packages/{inside}.xml");
    extract(appimage, &desktop, &scratch.0)?;
    extract(appimage, &types, &scratch.0)?;
    let extracted = scratch.0.join("squashfs-root");
    let entry = Entry::load(&extracted.join(desktop), locale).map_err(io::Error::other)?;

    let mut changed = false;
    if fs::read_link(&files.link).ok().as_deref() != Some(appimage) {
        let _ = fs::remove_file(&files.link);
        fs::create_dir_all(files.link.parent().unwrap_or(data))?;
        symlink(appimage, &files.link)?;
        changed = true;
    }
    changed |= match read_text(&extracted.join(types), MAX_BYTES) {
        Ok(text) => write_new(&files.types, &text)?,
        Err(_) => fs::remove_file(&files.types).is_ok(),
    };
    let mimes: String = entry
        .mime_types
        .iter()
        .filter(|mime| !others.contains(*mime))
        .map(|mime| format!("{mime};"))
        .collect();
    changed |= if mimes.is_empty() {
        fs::remove_file(&files.desktop).is_ok()
    } else {
        let link = files.link.to_str().and_then(quote);
        let link = link.ok_or_else(|| io::Error::other("la ruta no se puede escribir en Exec"))?;
        let name = entry.name.replace('\\', "\\\\").replace('\n', " ");
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={link} %F\nIcon={inside}\n\
             NoDisplay=true\nMimeType={mimes}\n"
        );
        write_new(&files.desktop, &text)?
    };
    if changed {
        info!(programa = files.app, path = %appimage.display(), "tipos de archivo asociados");
    }
    Ok(changed)
}

fn write_new(path: &Path, text: &str) -> io::Result<bool> {
    if read_text(path, MAX_BYTES).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    write_text(path, text)?;
    Ok(true)
}

/// Un argumento de `Exec` entre comillas, con los dos escapes que pide la especificación.
fn quote(text: &str) -> Option<String> {
    if text.chars().any(|c| c.is_control() || c == '=') {
        return None;
    }
    let mut quoted = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    Some(quoted)
}

/// Carpeta de paso, que se borra al terminar.
struct Scratch(PathBuf);

impl Scratch {
    fn new(path: PathBuf) -> io::Result<Self> {
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Saca un archivo sin montar el AppImage ni abrir el programa.
fn extract(appimage: &Path, file: &str, folder: &Path) -> io::Result<()> {
    let child = Command::new(appimage)
        .args(["--appimage-extract", file])
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    wait(child)
}

fn update(program: &str, folder: &Path) {
    let result = Command::new(program)
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .and_then(wait);
    if let Err(error) = result {
        warn!(program, %error, "no se pudo actualizar una caché");
    }
}

/// No mira cómo terminó: la sesión recoge a cualquier hijo suyo y puede ganar de mano. Lo que
/// importa es lo que quedó escrito.
fn wait(mut child: Child) -> io::Result<()> {
    let start = Instant::now();
    while let Ok(None) = child.try_wait() {
        if start.elapsed() > PATIENCE {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mime::{Defaults, Types};

    /// Un guion que responde a `--appimage-extract` como un AppImage.
    fn appimage(path: &Path, mimes: &str) {
        let script = format!(
            "#!/bin/sh\nmkdir -p \"squashfs-root/${{2%/*}}\"\ncase $2 in\n*.desktop) printf \
             '[Desktop Entry]\\nType=Application\\nName=PhotoCraft\\nExec=photocraft %%F\\n\
             MimeType={mimes}\\n' >\"squashfs-root/$2\";;\n*.xml) echo '<mime-info/>' \
             >\"squashfs-root/$2\";;\nesac\n"
        );
        fs::write(path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn names() {
        for (name, app) in [
            ("photocraft-0.25.0-linux-x86_64.AppImage", Some("photocraft")),
            ("PhotoCraft.AppImage", Some("photocraft")),
            ("craft-anything-1.0.AppImage", Some("craft-anything")),
            ("artcraft-launcher-0.21.3-linux-x86_64.AppImage", None),
            ("photocraft-0.25.0.AppImage.zsync", None),
            ("otro-1.0.AppImage", None),
        ] {
            assert_eq!(app_of(name), app, "{name}");
        }
    }

    #[test]
    fn only_what_nobody_else_opens() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("una casa");
        let dirs = Dirs::from(|name| match name {
            "HOME" => Some(home.clone().into_os_string()),
            "XDG_DATA_DIRS" => Some(root.path().join("system").into_os_string()),
            _ => None,
        });
        let system = root.path().join("system/applications");
        fs::create_dir_all(&system).unwrap();
        fs::write(
            system.join("visor.desktop"),
            "[Desktop Entry]\nType=Application\nName=Visor\nExec=visor %f\nMimeType=image/png;\n",
        )
        .unwrap();
        fs::create_dir_all(folder(&dirs)).unwrap();
        let file = folder(&dirs).join("photocraft-1.0-linux-x86_64.AppImage");
        appimage(&file, "image/vnd.adobe.photoshop;image/png;");
        let locale = Locale::new("es");

        associate(&dirs, &locale);
        let apps = Apps::scan(&dirs, &locale);
        let id = "wlwm-craft-photocraft.desktop";
        let entry = apps.get(id).unwrap();
        assert_eq!(entry.mime_types, ["image/vnd.adobe.photoshop"]);
        assert!(entry.no_display);
        let types = Types::load(&dirs);
        let defaults = Defaults::load(&dirs, "wlwm");
        let chosen = |mime| defaults.app_for(mime, &types, &apps);
        assert_eq!(chosen("image/vnd.adobe.photoshop").as_deref(), Some(id));
        assert_eq!(chosen("image/png").as_deref(), Some("visor.desktop"));
        let link = dirs.data[0].join("wlwm/craft/photocraft");
        assert_eq!(fs::read_link(&link).unwrap(), file);
        // La ruta tiene un espacio y tiene que llegar entera.
        assert!(format!("{:?}", entry.kind).contains("una casa"));

        // Si el programa anotó su propia entrada con todo, igual gana el que no es de Craft.
        let own = dirs.data[0].join("applications/ai.storyteller.photocraft.desktop");
        fs::write(
            &own,
            "[Desktop Entry]\nType=Application\nName=P\nExec=p %F\nMimeType=image/png;\n",
        )
        .unwrap();
        let apps_after = Apps::scan(&dirs, &locale);
        assert_eq!(
            defaults.app_for("image/png", &types, &apps_after).as_deref(),
            Some("visor.desktop")
        );
        fs::remove_file(&own).unwrap();

        fs::remove_file(&file).unwrap();
        associate(&dirs, &locale);
        assert!(Apps::scan(&dirs, &locale).get(id).is_none());
        assert!(fs::symlink_metadata(&link).is_err());
    }
}
