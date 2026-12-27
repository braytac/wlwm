//! Imágenes que dibuja el propio compositor: títulos, botones, menú de sistema y cursor.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Color32F,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            },
            gles::{GlesError, GlesRenderer},
        },
    },
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};
use wlwm_theme::Color;
use wlwm_ui::Canvas;

/// Color para el renderizador, que lo espera multiplicado por su opacidad.
pub fn solid(color: Color) -> Color32F {
    color.premultiplied().into()
}

/// Imagen dibujada a la resolución exacta de un monitor.
pub struct Picture {
    buffer: MemoryRenderBuffer,
    /// Píxeles de la imagen.
    pixels: (i32, i32),
    /// Lo que ocupa en la pantalla, antes de aplicar la escala.
    size: Size<i32, Logical>,
}

impl Picture {
    /// `data` está premultiplicado y tiene cuatro bytes por píxel.
    pub fn new(data: &[u8], format: Fourcc, pixels: (i32, i32), size: Size<i32, Logical>) -> Self {
        Self {
            buffer: MemoryRenderBuffer::from_slice(data, format, pixels, 1, Transform::Normal, None),
            pixels,
            size,
        }
    }

    pub fn from_canvas(canvas: &Canvas, size: Size<i32, Logical>) -> Self {
        Self::new(canvas.data(), Fourcc::Argb8888, canvas.size(), size)
    }

    #[cfg(test)]
    pub fn pixels(&self) -> (i32, i32) {
        self.pixels
    }

    pub fn element(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<i32, Physical>,
        kind: Kind,
    ) -> Result<MemoryRenderBufferRenderElement<GlesRenderer>, GlesError> {
        // Sin el origen explícito, smithay toma solo una parte de la imagen, del tamaño lógico.
        let source = Rectangle::from_size((f64::from(self.pixels.0), f64::from(self.pixels.1)).into());
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location.to_f64(),
            &self.buffer,
            None,
            Some(source),
            Some(self.size),
            kind,
        )
    }
}
