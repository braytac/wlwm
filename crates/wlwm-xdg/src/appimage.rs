//! Asocia tipos de archivo a los AppImage de Craft: los que haya en `~/Applications` y los que haya
//! instalado ArtCraft Launcher, donde sea.
//!
//! Un AppImage no instala nada, y ni ArtCraft Launcher ni el propio programa dejan declarado qué
//! abre. Acá se saca esa lista de adentro del AppImage y se la publica en la carpeta del usuario,
//! en una entrada aparte, que solo sale en el menú si el programa no tiene la suya. Solo se declaran los tipos que no abre ningún otro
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

use crate::{
    apps::Apps,
    dirs::Dirs,
    entry::{Entry, Kind},
    exec::Context,
    locale::Locale,
    read_text, write_text,
};

/// Los que se reconocen por el nombre del archivo, aunque se hayan bajado a mano: sacar la lista
/// ejecuta el comienzo del archivo, así que no se mira cualquiera. Los demás entran por la entrada
/// que les escribe el lanzador.
const CRAFT: [&str; 22] = [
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
    "mailcraft",
    "materialcraft",
    "notacraft",
    "pdfcraft",
    "photocraft",
    "printcraft",
    "solidcraft",
    "soundcraft",
    "texturecraft",
    "vectorcraft",
    "wordcraft",
];
const PREFIX: &str = "wlwm-craft-";
/// Id de las entradas que escriben los propios programas y su lanzador.
const THEIRS: &str = "ai.storyteller.";
/// Marca de las entradas que escribe ArtCraft Launcher.
const LAUNCHER: &str = "X-ArtCraft-Launcher=true";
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

/// Pone las asociaciones de acuerdo con los AppImage que hay.
pub fn associate(dirs: &Dirs, locale: &Locale) {
    let data = &dirs.data[0];
    let mut found = newest(&folder(dirs));
    // Lo que anotó el lanzador sabe dónde está cada uno y manda sobre el nombre del archivo.
    found.extend(installed(data, locale));
    let others = handled(dirs, locale);
    let mut changed = false;
    for (app, appimage) in &found {
        match publish(dirs, &Files::new(data, app), appimage, &others, locale) {
            Ok(wrote) => changed |= wrote,
            Err(error) => warn!(path = %appimage.display(), %error, "no se pudo asociar"),
        }
    }
    // Los que estaban asociados y ya no están.
    for link in fs::read_dir(data.join("wlwm/craft"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = link.file_name();
        let gone = name
            .to_str()
            .filter(|app| !app.starts_with('.') && !found.contains_key(*app));
        if let Some(app) = gone {
            changed |= Files::new(data, app).remove();
        }
    }
    if changed {
        // Sin estas dos cachés, GLib (y con ella pcmanfm) no ve lo nuevo. Si faltan, wlwm igual.
        update("update-mime-database", &data.join("mime"));
        update("update-desktop-database", &data.join("applications"));
    }
}

/// Los AppImage que instaló ArtCraft Launcher, según las entradas del menú que escribe.
fn installed(data: &Path, locale: &Locale) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for file in fs::read_dir(data.join("applications"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = file.path();
        let Ok(text) = read_text(&path, MAX_BYTES) else {
            continue;
        };
        if !text.lines().any(|line| line.trim() == LAUNCHER) {
            continue;
        }
        let Ok(entry) = Entry::parse(&path, &text, locale) else {
            continue;
        };
        let Kind::Application { exec, .. } = &entry.kind else {
            continue;
        };
        let program = exec.commands(Context::default()).into_iter().next();
        let Some(appimage) = program.and_then(|command| command.into_iter().next()) else {
            continue;
        };
        let appimage = PathBuf::from(appimage);
        // `ai.storyteller.gridcraft.desktop` es `gridcraft`.
        let app = path
            .file_stem()
            .and_then(|stem| stem.to_str()?.rsplit('.').next());
        let named = appimage.extension().is_some_and(|e| e == "AppImage");
        if let Some(app) = app
            && named
            && appimage.is_absolute()
            && runnable(&appimage).is_some()
        {
            found.insert(app.to_owned(), appimage);
        }
    }
    found
}

/// Cuándo se modificó, si es un archivo que se puede ejecutar.
fn runnable(path: &Path) -> Option<SystemTime> {
    let data = fs::metadata(path).ok()?;
    // Sin permiso de ejecución todavía no es un programa que el usuario haya querido usar.
    (data.is_file() && data.permissions().mode() & 0o111 != 0)
        .then(|| data.modified().unwrap_or(SystemTime::UNIX_EPOCH))
}

/// El AppImage ejecutable más nuevo de cada programa conocido.
fn newest(folder: &Path) -> BTreeMap<String, PathBuf> {
    let mut found: BTreeMap<&str, (SystemTime, PathBuf)> = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let path = entry.path();
        let (Some(app), Some(modified)) = (name.to_str().and_then(app_of), runnable(&path)) else {
            continue;
        };
        if found.get(app).is_none_or(|(time, _)| modified > *time) {
            found.insert(app, (modified, path));
        }
    }
    found
        .into_iter()
        .map(|(app, (_, path))| (app.to_owned(), path))
        .collect()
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
    app: String,
    /// La entrada apunta a este enlace y no al AppImage: el `AppRun` de cada programa no crea su
    /// entrada del menú si otra nombra el archivo.
    link: PathBuf,
    desktop: PathBuf,
    types: PathBuf,
}

