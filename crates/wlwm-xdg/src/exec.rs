//! Clave `Exec`: separa el comando en argumentos y completa los códigos `%`.
//!
//! El resultado se ejecuta directo, sin pasar por una shell, así que ni el nombre de un archivo
//! ni un `.desktop` pueden colar otro comando.

use std::{ffi::OsString, os::unix::ffi::OsStrExt, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Exec está vacío")]
    Empty,
    #[error("Exec tiene comillas sin cerrar")]
    Unclosed,
    #[error("Exec tiene el código desconocido %{0}")]
    Unknown(char),
    #[error("Exec termina en %")]
    Dangling,
}

/// Algo para abrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    /// Una dirección que no es un archivo local, como `https://…`.
    Uri(String),
}

impl Target {
    fn path(&self) -> Option<OsString> {
        match self {
            Self::File(path) => Some(path.into()),
            Self::Uri(_) => None,
        }
    }

    fn uri(&self) -> OsString {
        match self {
            Self::File(path) => uri(path).into(),
            Self::Uri(uri) => uri.into(),
        }
    }
}

/// Lo que reemplaza a los códigos.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    pub targets: &'a [Target],
    pub name: &'a str,
    pub icon: Option<&'a str>,
    /// Ruta del `.desktop`.
    pub entry: Option<&'a std::path::Path>,
}

/// Parte de un argumento.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Code(char),
}

type Argument = Vec<Piece>;

/// Comando ya separado en argumentos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec(Vec<Argument>);

impl Exec {
    /// `text` ya tiene resueltos los escapes generales del archivo.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut arguments = split(text)?
            .into_iter()
            .map(|(argument, quoted)| pieces(&argument, quoted))
            .collect::<Result<Vec<_>, _>>()?;
        // Un código obsoleto solo no deja un argumento.
        arguments.retain(|argument| !argument.is_empty());
        match arguments.first() {
            Some(first) if first.iter().any(|piece| matches!(piece, Piece::Text(_))) => Ok(Self(arguments)),
            _ => Err(Error::Empty),
        }
    }

    /// Nombre del programa, sin su carpeta.
    pub fn program(&self) -> Option<&str> {
        match self.0.first()?.first()? {
            Piece::Text(text) => text.rsplit('/').next(),
            Piece::Code(_) => None,
        }
    }

    /// Verdadero si un solo proceso recibe todos los archivos.
    fn takes_many(&self) -> bool {
        self.has(&['F', 'U'])
    }

    fn has(&self, codes: &[char]) -> bool {
        let wanted = |piece: &Piece| matches!(piece, Piece::Code(code) if codes.contains(code));
        self.0.iter().flatten().any(wanted)
    }

    /// Comandos a ejecutar. Son varios si hay varios archivos y el programa recibe de a uno.
    pub fn commands(&self, context: Context) -> Vec<Vec<OsString>> {
        let single = self.has(&['f', 'u']) && !self.takes_many();
        if single && context.targets.len() > 1 {
            context
                .targets
                .chunks(1)
                .map(|targets| self.command(Context { targets, ..context }))
                .collect()
        } else {
            vec![self.command(context)]
        }
    }

    fn command(&self, context: Context) -> Vec<OsString> {
        let mut command = Vec::new();
        for argument in &self.0 {
            match argument.as_slice() {
                // Solos en su argumento, estos códigos pueden dar cero o varios.
                [Piece::Code(code @ ('f' | 'F'))] => {
                    let count = if *code == 'f' { 1 } else { usize::MAX };
                    command.extend(context.targets.iter().take(count).filter_map(Target::path));
                }
                [Piece::Code(code @ ('u' | 'U'))] => {
                    let count = if *code == 'u' { 1 } else { usize::MAX };
                    command.extend(context.targets.iter().take(count).map(Target::uri));
                }
                [Piece::Code('i')] => {
                    if let Some(icon) = context.icon.filter(|icon| !icon.is_empty()) {
                        command.extend(["--icon".into(), icon.into()]);
                    }
                }
                pieces => {
                    let mut text = OsString::new();
                    for piece in pieces {
                        match piece {
                            Piece::Text(part) => text.push(part),
                            Piece::Code(code) => expand(*code, context, &mut text),
                        }
                    }
                    // Un código sin valor no deja un argumento vacío.
                    if !text.is_empty() || !matches!(pieces, [Piece::Code(_)]) {
                        command.push(text);
                    }
                }
            }
        }
        command
    }
}

fn expand(code: char, context: Context, text: &mut OsString) {
    match code {
        'c' => text.push(context.name),
        'k' => text.push(context.entry.unwrap_or(std::path::Path::new(""))),
        'f' | 'F' => {
            if let Some(path) = context.targets.first().and_then(Target::path) {
                text.push(path);
            }
        }
        'u' | 'U' => {
            if let Some(target) = context.targets.first() {
                text.push(target.uri());
            }
        }
        // `%i` pegado a otro texto no está permitido, y los obsoletos se quitan.
        _ => {}
    }
}

