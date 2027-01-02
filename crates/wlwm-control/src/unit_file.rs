//! Archivos de unidades de systemd: se cambia lo que se edita, y lo demás queda como estaba, también
//! los comentarios y las opciones que este programa no conoce.

use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Section(String),
    Entry {
        key: String,
        value: String,
        /// Cómo estaba escrito, si no se cambió.
        raw: Option<String>,
    },
    /// Un comentario o un renglón vacío.
    Other(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnitFile {
    lines: Vec<Line>,
}

impl UnitFile {
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut source = text.lines();
        while let Some(line) = source.next() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(['#', ';']) {
                lines.push(Line::Other(line.to_owned()));
            } else if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                lines.push(Line::Section(name.to_owned()));
            } else if let Some((key, first)) = line.split_once('=') {
                let mut raw = line.to_owned();
                let mut value = first.trim().to_owned();
                // Una barra al final sigue en el renglón de abajo; los comentarios del medio no cuentan.
                while let Some(start) = value.strip_suffix('\\') {
                    value = start.trim_end().to_owned();
                    let Some(next) = source.next() else { break };
                    raw = raw + "\n" + next;
                    let next = next.trim();
                    if next.starts_with(['#', ';']) {
                        value.push('\\');
                        continue;
                    }
                    value = format!("{value} {next}").trim().to_owned();
                }
                lines.push(Line::Entry {
                    key: key.trim().to_owned(),
                    value,
                    raw: Some(raw),
                });
            } else {
                lines.push(Line::Other(line.to_owned()));
            }
        }
        Self { lines }
    }

    pub fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            let _ = match line {
                Line::Section(name) => writeln!(text, "[{name}]"),
                Line::Entry { raw: Some(raw), .. } | Line::Other(raw) => writeln!(text, "{raw}"),
                // Lo que se agregó y quedó sin completar.
                Line::Entry { value, .. } if value.trim().is_empty() => Ok(()),
                Line::Entry { key, value, .. } => writeln!(text, "{key}={}", value.trim()),
            };
        }
        text
    }

    /// Cada opción de una sección, en orden: dónde está y cómo se llama.
    fn entries<'a>(&'a self, section: &'a str) -> impl Iterator<Item = (usize, &'a str, &'a str)> {
        let mut inside = false;
        self.lines.iter().enumerate().filter_map(move |(index, line)| {
            match line {
                Line::Section(name) => inside = name == section,
                Line::Entry { key, value, .. } if inside => {
                    return Some((index, key.as_str(), value.as_str()));
                }
                _ => {}
            }
            None
        })
    }

    /// Los valores de una opción, uno por renglón. Uno vacío descarta los anteriores.
    pub fn all<'a>(&'a self, section: &'a str, key: &str) -> Vec<&'a str> {
        let mut values = Vec::new();
        for (index, _, value) in self.entries(section).filter(|(_, name, _)| *name == key) {
            let written = matches!(&self.lines[index], Line::Entry { raw: Some(_), .. });
            if value.is_empty() && written {
                values.clear();
            } else {
                values.push(value);
            }
        }
        values
    }

    /// El valor de una opción que tiene uno solo: vale el último.
    pub fn get<'a>(&'a self, section: &'a str, key: &str) -> Option<&'a str> {
        self.all(section, key).pop()
    }

    /// Los nombres que hay en una opción que es una lista, separados por espacios.
    pub fn words(&self, section: &str, key: &str) -> Vec<String> {
        let values = self.all(section, key);
        let words = values.iter().flat_map(|value| value.split_whitespace());
        words.map(ToOwned::to_owned).collect()
    }

    /// Las opciones que tiene una sección, sin repetir.
    pub fn keys<'a>(&'a self, section: &'a str) -> Vec<&'a str> {
        let mut keys = Vec::new();
        for (_, key, _) in self.entries(section) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    pub fn sections(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().filter_map(|line| match line {
            Line::Section(name) => Some(name.as_str()),
            _ => None,
        })
    }

    /// Deja estos valores en una opción. Sin ninguno, la saca.
    pub fn set(&mut self, section: &str, key: &str, values: &[String]) {
        if self.all(section, key) == values {
            return;
        }
        let old: Vec<usize> = self
            .entries(section)
            .filter(|(_, name, _)| *name == key)
            .map(|(index, ..)| index)
            .collect();
        let at = old.first().copied().unwrap_or_else(|| self.end(section));
        for index in old.iter().rev() {
            self.lines.remove(*index);
        }
        let new = values.iter().map(|value| Line::Entry {
            key: key.to_owned(),
            value: value.clone(),
            raw: None,
        });
        self.lines.splice(at..at, new);
    }

    /// Dónde va una opción nueva: después de la última de su sección, que se agrega si falta.
    fn end(&mut self, section: &str) -> usize {
        let is_it = |line: &Line| matches!(line, Line::Section(name) if name == section);
        if let Some(start) = self.lines.iter().position(is_it) {
            let last = self.entries(section).last().map_or(start, |(index, ..)| index);
            return last + 1;
        }
        // [Install] va al final, y [Unit] al principio.
        let install = |line: &Line| matches!(line, Line::Section(name) if name == "Install");
        let at = match section {
            "Unit" => 0,
            "Install" => self.lines.len(),
            _ => self.lines.iter().position(install).unwrap_or(self.lines.len()),
        };
        let blank = |line: Option<&Line>| match line {
            Some(Line::Other(text)) => text.trim().is_empty(),
            line => line.is_none(),
        };
        let mut new = Vec::new();
        if at > 0 && !blank(self.lines.get(at - 1)) {
            new.push(Line::Other(String::new()));
        }
        new.push(Line::Section(section.to_owned()));
        let entry = at + new.len();
        if at < self.lines.len() {
            new.push(Line::Other(String::new()));
        }
        self.lines.splice(at..at, new);
        entry
    }
}