impl Files {
    fn new(data: &Path, app: &str) -> Self {
        Self {
            app: app.to_owned(),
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
    dirs: &Dirs,
    files: &Files,
    appimage: &Path,
    others: &HashSet<String>,
    locale: &Locale,
) -> io::Result<bool> {
    let data = &dirs.data[0];
    let scratch = Scratch::new(data.join(format!("wlwm/craft/.{}.{}", files.app, std::process::id())))?;
    extract(appimage, "usr/share/applications/*.desktop", &scratch.0)?;
    extract(appimage, "usr/share/mime/packages/*.xml", &scratch.0)?;
    let extracted = scratch.0.join("squashfs-root/usr/share");
    // El nombre de adentro no siempre sale del nombre del programa.
    let first = |folder: &str, extension: &str| {
        fs::read_dir(extracted.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| file.path())
            .find(|path| path.extension().is_some_and(|e| e == extension))
    };
    let desktop = first("applications", "desktop").ok_or_else(|| io::Error::other("no trae .desktop"))?;
    let entry = Entry::load(&desktop, locale).map_err(io::Error::other)?;
    let inside = desktop
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    let mut changed = false;
    if fs::read_link(&files.link).ok().as_deref() != Some(appimage) {
        let _ = fs::remove_file(&files.link);
        fs::create_dir_all(files.link.parent().unwrap_or(data))?;
        symlink(appimage, &files.link)?;
        changed = true;
    }
    let types = first("mime/packages", "xml").and_then(|path| read_text(&path, MAX_BYTES).ok());
    changed |= match types {
        Some(text) => write_new(&files.types, &text)?,
        None => fs::remove_file(&files.types).is_ok(),
    };
    let mimes: String = entry
        .mime_types
        .iter()
        .filter(|mime| !others.contains(*mime))
        .map(|mime| format!("{mime};"))
        .collect();
    // Sin entrada propia del programa, esta es la del menú.
    let own = format!("applications/{THEIRS}{}.desktop", files.app);
    let listed = dirs.data.iter().any(|folder| folder.join(&own).is_file());
    changed |= if mimes.is_empty() && listed {
        fs::remove_file(&files.desktop).is_ok()
    } else {
        let link = files.link.to_str().and_then(quote);
        let link = link.ok_or_else(|| io::Error::other("la ruta no se puede escribir en Exec"))?;
        let name = entry.name.replace('\\', "\\\\").replace('\n', " ");
        let menu = if listed {
            "NoDisplay=true\n".to_owned()
        } else {
            let categories: String = entry.categories.iter().map(|name| format!("{name};")).collect();
            format!("Categories={categories}\n")
        };
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={link} %F\nIcon={inside}\n\
             {menu}MimeType={mimes}\n"
        );
        write_new(&files.desktop, &text)?
    };
    if changed {
        info!(programa = %files.app, path = %appimage.display(), "tipos de archivo asociados");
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
            "#!/bin/sh\nmkdir -p \"squashfs-root/${{2%/*}}\"\nout=\"squashfs-root/${{2%/*}}/ai.storyteller.photocraft.${{2##*.}}\"\n\
             case $2 in\n*.desktop) printf \
             '[Desktop Entry]\\nType=Application\\nName=PhotoCraft\\nExec=photocraft %%F\\n\
             MimeType={mimes}\\n' >\"$out\";;\n*.xml) echo '<mime-info/>' \
             >\"$out\";;\nesac\n"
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
    fn whatever_the_launcher_installed_anywhere() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().to_path_buf();
        let dirs = Dirs::from(|name| match name {
            "HOME" => Some(home.clone().into_os_string()),
            "XDG_DATA_DIRS" => Some(home.join("system").into_os_string()),
            _ => None,
        });
        // Un programa que wlwm no conoce, en otra carpeta.
        let file = home.join("nuevo-2.0.AppImage");
        appimage(&file, "image/x-psd;");
        let menu = dirs.data[0].join("applications");
        fs::create_dir_all(&menu).unwrap();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Nuevo\nExec=\"{}\" %F\n{LAUNCHER}\n",
            file.display()
        );
        fs::write(menu.join("ai.storyteller.nuevo.desktop"), entry).unwrap();
        associate(&dirs, &Locale::new("es"));
        assert!(menu.join("wlwm-craft-nuevo.desktop").exists());
        fs::remove_file(&file).unwrap();
        associate(&dirs, &Locale::new("es"));
        assert!(!menu.join("wlwm-craft-nuevo.desktop").exists());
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
        // Sin entrada del programa, es la del menú.
        assert!(!entry.no_display);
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
