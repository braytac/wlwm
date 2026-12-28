//! Íconos del panel y de los programas. Los lee otro hilo; hasta que llegan queda el lugar.

use std::collections::HashMap;

use wlwm_ui::{Image, Node};

use crate::{art::Art, control::Element};

/// Qué ícono y de qué tamaño.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wanted {
    /// Nombres del estándar en orden de preferencia, o una ruta absoluta.
    pub names: Vec<String>,
    /// Dibujo propio para cuando no está ninguno.
    pub own: Option<&'static str>,
    pub size: u32,
    pub pixels: u32,
}

#[derive(Default)]
pub struct Icons {
    art: Art,
    /// Vacío mientras se busca o si no existe.
    found: HashMap<Wanted, Option<Image>>,
    asked: Vec<Wanted>,
}

/// Íconos en memoria; al pasarse se empieza de nuevo.
const MOST: usize = 2000;

impl Icons {
    /// Una pieza de la decoración.
    pub fn piece(&mut self, size: (f32, f32), scale: f64, body: String) -> Element {
        self.art
            .draw(size, scale, body)
            .map_or_else(|| Node::space(size.0, size.1), Node::image)
    }

    pub fn drawing(&mut self, size: (f32, f32), scale: f64, body: String) -> Option<Image> {
        self.art.draw(size, scale, body)
    }

    pub fn find(
        &mut self,
        names: &[&str],
        own: Option<&'static str>,
        size: u32,
        scale: f64,
    ) -> Option<Image> {
        let wanted = Wanted {
            names: names.iter().map(ToString::to_string).collect(),
            own,
            size,
            pixels: (f64::from(size) * scale).round() as u32,
        };
        if let Some(image) = self.found.get(&wanted) {
            return image.clone();
        }
        if self.found.len() >= MOST {
            self.found.clear();
        }
        self.found.insert(wanted.clone(), None);
        self.asked.push(wanted);
        None
    }

    /// Lo que falta buscar desde la última vez.
    pub fn take_asked(&mut self) -> Vec<Wanted> {
        std::mem::take(&mut self.asked)
    }

    pub fn arrived(&mut self, wanted: Wanted, image: Option<Image>) {
        self.found.insert(wanted, image);
    }
}