/// El nombre de un archivo de unidad para una ruta, como `systemd-escape --path`: `/mnt/mis datos` →
/// `mnt-mis\x20datos`. `None` si la ruta no es absoluta o sube de carpeta.
pub fn escape_path(path: &str) -> Option<String> {
    let parts: Vec<&str> = path
        .strip_prefix('/')?
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.contains(&"..") {
        return None;
    }
    if parts.is_empty() {
        return Some("-".into());
    }
    let mut name = String::new();
    for (index, byte) in parts.join("/").bytes().enumerate() {
        match byte {
            b'/' => name.push('-'),
            b'.' if index == 0 => name.push_str("\\x2e"),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b':' | b'_' | b'.' => name.push(byte.into()),
            other => {
                let _ = write!(name, "\\x{other:02x}");
            }
        }
    }
    Some(name)
}

/// Lo que puede llevar el nombre de una unidad.
pub fn is_name_letter(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || ":_.@-\\".contains(letter)
}

/// Un número y su medida, como `30` `s`. El número queda vacío mientras se escribe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Amount {
    pub number: String,
    /// Posición en la lista de medidas.
    pub unit: usize,
}

/// Lo que no tiene tope.
pub const INFINITY: &str = "infinity";
/// Milisegundos que tiene cada medida de [`TIME`].
const SPANS: [u64; 5] = [1, 1000, 60_000, 3_600_000, 86_400_000];
pub const TIME: &[&str] = &["ms", "s", "min", "h", "d", INFINITY];
pub const SIZE: &[&str] = &["K", "M", "G", "T", "%", INFINITY];
pub const PERCENT: &[&str] = &["%"];

impl Amount {
    /// `None` si está escrito de una forma que no se puede mostrar así.
    pub fn parse(text: &str, units: &[&str]) -> Option<Self> {
        let text = text.trim();
        if text == INFINITY {
            let unit = units.iter().position(|unit| *unit == INFINITY)?;
            return Some(Self {
                number: String::new(),
                unit,
            });
        }
        let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
        let (number, rest) = text.split_at(digits);
        let rest = rest.trim();
        if units == TIME {
            if rest.contains(|c: char| c.is_ascii_digit()) {
                return Self::sum(text);
            }
            return Some(Self {
                number: number.to_owned(),
                unit: span(rest)?.0,
            });
        }
        let unit = units.iter().position(|unit| *unit == rest)?;
        Some(Self {
            number: number.to_owned(),
            unit,
        })
    }

