//! Relleno de una zona: un color o un degradado vertical.

use std::fmt;

use toml::Value;

use crate::Color;

/// Paradas que puede tener un degradado. Alcanza para copiar el relieve de una barra.
const MAX_STOPS: usize = 16;

/// Degradado de arriba hacia abajo. Entre una parada y la siguiente, el color cambia de a poco.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Gradient {
    stops: [(u8, Color); MAX_STOPS],
    count: u8,
}

impl Gradient {
    /// Lista de `[porcentaje, color]`, en orden.
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let list = value.as_array().ok_or("se espera una lista de paradas")?;
        if !(2..=MAX_STOPS).contains(&list.len()) {
            return Err(format!("se esperan de 2 a {MAX_STOPS} paradas"));
        }
        let mut stops = [(0, Color::rgb(0, 0, 0)); MAX_STOPS];
        let mut last = 0;
        for (slot, stop) in stops.iter_mut().zip(list) {
            let stop = stop.as_array().map(Vec::as_slice);
            let Some([Value::Integer(at), Value::String(color)]) = stop else {
                return Err("cada parada es [porcentaje, \"#rrggbb\"]".into());
            };
            let at = u8::try_from(*at).ok().filter(|at| (last..=100).contains(at));
            let at = at.ok_or("los porcentajes van de 0 a 100, en orden")?;
            let color = color
                .parse()
                .map_err(|()| format!("\"{color}\": se espera #rrggbb o #rrggbbaa"))?;
            *slot = (at, color);
            last = at;
        }
        Ok(Self {
            stops,
            count: list.len() as u8,
        })
    }

    /// Lugar de cada color, de 0 a 1.
    pub fn stops(&self) -> impl Iterator<Item = (f32, Color)> {
        let stops = self.stops.iter().take(self.count.into());
        stops.map(|(at, color)| (f32::from(*at) / 100.0, *color))
    }
}

impl fmt::Debug for Gradient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.stops()).finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fill {
    Solid(Color),
    Gradient(Gradient),
}

impl From<Color> for Fill {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

impl Fill {
    /// No se ve nada.
    pub fn is_clear(&self) -> bool {
        match self {
            Self::Solid(color) => color.a == 0,
            Self::Gradient(gradient) => gradient.stops().all(|(_, color)| color.a == 0),
        }
    }

    /// El mismo, con la opacidad multiplicada por `opacity`.
    #[must_use]
    pub fn faded(mut self, opacity: f32) -> Self {
        match &mut self {
            Self::Solid(color) => *color = color.faded(opacity),
            Self::Gradient(gradient) => {
                for (_, color) in &mut gradient.stops {
                    *color = color.faded(opacity);
                }
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Gradient, String> {
        let table: toml::Table = format!("a = {text}").parse().unwrap();
        Gradient::parse(&table["a"])
    }

    #[test]
    fn stops_are_checked() {
        let gradient = parse(r##"[[0, "#000000"], [50, "#808080"], [100, "#ffffff80"]]"##).unwrap();
        let stops: Vec<_> = gradient.stops().collect();
        assert_eq!(stops[1], (0.5, Color::rgb(128, 128, 128)));
        assert_eq!(stops.len(), 3);
        for bad in [
            "1",
            "[]",
            r##"[[0, "#000000"]]"##,
            r##"[[50, "#000000"], [0, "#000000"]]"##,
            r##"[[0, "#000000"], [101, "#000000"]]"##,
            r##"[[0, "#000000"], [100, "rojo"]]"##,
            r##"[[0, "#000000"], ["100", "#000000"]]"##,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
