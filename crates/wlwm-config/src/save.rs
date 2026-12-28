//! Escribe en el archivo solo lo que cambió, y deja lo demás como lo tenía la persona.

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use toml::{Table, Value};
use toml_edit::{ArrayOfTables, DocumentMut, Item};

use crate::{Config, Error};

/// Guarda en `path` lo que `new` tiene distinto de `old`. Conserva comentarios, orden y lo que no
/// se tocó. No escribe nada si el archivo tiene un error, para no taparlo.
pub fn save(path: &Path, old: &Config, new: &Config) -> Result<(), Error> {
    let failed = |source| Error::Write {
        path: path.to_owned(),
        source,
    };
    let invalid = |message: String| Error::Invalid {
        path: path.to_owned(),
        message,
    };
    new.validate().map_err(invalid)?;
    Config::load(path)?;
    let text = match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        read => read.map_err(failed)?,
    };
    let edited = edit(&text, old, new).map_err(invalid)?;
    Config::parse(&edited).map_err(invalid)?;
    if edited != text {
        replace(path, &edited).map_err(failed)?;
    }
    Ok(())
}

/// Un corte de luz deja el archivo viejo o el nuevo, nunca uno a medias.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    // Si es un enlace, se cambia el archivo al que apunta.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::other("la ruta no tiene carpeta"))?;
    fs::create_dir_all(folder)?;
    let temporary = path.with_extension(format!("toml.{}", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        if let Ok(data) = fs::metadata(path) {
            file.set_permissions(data.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn edit(text: &str, old: &Config, new: &Config) -> Result<String, String> {
    let table = |config| Table::try_from(config).map_err(|error| error.to_string());
    let (old, new) = (table(old)?, table(new)?);
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| error.to_string())?;
    for (section, new) in &new {
        let old = old.get(section);
        if old == Some(new) {
            continue;
        }
        match (old, new) {
            (Some(Value::Table(old)), Value::Table(new)) => {
                let place = document
                    .entry(section)
                    .or_insert_with(toml_edit::table)
                    .as_table_like_mut()
                    .ok_or_else(|| format!("{section}: se espera una sección"))?;
                update(place, old, new)?;
            }
            (Some(Value::Array(old)), Value::Array(new)) => named(&mut document, section, old, new)?,
            _ => {
                let mut value = item(new)?;
                keep_comment(document.get(section), &mut value);
                match document.get_mut(section) {
                    Some(slot) => *slot = value,
                    None => drop(document.insert(section, value)),
                }
            }
        }
    }
    Ok(document.to_string())
}

/// El comentario del final del renglón es del lugar, no del valor.
fn keep_comment(before: Option<&Item>, after: &mut Item) {
    if let (Some(Item::Value(before)), Item::Value(after)) = (before, after) {
        *after.decor_mut() = before.decor().clone();
    }
}

/// Cambia las claves distintas y saca las que ya no están.
fn update(place: &mut dyn toml_edit::TableLike, old: &Table, new: &Table) -> Result<(), String> {
    for key in old.keys().filter(|key| !new.contains_key(*key)) {
        place.remove(key);
    }
    for (key, value) in new.iter().filter(|(key, value)| old.get(*key) != Some(*value)) {
        let mut value = item(value)?;
        keep_comment(place.get(key), &mut value);
        match place.get_mut(key) {
            Some(slot) => *slot = value,
            None => {
                place.insert(key, value);
            }
        }
    }
    Ok(())
}

/// Bloques repetidos, que se reconocen por su `name`.
fn named(document: &mut DocumentMut, section: &str, old: &[Value], new: &[Value]) -> Result<(), String> {
    let blocks = document
        .entry(section)
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    let blocks = blocks
        .as_array_of_tables_mut()
        .ok_or_else(|| format!("{section}: se esperan bloques [[{section}]]"))?;
    let none = Table::new();
    for new in new.iter().filter_map(Value::as_table) {
        let name = new.get("name");
        let before = old
            .iter()
            .filter_map(Value::as_table)
            .find(|old| old.get("name") == name)
            .unwrap_or(&none);
        if before == new {
            continue;
        }
        let name = name.and_then(Value::as_str);
        let same = |block: &&mut toml_edit::Table| block.get("name").and_then(Item::as_str) == name;
        if let Some(block) = blocks.iter_mut().find(same) {
            update(block, before, new)?;
        } else {
            let mut block = toml_edit::Table::new();
            update(&mut block, &none, new)?;
            blocks.push(block);
        }
    }
    Ok(())
}

fn item(value: &Value) -> Result<Item, String> {
    let edited: toml_edit::Value = value
        .to_string()
        .parse()
        .map_err(|error: toml_edit::TomlError| error.to_string())?;
    Ok(Item::Value(edited))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorMode, Hours, Output, PowerAction, Render, parse_mode};

    #[test]
    fn a_loose_key_goes_before_the_sections() {
        let text = "# mío\n[mouse]\nspeed = 0.25\n";
        let old = Config::parse(text).unwrap();
        let mut new = old.clone();
        new.render = Render::Cpu;
        let edited = edit(text, &old, &new).unwrap();
        assert_eq!(Config::parse(&edited).unwrap(), new);
        assert!(edited.contains("# mío"));
        // El comentario del renglón no se pierde al volver a cambiarla.
        let text = "render = \"cpu\" # placa rota\n";
        let old = Config::parse(text).unwrap();
        let edited = edit(text, &old, &Config::default()).unwrap();
        assert_eq!(edited, "render = \"auto\" # placa rota\n");
    }

    #[test]
    fn only_what_changed_is_written() {
        let text = "# mío\n[appearance]\nskin = \"win10\"   # la de siempre\n\n[mouse]\nspeed = 0.25\n\n\
                    [[outputs]]\nname = \"DP-1\"\nscale = 1.5 # grande\n\n[shortcuts]\n\"Super+T\" = \"none\"\n";
        let old = Config::parse(text).unwrap();
        assert_eq!(edit(text, &old, &old).unwrap(), text);

        let mut new = old.clone();
        new.appearance.skin = "win11".into();
        new.appearance.mode = ColorMode::Dark;
        new.power.lid = PowerAction::Nothing;
        new.clock.hours = Hours::Twelve;
        new.outputs[0].scale = 2.0;
        new.outputs[0].position = Some([10, -20]);
        new.outputs.push(Output {
            name: "HDMI-A-1".into(),
            enabled: false,
            mode: parse_mode("1920x1080@59.94"),
            scale: 1.0,
            rotation: 90,
            position: None,
        });
        let edited = edit(text, &old, &new).unwrap();
        for kept in [
            "# mío\n",
            "skin = \"win11\"   # la de siempre\n",
            "speed = 0.25\n",
            "scale = 2.0 # grande\n",
            "rotation = 90\n",
            "\"Super+T\" = \"none\"\n",
        ] {
            assert!(edited.contains(kept), "falta {kept:?} en:\n{edited}");
        }
        // Sin girar no hace falta decirlo.
        assert_eq!(edited.matches("rotation").count(), 1);
        assert_eq!(Config::parse(&edited).unwrap(), new);
        // Volver atrás deja los mismos valores.
        new.outputs.pop();
        let mut back = Config::parse(&edit(&edited, &new, &old).unwrap()).unwrap();
        back.outputs.pop();
        assert_eq!(back, old);
    }

    #[test]
    fn a_broken_file_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wlwm/config.toml");
        let old = Config::default();
        let mut new = old.clone();
        new.taskbar.autohide = true;
        save(&path, &old, &new).unwrap();
        assert_eq!(Config::load(&path).unwrap(), new);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        fs::write(&path, "[taskbar]\nautohide = 3\n").unwrap();
        assert!(save(&path, &new, &old).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[taskbar]\nautohide = 3\n");

        fs::write(&path, "").unwrap();
        new.mouse.speed = 7.0;
        assert!(save(&path, &old, &new).is_err());
    }
}