    /// `1min 30s` son 90 s: la medida más grande que da justo.
    fn sum(text: &str) -> Option<Self> {
        let mut total = 0_u64;
        let mut left: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        while !left.is_empty() {
            let digits = left.find(|c: char| !c.is_ascii_digit())?;
            let number: u64 = left[..digits].parse().ok()?;
            let rest = &left[digits..];
            let letters = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
            let (unit, times) = span(&rest[..letters])?;
            total = total.checked_add(number.checked_mul(SPANS[unit] * times)?)?;
            left = rest[letters..].to_owned();
        }
        let unit = SPANS.iter().rposition(|span| total.is_multiple_of(*span))?;
        Some(Self {
            number: (total / SPANS[unit]).to_string(),
            unit,
        })
    }

    pub fn text(&self, units: &[&str]) -> String {
        match units.get(self.unit) {
            Some(&INFINITY) => INFINITY.to_owned(),
            Some(unit) => format!("{}{unit}", self.number),
            None => self.number.clone(),
        }
    }
}

/// Posición en [`TIME`] de una medida escrita de cualquiera de sus formas, y cuántas de esas son.
fn span(name: &str) -> Option<(usize, u64)> {
    Some(match name {
        "ms" | "msec" => (0, 1),
        "" | "s" | "sec" | "second" | "seconds" => (1, 1),
        "m" | "min" | "minute" | "minutes" => (2, 1),
        "h" | "hr" | "hour" | "hours" => (3, 1),
        "d" | "day" | "days" => (4, 1),
        _ => return None,
    })
}

/// Cuándo se repite un temporizador, entre las formas comunes de `OnCalendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calendar {
    /// Posición en [`EVERY`].
    pub every: usize,
    pub hour: i32,
    pub minute: i32,
}

/// Cada cuánto. Las dos primeras no llevan hora.
pub const EVERY: [&str; 13] = [
    "minutely", "hourly", "*-*-*", "Mon..Fri", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "*-*-01",
    "*-01-01",
];

impl Calendar {
    /// Si se elige la hora.
    pub fn has_time(self) -> bool {
        self.every >= 2
    }

    /// `None` si es una regla más complicada.
    pub fn parse(text: &str) -> Option<Self> {
        let text = match text.trim() {
            "daily" => "*-*-*",
            "weekly" => "Mon",
            "monthly" => "*-*-01",
            "yearly" | "annually" => "*-01-01",
            other => other,
        };
        let mut words: Vec<&str> = text.split_whitespace().collect();
        let mut time = (0, 0);
        if let Some(at) = words.iter().position(|word| word.contains(':')) {
            let parts: Vec<&str> = words.remove(at).split(':').collect();
            let number = |text: &str, most: i32| {
                let number = text.parse::<i32>().ok()?;
                (0..=most).contains(&number).then_some(number)
            };
            match parts[..] {
                [hour, minute] | [hour, minute, "00"] => time = (number(hour, 23)?, number(minute, 59)?),
                _ => return None,
            }
            if words.is_empty() {
                words.push("*-*-*");
            }
        }
        // «Mon *-*-*» es lo mismo que «Mon».
        if words.len() == 2 && words[1] == "*-*-*" {
            words.pop();
        }
        let [word] = words[..] else { return None };
        let every = EVERY.iter().position(|every| *every == word)?;
        let calendar = Self {
            every,
            hour: time.0,
            minute: time.1,
        };
        (calendar.has_time() || time == (0, 0)).then_some(calendar)
    }

