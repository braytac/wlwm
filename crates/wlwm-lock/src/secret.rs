//! La contraseña mientras se escribe. Se borra de la memoria al soltarla.

use std::fmt;

use zeroize::Zeroizing;

/// Largo máximo, en bytes: más que lo que acepta PAM (`PAM_MAX_RESP_SIZE`).
const MAX: usize = 512;

pub struct Secret(Zeroizing<String>);

impl Default for Secret {
    fn default() -> Self {
        // Con todo el lugar desde el principio nunca se muda, y no quedan copias sueltas.
        Self(Zeroizing::new(String::with_capacity(MAX)))
    }
}

impl Secret {
    pub fn push(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.0.len() + c.len_utf8() < MAX {
                self.0.push(c);
            }
        }
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    /// Letras escritas.
    pub fn len(&self) -> usize {
        self.0.chars().count()
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// Nunca muestra el contenido, ni en un registro.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_moves_nor_shows() {
        let mut secret = Secret::default();
        let place = secret.as_bytes().as_ptr();
        secret.push("año\n\u{8}");
        assert_eq!(secret.len(), 3);
        secret.pop();
        assert_eq!(secret.as_bytes(), "añ".as_bytes());
        secret.push(&"ñ".repeat(MAX));
        assert_eq!(secret.as_bytes().as_ptr(), place);
        assert!(secret.as_bytes().len() < MAX);
        assert_eq!(format!("{secret:?}"), "Secret");
    }
}
