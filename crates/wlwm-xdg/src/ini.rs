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