    pub fn text(self) -> String {
        let every = EVERY[self.every.min(EVERY.len() - 1)];
        if !self.has_time() {
            return every.to_owned();
        }
        let date = if every.contains('*') {
            every.to_owned()
        } else {
            format!("{every} *-*-*")
        };
        format!("{date} {:02}:{:02}:00", self.hour, self.minute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Mío\n[Unit]\nDescription = Una cosa\nAfter=a.service b.service\nAfter=c.service\n\n\
        [Service]\nExecStart=/bin/sh -c \\\n  # comentario\n  'echo hola'\nRarísima=1\n; fin\n\n\
        [Install]\nWantedBy=multi-user.target\n";

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn what_is_not_edited_stays_the_same() {
        let mut file = UnitFile::parse(SAMPLE);
        assert_eq!(file.text(), SAMPLE);
        assert_eq!(file.get("Unit", "Description"), Some("Una cosa"));
        assert_eq!(file.get("Service", "ExecStart"), Some("/bin/sh -c 'echo hola'"));
        // Dejarlo igual no lo reescribe.
        file.set("Unit", "Description", &owned(&["Una cosa"]));
        assert_eq!(file.text(), SAMPLE);
        file.set("Unit", "Description", &owned(&["Otra"]));
        assert_eq!(
            file.text(),
            SAMPLE.replace("Description = Una cosa", "Description=Otra")
        );
        assert_eq!(file.keys("Service"), ["ExecStart", "Rarísima"]);
    }

    #[test]
    fn a_list_is_written_in_one_place() {
        let mut file = UnitFile::parse(SAMPLE);
        assert_eq!(
            file.words("Unit", "After"),
            ["a.service", "b.service", "c.service"]
        );
        file.set("Unit", "After", &owned(&["a.service c.service"]));
        assert!(file.text().contains("After=a.service c.service\n\n[Service]"));
        file.set("Unit", "After", &[]);
        assert!(!file.text().contains("After"));
    }

    #[test]
    fn an_empty_value_discards_the_previous_ones() {
        let file = UnitFile::parse("[Service]\nExecStart=/a\nExecStart=\nExecStart=/b\n");
        assert_eq!(file.all("Service", "ExecStart"), ["/b"]);
    }

    #[test]
    fn sections_are_added_in_order() {
        let mut file = UnitFile::default();
        file.set("Install", "WantedBy", &owned(&["default.target"]));
        file.set("Service", "ExecStart", &owned(&["/bin/true"]));
        file.set("Service", "Type", &owned(&["oneshot"]));
        // Un renglón agregado y vacío no se guarda.
        file.set("Service", "Environment", &owned(&[""]));
        assert_eq!(file.all("Service", "Environment"), [""]);
        file.set("Unit", "Description", &owned(&["X"]));
        assert_eq!(
            file.text(),
            "[Unit]\nDescription=X\n\n[Service]\nExecStart=/bin/true\nType=oneshot\n\n\
             [Install]\nWantedBy=default.target\n"
        );
    }

    #[test]
    fn a_mount_is_named_after_its_folder() {
        for (path, name) in [
            ("/", "-"),
            ("/mnt/datos/", "mnt-datos"),
            ("/mnt//mis datos-1", "mnt-mis\\x20datos\\x2d1"),
            ("/.oculta/ñ", "\\x2eoculta-\\xc3\\xb1"),
        ] {
            assert_eq!(escape_path(path).as_deref(), Some(name));
        }
        assert_eq!(escape_path("mnt"), None);
        assert_eq!(escape_path("/a/../b"), None);
    }

    #[test]
    fn amounts_are_a_number_and_a_unit() {
        for (text, units, shown) in [
            ("90", TIME, Some("90s")),
            ("60s", TIME, Some("60s")),
            ("5 minutes", TIME, Some("5min")),
            ("1min 30s", TIME, Some("90s")),
            ("1h30min", TIME, Some("90min")),
            ("infinity", TIME, Some("infinity")),
            ("100us", TIME, None),
            ("s", TIME, Some("s")),
            ("512M", SIZE, Some("512M")),
            ("20%", SIZE, Some("20%")),
            ("1.5G", SIZE, None),
            ("1048576", SIZE, None),
            ("150%", PERCENT, Some("150%")),
        ] {
            let parsed = Amount::parse(text, units).map(|amount| amount.text(units));
            assert_eq!(parsed.as_deref(), shown, "{text}");
        }
    }

    #[test]
    fn common_calendars_are_read() {
        for (text, shown) in [
            ("daily", Some("*-*-* 00:00:00")),
            ("weekly", Some("Mon *-*-* 00:00:00")),
            ("hourly", Some("hourly")),
            ("09:30", Some("*-*-* 09:30:00")),
            ("Mon..Fri 9:05", Some("Mon..Fri *-*-* 09:05:00")),
            ("Sun *-*-* 03:10:00", Some("Sun *-*-* 03:10:00")),
            ("*-*-01 04:00:00", Some("*-*-01 04:00:00")),
            ("*-*-* 6,18:00", None),
            ("*-*-* 25:00", None),
            ("Mon,Tue 10:00", None),
            ("", None),
        ] {
            let parsed = Calendar::parse(text);
            assert_eq!(parsed.map(Calendar::text).as_deref(), shown, "{text}");
            if let Some(calendar) = parsed {
                assert_eq!(Calendar::parse(&calendar.text()), parsed);
            }
        }
    }
}
