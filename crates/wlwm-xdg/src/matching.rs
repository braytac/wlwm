//! Qué aplicación instalada corresponde a una ventana.

use crate::{
    apps::Apps,
    entry::{Entry, Kind},
};

/// Si un programa, por su ID sin extensión y su contenido, es el buscado.
type Test<'a> = dyn Fn(&str, &Entry) -> bool + 'a;

/// ID del `.desktop` de la ventana que se identifica como `app_id`.
pub fn find(app_id: &str, apps: &Apps) -> Option<String> {
    if app_id.is_empty() {
        return None;
    }
    let exact = format!("{app_id}.desktop");
    if apps.get(&exact).is_some() {
        return Some(exact);
    }
    let same = |text: &str| text.eq_ignore_ascii_case(app_id);
    let stem = |id: &str| id.strip_suffix(".desktop").unwrap_or(id).to_owned();
    let last = |id: &str| stem(id).rsplit('.').next().unwrap_or_default().to_owned();
    // De la coincidencia más firme a la más débil.
    let tests: [&Test; 5] = [
        &|_, entry| entry.startup_wm_class.as_deref() == Some(app_id),
        &|id, entry| same(&stem(id)) || entry.startup_wm_class.as_deref().is_some_and(same),
        &|id, _| same(&last(id)),
        &|id, _| last(app_id).eq_ignore_ascii_case(&stem(id)),
        &|_, entry| program(entry).is_some_and(same),
    ];
    tests.iter().find_map(|test| {
        // Una aplicación oculta, como un visor auxiliar, solo gana si no hay otra.
        let mut matches: Vec<_> = apps.iter().filter(|(id, entry)| test(id, entry)).collect();
        matches.sort_by_key(|(_, entry)| entry.no_display);
        matches.first().map(|(id, _)| (*id).to_owned())
    })
}

/// Si la ventana `app_id` es del programa `command`, un nombre o una ruta.
pub fn is_from(app_id: &str, command: &str, apps: &Apps) -> bool {
    let name = command.rsplit('/').next().unwrap_or(command);
    app_id.eq_ignore_ascii_case(name)
        || find(name, apps).is_some_and(|wanted| find(app_id, apps) == Some(wanted))
}

fn program(entry: &Entry) -> Option<&str> {
    match &entry.kind {
        Kind::Application { exec, .. } => exec.program(),
        Kind::Link { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dirs::Dirs, locale::Locale};

    fn apps(files: &[(&str, &str)]) -> Apps {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("applications");
        std::fs::create_dir(&folder).unwrap();
        for (name, lines) in files {
            let text = format!("[Desktop Entry]\nType=Application\n{lines}\n");
            std::fs::write(folder.join(name), text).unwrap();
        }
        let mut dirs = Dirs::from(|_| None);
        dirs.data = vec![dir.path().to_owned()];
        Apps::scan(&dirs, &Locale::default())
    }

    #[test]
    fn from_the_strongest_match_to_the_weakest() {
        let apps = apps(&[
            ("firefox.desktop", "Name=Firefox\nExec=/usr/lib/firefox/firefox"),
            (
                "code.desktop",
                "Name=Code\nExec=/usr/bin/code\nStartupWMClass=Code - OSS",
            ),
            (
                "org.gnome.TextEditor.desktop",
                "Name=Texto\nExec=gnome-text-editor",
            ),
            ("vista.desktop", "Name=Vista\nExec=visor\nNoDisplay=true"),
            ("zeta.desktop", "Name=Zeta\nExec=env /opt/bin/visor"),
            ("visor-real.desktop", "Name=Visor\nExec=/opt/bin/visor --nuevo"),
        ]);
        let find = |id: &str| find(id, &apps);
        assert_eq!(find("firefox").as_deref(), Some("firefox.desktop"));
        assert_eq!(find("Code - OSS").as_deref(), Some("code.desktop"));
        assert_eq!(find("Firefox").as_deref(), Some("firefox.desktop"));
        assert_eq!(
            find("texteditor").as_deref(),
            Some("org.gnome.TextEditor.desktop")
        );
        assert_eq!(find("org.mozilla.firefox").as_deref(), Some("firefox.desktop"));
        assert_eq!(find("visor").as_deref(), Some("visor-real.desktop"));
        assert_eq!(find("otra"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn a_window_belongs_to_its_command() {
        let apps = apps(&[
            ("lxtask.desktop", "Name=Tareas\nExec=lxtask"),
            (
                "org.gnome.SystemMonitor.desktop",
                "Name=Monitor\nExec=gnome-system-monitor",
            ),
        ]);
        assert!(is_from("Lxtask", "/usr/bin/lxtask", &apps));
        assert!(is_from("org.gnome.SystemMonitor", "gnome-system-monitor", &apps));
        assert!(!is_from("lxterminal", "lxtask", &apps));
        // Dos programas desconocidos no son el mismo.
        assert!(!is_from("otra", "htop", &apps));
    }
}
