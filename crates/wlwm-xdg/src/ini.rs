//! Formato de los archivos `.desktop`, `index.theme` y `mimeapps.list`: grupos con claves.

use std::collections::HashMap;

/// Claves de un grupo. Las traducidas conservan el idioma: `Name[es]`.
pub type Group = HashMap<String, String>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ini {
    groups: HashMap<String, Group>,
}

impl Ini {
    /// Falla en la primera línea que no se entiende, con su número.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut ini = Self::default();
        let mut current: Option<String> = None;
        for (index, line) in text.lines().enumerate() {
            let wrong = |problem: &str| format!("línea {}: {problem}", index + 1);
            let line = line.trim_end();
            if line.trim_start().is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                let name = rest.strip_suffix(']').ok_or_else(|| wrong("falta `]`"))?;
                ini.groups.entry(name.to_owned()).or_default();
                current = Some(name.to_owned());
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| wrong("se espera `clave=valor`"))?;
            let group = current
                .as_ref()
                .and_then(|name| ini.groups.get_mut(name))
                .ok_or_else(|| wrong("hay una clave antes del primer grupo"))?;
            // La especificación prohíbe repetir una clave; vale la primera.
            group
                .entry(key.trim_end().to_owned())
                .or_insert_with(|| value.trim_start().to_owned());
        }
        Ok(ini)
    }

    pub fn group(&self, name: &str) -> Option<&Group> {
        self.groups.get(name)
    }
}

/// `text` con `key` de `group` cambiada a `value`, sin tocar el resto. Agrega lo que falte.
pub fn set(text: &str, group: &str, key: &str, value: &str) -> String {
    let header = format!("[{group}]");
    let new = format!("{key}={value}");
    let mut lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|line| line.trim_end() == header) else {
        if lines.last().is_some_and(|line| !line.is_empty()) {
            lines.push("");
        }
        lines.extend([header.as_str(), &new]);
        return lines.join("\n") + "\n";
    };
    let rest = &lines[start + 1..];
    let size = rest
        .iter()
        .position(|line| line.starts_with('['))
        .unwrap_or(rest.len());
    let is_key = |line: &&str| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim_end() == key)
    };
    match rest[..size].iter().position(is_key) {
        Some(at) => lines[start + 1 + at] = &new,
        None => {
            // Después de la última clave, antes de los renglones vacíos que separan grupos.
            let used = rest[..size].iter().rposition(|line| !line.trim().is_empty());
            lines.insert(start + 1 + used.map_or(0, |at| at + 1), &new);
        }
    }
    lines.join("\n") + "\n"
}

/// `text` sin `key` en `group`, ni sus traducciones.
pub fn remove(text: &str, group: &str, key: &str) -> String {
    let header = format!("[{group}]");
    let mut inside = false;
    let mut kept = String::with_capacity(text.len());
    for line in text.lines() {
        if line.starts_with('[') {
            inside = line.trim_end() == header;
        }
        let name = line.split_once('=').map_or("", |(name, _)| name.trim_end());
        let name = name.split_once('[').map_or(name, |(name, _)| name);
        if !inside || name != key {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

/// Resuelve `\s`, `\n`, `\t`, `\r` y `\\`. Otra secuencia queda como está.
pub fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => result.push(' '),
            Some('n') => result.push('\n'),
            Some('t') => result.push('\t'),
            Some('r') => result.push('\r'),
            Some('\\') => result.push('\\'),
            Some(other) => {
                result.push('\\');
                result.push(other);
            }
            None => result.push('\\'),
        }
    }
    result
}

/// Lista separada por `;`. `\;` es un punto y coma dentro de un elemento.
pub fn list(text: &str) -> Vec<String> {
    let mut items = vec![String::new()];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let last = items.len() - 1;
        match c {
            ';' => items.push(String::new()),
            '\\' => match chars.next() {
                Some(';') => items[last].push(';'),
                Some(other) => items[last].extend(['\\', other]),
                None => items[last].push('\\'),
            },
            other => items[last].push(other),
        }
    }
    items
        .into_iter()
        .map(|item| unescape(item.trim()))
        .filter(|item| !item.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_key_changes_and_the_rest_stays() {
        let text = "# mío\n[A]\nx=1\ny = 2\n\n[B]\nx=3\n";
        assert_eq!(set(text, "A", "y", "9"), "# mío\n[A]\nx=1\ny=9\n\n[B]\nx=3\n");
        assert_eq!(
            set(text, "A", "z", "0"),
            "# mío\n[A]\nx=1\ny = 2\nz=0\n\n[B]\nx=3\n"
        );
        assert_eq!(set("[A]\n", "C", "k", "v"), "[A]\n\n[C]\nk=v\n");
        assert_eq!(set("", "C", "k", "v"), "[C]\nk=v\n");
    }

    #[test]
    fn groups_and_keys() {
        let ini = Ini::parse("# nota\n\n[A]\nuno = 1 = 2\nuno=3\nName[es]=Hola\n[B]\nx=\n").unwrap();
        let a = ini.group("A").unwrap();
        assert_eq!(a["uno"], "1 = 2");
        assert_eq!(a["Name[es]"], "Hola");
        assert_eq!(ini.group("B").unwrap()["x"], "");
        assert!(ini.group("C").is_none());
    }

    #[test]
    fn errors_name_the_line() {
        for (text, line) in [
            ("x=1", "línea 1"),
            ("[A]\nhola", "línea 2"),
            ("[A]\n\n[B", "línea 3"),
        ] {
            assert!(Ini::parse(text).unwrap_err().contains(line), "{text}");
        }
    }

    #[test]
    fn escapes_and_lists() {
        assert_eq!(unescape(r"a\sb\\n\x\"), "a b\\n\\x\\");
        assert_eq!(list(r"a; b\;c;;d\sd;"), ["a", "b;c", "d d"]);
        assert!(list("").is_empty());
    }
}
