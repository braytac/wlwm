//! Colores de una skin.

use std::{fmt, str::FromStr};

/// Color sin premultiplicar.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Componentes de 0 a 1, multiplicadas por la opacidad.
    pub fn premultiplied(self) -> [f32; 4] {
        let a = f32::from(self.a) / 255.0;
        let channel = |value: u8| f32::from(value) / 255.0 * a;
        [channel(self.r), channel(self.g), channel(self.b), a]
    }
}

impl Color {
    /// El mismo, con la opacidad multiplicada por `opacity`.
    #[must_use]
    pub fn faded(self, opacity: f32) -> Self {
        let a = (f32::from(self.a) * opacity).round() as u8;
        Self { a, ..self }
    }

    /// Blanco o negro, el que mejor se lee encima.
    #[must_use]
    pub fn readable(self) -> Self {
        let [r, g, b] = [self.r, self.g, self.b].map(u32::from);
        if r * 299 + g * 587 + b * 114 > 140_000 {
            Self::rgb(0, 0, 0)
        } else {
            Self::rgb(255, 255, 255)
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
    }
}

/// `#rrggbb` o `#rrggbbaa`.
impl FromStr for Color {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let digits = text.strip_prefix('#').ok_or(())?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(());
        }
        let value = u32::from_str_radix(digits, 16).map_err(|_| ())?;
        let [r, g, b, a] = match digits.len() {
            6 => (value << 8 | 0xff).to_be_bytes(),
            8 => value.to_be_bytes(),
            _ => return Err(()),
        };
        Ok(Self { r, g, b, a })
    }
}

impl fmt::Debug for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        assert_eq!("#0063b1".parse(), Ok(Color::rgb(0, 0x63, 0xb1)));
        let half = "#ff000080".parse::<Color>().unwrap();
        assert_eq!((half.r, half.a), (255, 128));
        assert_eq!(half.premultiplied()[0], 128.0 / 255.0);
        for bad in [
            "",
            "#",
            "red",
            "#fff",
            "#gggggg",
            "#+12345",
            "#0063b1ff00",
            "#ñandu",
        ] {
            assert_eq!(bad.parse::<Color>(), Err(()), "{bad}");
        }
    }
}
