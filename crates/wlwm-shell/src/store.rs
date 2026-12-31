//! Lo que el usuario acomoda desde la barra y el menú: anclados, mosaicos y uso.
//!
//! Va aparte de `config.toml`, que es del usuario y puede tener comentarios.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    /// `.desktop` anclados a la barra, en orden.
    pub taskbar: Vec<String>,
    /// Tamaño elegido para el menú inicio.
    pub start_size: Option<(i32, i32)>,
    /// Veces que se abrió cada aplicación.
    pub usage: BTreeMap<String, u32>,
    /// Cuándo se vio por primera vez cada aplicación, en segundos desde 1970. Cero si ya estaba.
    pub seen: BTreeMap<String, i64>,
    /// Íconos de sistema a la vista, en orden. Los demás van en el panel de ocultos.
    pub tray_shown: Vec<String>,
    /// Las notificaciones se guardan sin mostrarse.
    pub do_not_disturb: bool,
    /// Mosaicos del menú inicio, por grupo.
    pub groups: Vec<Group>,
    /// Programas que ya se pusieron solos en el menú: si el usuario los quita, no vuelven.
    pub offered: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub app: String,
    pub size: TileSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileSize {
    Small,
    Medium,
    Wide,
}

impl Store {
    pub fn is_pinned_to_start(&self, app: &str) -> bool {
        self.groups
            .iter()
            .any(|group| group.tiles.iter().any(|tile| tile.app == app))
    }

    pub fn pin_to_start(&mut self, app: &str) {
        if self.is_pinned_to_start(app) {
            return;
        }
        if self.groups.is_empty() {
            self.groups.push(Group::default());
        }
        if let Some(group) = self.groups.last_mut() {
            group.tiles.push(Tile {
                app: app.to_owned(),
                size: TileSize::Medium,
            });
        }
    }

    /// Ancla `app` la primera vez que se ve el programa `name`. Devuelve si cambió algo.
    pub fn offer(&mut self, name: &str, app: &str) -> bool {
        if self.offered.iter().any(|offered| offered == name) {
            return false;
        }
        self.offered.push(name.to_owned());
        self.pin_to_start(app);
        true
    }

    pub fn unpin_from_start(&mut self, app: &str) {
        for group in &mut self.groups {
            group.tiles.retain(|tile| tile.app != app);
        }
        self.groups.retain(|group| !group.tiles.is_empty());
    }

    /// Lleva un anclado al principio del menú.
    pub fn move_to_front(&mut self, app: &str) {
        let tiles = self.groups.iter().flat_map(|group| &group.tiles);
        let Some(tile) = tiles.clone().find(|tile| tile.app == app).cloned() else {
            return;
        };
        self.unpin_from_start(app);
        match self.groups.first_mut() {
            Some(group) => group.tiles.insert(0, tile),
            None => self.groups.push(Group {
                name: String::new(),
                tiles: vec![tile],
            }),
        }
    }

    pub fn toggle_taskbar(&mut self, app: &str) {
        if self.taskbar.iter().any(|pin| pin == app) {
            self.taskbar.retain(|pin| pin != app);
        } else {
            self.taskbar.push(app.to_owned());
        }
    }

    /// Anota las aplicaciones nuevas y olvida las que ya no están. Devuelve si cambió algo.
    pub fn note_apps<'a>(&mut self, apps: impl Iterator<Item = &'a str>, now: i64) -> bool {
        // La primera vez, todas estaban de antes.
        let when = if self.seen.is_empty() { 0 } else { now };
        let seen: BTreeMap<String, i64> = apps
            .map(|id| (id.to_owned(), self.seen.get(id).copied().unwrap_or(when)))
            .collect();
        let changed = seen != self.seen;
        self.seen = seen;
        changed
    }
}

/// `$XDG_STATE_HOME/wlwm/shell.toml`.
pub fn default_path() -> Option<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?;
    Some(base.join("wlwm/shell.toml"))
}

/// `None` si todavía no existe.
pub fn load(path: &Path) -> io::Result<Option<Store>> {
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
        Ok(data) if data.len() > MAX_BYTES => {
            return Err(io::Error::other("el archivo es demasiado grande"));
        }
        Ok(_) => {}
    }
    let text = fs::read_to_string(path)?;
    toml::from_str(&text).map(Some).map_err(io::Error::other)
}

/// Escribe en un temporal y lo renombra: un corte de luz no deja un archivo a medias.
pub fn save(path: &Path, store: &Store) -> io::Result<()> {
    write(path, &toml::to_string(store).map_err(io::Error::other)?)
}

/// Escribe el archivo entero o nada: si algo falla queda el anterior.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)?;
    let mut name = path.file_name().unwrap_or(OsStr::new("shell.toml")).to_owned();
    name.push(".nuevo");
    let temporary = folder.join(name);
    let mut file = fs::File::create(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wlwm/shell.toml");
        assert_eq!(load(&path).unwrap(), None);
        let mut store = Store::default();
        store.toggle_taskbar("foot.desktop");
        store.pin_to_start("foot.desktop");
        store.pin_to_start("foot.desktop");
        store.start_size = Some((648, 640));
        store.usage.insert("foot.desktop".into(), 3);
        save(&path, &store).unwrap();
        assert_eq!(load(&path).unwrap(), Some(store.clone()));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        assert_eq!(store.groups[0].tiles.len(), 1);
        store.pin_to_start("otra.desktop");
        store.move_to_front("otra.desktop");
        assert_eq!(store.groups[0].tiles[0].app, "otra.desktop");
        store.unpin_from_start("otra.desktop");
        store.unpin_from_start("foot.desktop");
        store.toggle_taskbar("foot.desktop");
        assert!(store.groups.is_empty() && store.taskbar.is_empty());

        fs::write(&path, "basura").unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn offered_once() {
        let mut store = Store::default();
        assert!(store.offer("wordcraft", "ai.storyteller.wordcraft.desktop"));
        store.unpin_from_start("ai.storyteller.wordcraft.desktop");
        assert!(!store.offer("wordcraft", "ai.storyteller.wordcraft.desktop"));
        assert!(store.groups.is_empty());
    }

    #[test]
    fn only_later_apps_are_new() {
        let mut store = Store::default();
        assert!(store.note_apps(["a", "b"].into_iter(), 100));
        assert!(!store.note_apps(["a", "b"].into_iter(), 200));
        assert!(store.note_apps(["b", "c"].into_iter(), 300));
        assert_eq!(store.seen, BTreeMap::from([("b".into(), 0), ("c".into(), 300)]));
    }
}