/// Separa en argumentos según las comillas. Indica cuáles estaban entre comillas.
pub(crate) fn split(text: &str) -> Result<Vec<(String, bool)>, Error> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let (mut started, mut quoted) = (false, false);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if started {
                    arguments.push((std::mem::take(&mut current), quoted));
                    (started, quoted) = (false, false);
                }
            }
            '"' => {
                (started, quoted) = (true, true);
                loop {
                    match chars.next().ok_or(Error::Unclosed)? {
                        '"' => break,
                        '\\' => {
                            let next = chars.next().ok_or(Error::Unclosed)?;
                            if !matches!(next, '"' | '`' | '$' | '\\') {
                                current.push('\\');
                            }
                            current.push(next);
                        }
                        other => current.push(other),
                    }
                }
            }
            // La especificación no lo permite fuera de comillas, pero hay archivos que lo usan.
            '\\' => {
                started = true;
                current.extend(chars.next());
            }
            other => {
                started = true;
                current.push(other);
            }
        }
    }
    if started {
        arguments.push((current, quoted));
    }
    Ok(arguments)
}

fn pieces(text: &str, quoted: bool) -> Result<Argument, Error> {
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            plain.push(c);
            continue;
        }
        match chars.next().ok_or(Error::Dangling)? {
            '%' => plain.push('%'),
            code @ ('f' | 'F' | 'u' | 'U' | 'i' | 'c' | 'k') => {
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                pieces.push(Piece::Code(code));
            }
            // Obsoletos: se aceptan y no dan nada.
            'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
            other => return Err(Error::Unknown(other)),
        }
    }
    if !plain.is_empty() || (pieces.is_empty() && quoted) {
        pieces.push(Piece::Text(plain));
    }
    Ok(pieces)
}

/// Dirección `file://` de una ruta absoluta.
pub fn uri(path: &std::path::Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(char::from(*byte));
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, files: &[&str]) -> Vec<Vec<String>> {
        let targets: Vec<_> = files
            .iter()
            .map(|file| match file.strip_prefix('/') {
                Some(_) => Target::File(file.into()),
                None => Target::Uri((*file).to_owned()),
            })
            .collect();
        let context = Context {
            targets: &targets,
            name: "Mi app",
            icon: Some("icono"),
            entry: Some("/a/b.desktop".as_ref()),
        };
        Exec::parse(text)
            .unwrap()
            .commands(context)
            .into_iter()
            .map(|command| command.into_iter().map(|a| a.into_string().unwrap()).collect())
            .collect()
    }

    #[test]
    fn quoting() {
        assert_eq!(
            run(r#"prog  "con espacio" "a\"b\\c\$d" pegado"junto" """#, &[]),
            [["prog", "con espacio", r#"a"b\c$d"#, "pegadojunto", ""]]
        );
        assert_eq!(Exec::parse(r#"prog "abierta"#), Err(Error::Unclosed));
        assert_eq!(Exec::parse("   "), Err(Error::Empty));
        assert_eq!(Exec::parse("%f"), Err(Error::Empty));
    }

    #[test]
    fn nothing_reaches_a_shell() {
        let commands = run(r#"prog %f ; rm $(id) "`id`""#, &["/tmp/$(reboot); \"x\" 'y'"]);
        assert_eq!(
            commands,
            [["prog", "/tmp/$(reboot); \"x\" 'y'", ";", "rm", "$(id)", "`id`"]]
        );
    }

    #[test]
    fn codes() {
        assert_eq!(
            run("p %i --name=%c %k 100%% %m", &[]),
            [["p", "--icon", "icono", "--name=Mi app", "/a/b.desktop", "100%"]]
        );
        assert_eq!(run("p %F", &["/a", "/b c"]), [["p", "/a", "/b c"]]);
        assert_eq!(run("p %f", &["/a", "/b"]), [["p", "/a"], ["p", "/b"]]);
        assert_eq!(run("p %U", &["/ñ a%"]), [["p", "file:///%C3%B1%20a%25"]]);
        assert_eq!(run("p %u", &["https://a.b/"]), [["p", "https://a.b/"]]);
        assert_eq!(run("p %f", &["https://a.b/"]), [["p"]]);
        assert_eq!(run("p --file=%f", &["/a"]), [["p", "--file=/a"]]);
        assert_eq!(run("p %u", &[]), [["p"]]);
        // Un programa que no recibe archivos se abre una sola vez.
        assert_eq!(run("p", &["/a", "/b"]), [["p"]]);
        assert_eq!(Exec::parse("p %z"), Err(Error::Unknown('z')));
        assert_eq!(Exec::parse("p %"), Err(Error::Dangling));
    }
}
