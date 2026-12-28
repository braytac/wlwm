//! Fondo por defecto de cada skin: de qué dirección sale y dónde queda guardado.
//!
//! Una skin nombra una clave, y `wallpapers.toml` le da su dirección. Acá no se descarga nada.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{Error, MAX_BYTES};

/// Las direcciones que trae wlwm.
const BUILTIN: &str = include_str!("../../../data/wallpapers.toml");
/// El archivo del usuario, en la misma carpeta que `config.toml`.
const FILE: &str = "wallpapers.toml";

/// El fondo por defecto de una skin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wallpaper {
    pub url: String,
    /// Dónde va una vez descargado. Cambia con la dirección.
    pub file: PathBuf,
}

impl Wallpaper {
    /// El de `key`, con el archivo del usuario que está junto a `config` por encima de los de wlwm.
    /// `None` si esa clave no tiene dirección. Un archivo inválido se ignora, y se entera `failed`.
    pub fn find(key: &str, config: Option<&Path>, failed: impl Fn(Error)) -> Option<Self> {
        let user = config.map(|path| path.with_file_name(FILE));
        let user = user.map_or_else(|| Ok(BTreeMap::new()), |path| read(&path));
        let mut urls = user.unwrap_or_else(|error| {
            failed(error);
            BTreeMap::new()
        });
        let url = urls
            .remove(key)
            .or_else(|| parse(BUILTIN).ok()?.remove(key))
            .filter(|url| !url.is_empty())?;
        let file = crate::data_folders()
            .first()?
            .join("wallpapers")
            .join(name(key, &url));
        Some(Self { url, file })
    }

    /// El archivo que hay que mostrar: vacío, el fondo que trae wlwm, si todavía no se descargó.
    pub fn downloaded(key: &str, config: Option<&Path>, failed: impl Fn(Error)) -> PathBuf {
        Self::find(key, config, failed)
            .map(|wallpaper| wallpaper.file)
            .filter(|file| file.is_file())
            .unwrap_or_default()
    }
}

fn read(path: &Path) -> Result<BTreeMap<String, String>, Error> {
    let failed = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(failed(error)),
        Ok(data) if data.len() > MAX_BYTES => {
            return Err(failed(io::Error::other("el archivo es demasiado grande")));
        }
        Ok(_) => {}
    }
    let text = fs::read_to_string(path).map_err(failed)?;
    parse(&text).map_err(|message| Error::Invalid {
        path: path.to_owned(),
        message,
    })
}

fn parse(text: &str) -> Result<BTreeMap<String, String>, String> {
    let urls: BTreeMap<String, String> = toml::from_str(text).map_err(|error| error.to_string())?;
    for (key, url) in &urls {
        let web = url.starts_with("https://") || url.starts_with("http://");
        if !url.is_empty() && !web {
            return Err(format!("{key} = \"{url}\": se espera una dirección http o https"));
        }
    }
    Ok(urls)
}

/// Un nombre para cada dirección (FNV-1a): al cambiarla se descarga de nuevo, y al volver a la de
/// antes ya está.
fn name(key: &str, url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    // La clave la escribe quien hace la skin: que no pueda salir de la carpeta.
    let key: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(64)
        .collect();
    format!("{key}-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::{Mode, Skin};

    #[test]
    fn every_builtin_skin_has_its_own_wallpaper() {
        let mut files: Vec<_> = crate::BUILTIN
            .iter()
            .map(|(id, _)| {
                let skin = Skin::load(id, Mode::Light, &[]).unwrap();
                let found = Wallpaper::find(&skin.wallpaper, None, |error| panic!("{error}"));
                found.unwrap().file
            })
            .collect();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), crate::BUILTIN.len());
    }

    #[test]
    fn the_user_file_wins_key_by_key() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        let failures = Cell::new(0);
        let find = |key| Wallpaper::find(key, Some(&config), |_| failures.set(failures.get() + 1));
        let own = find("wallpaper_xp").unwrap();

        let write = |text| fs::write(dir.path().join(FILE), text).unwrap();
        write(
            "wallpaper_xp = \"http://ejemplo.org/a.png\"\nwallpaper_w7 = \"\"\nmia = \"https://ejemplo.org/b\"",
        );
        let changed = find("wallpaper_xp").unwrap();
        assert_eq!(changed.url, "http://ejemplo.org/a.png");
        assert_ne!(changed.file, own.file);
        assert_eq!(find("wallpaper_w7"), None);
        assert!(find("wallpaper_w10").is_some() && find("mia").is_some());
        assert_eq!((find("no está"), failures.get()), (None, 0));

        for text in [
            "wallpaper_xp = \"/etc/passwd\"",
            "wallpaper_xp = 3",
            "wallpaper_xp",
        ] {
            write(text);
            assert_eq!(find("wallpaper_xp").as_ref(), Some(&own), "{text}");
        }
        assert_eq!(failures.get(), 3);
    }

    #[test]
    fn a_key_can_not_leave_the_folder() {
        assert!(name("../../a", "https://a").starts_with("______a-"));
    }
}
