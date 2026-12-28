//! Superficie Wayland dibujada con [`Scene`].

use smithay_client_toolkit::{
    compositor::FrameCallbackData,
    dispatch2::Dispatch2,
    reexports::{
        client::{
            Connection, Dispatch, Proxy, QueueHandle,
            globals::GlobalList,
            protocol::{wl_callback::WlCallback, wl_shm, wl_surface::WlSurface},
        },
        protocols::wp::{
            fractional_scale::v1::client::{
                wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
                wp_fractional_scale_v1::{self, WpFractionalScaleV1},
            },
            viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
        },
    },
    shm::{
        Shm,
        slot::{Buffer, SlotPool},
    },
};

use crate::{Fonts, Image, Region, Scene, node::merge};

/// Protocolos que hacen falta para dibujar a la escala exacta del monitor.
pub struct Globals {
    viewporter: Option<WpViewporter>,
    fractional: Option<WpFractionalScaleManagerV1>,
}

/// Avisa que el monitor de una superficie tiene otra escala.
pub trait ScaleHandler {
    fn scale_changed(&mut self, surface: &WlSurface, scale: f64);
}

pub struct ScaleData(WlSurface);

impl Globals {
    pub fn bind<D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<WpViewporter, Silent> + Dispatch<WpFractionalScaleManagerV1, Silent> + 'static,
    {
        Self {
            viewporter: globals.bind(qh, 1..=1, Silent).ok(),
            fractional: globals.bind(qh, 1..=1, Silent).ok(),
        }
    }
}

struct Frame {
    buffer: Buffer,
    /// Zonas que cambiaron desde que se dibujó en este búfer.
    stale: Vec<Region>,
}

/// Contenido de una superficie: búferes, escala y lo último que se mostró.
///
/// El rol (barra, ventana, fondo) lo maneja quien la crea.
pub struct Surface<M> {
    surface: WlSurface,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    size: (u32, u32),
    scale: f64,
    pool: Option<SlotPool>,
    frames: Vec<Frame>,
    scene: Scene<M>,
    /// Todavía no se mostró nada con el tamaño actual.
    blank: bool,
    /// El compositor aún no pidió otro cuadro.
    waiting: bool,
}

impl<M> Surface<M> {
    pub fn new<D>(surface: WlSurface, globals: &Globals, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<WpViewport, Silent> + Dispatch<WpFractionalScaleV1, ScaleData> + 'static,
    {
        // Sin viewport no se puede mostrar una escala con decimales.
        let viewport = globals
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, qh, Silent));
        let fractional = globals
            .fractional
            .as_ref()
            .filter(|_| viewport.is_some())
            .map(|manager| manager.get_fractional_scale(&surface, qh, ScaleData(surface.clone())));
        Self {
            surface,
            viewport,
            fractional,
            size: (0, 0),
            scale: 1.0,
            pool: None,
            frames: Vec::new(),
            scene: Scene::default(),
            blank: true,
            waiting: false,
        }
    }

    pub fn wl_surface(&self) -> &WlSurface {
        &self.surface
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Lo último que se mostró.
    pub fn scene(&self) -> &Scene<M> {
        &self.scene
    }

    /// Usa la escala entera de `wl_surface` si el compositor no da una exacta.
    pub fn set_integer_scale(&mut self, scale: i32) {
        if self.fractional.is_none() {
            self.set_scale(scale.max(1).into());
        }
    }

    pub fn set_scale(&mut self, scale: f64) {
        if self.scale != scale && (0.1..=16.0).contains(&scale) {
            self.scale = scale;
            self.reset();
        }
    }

    /// Cambia el tamaño, en píxeles lógicos.
    pub fn resize(&mut self, size: (u32, u32)) {
        if self.size != size {
            self.size = size;
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.frames.clear();
        self.pool = None;
        self.blank = true;
    }

    /// Tamaño en píxeles físicos.
    pub fn pixels(&self) -> (u32, u32) {
        let side = |value: u32| (f64::from(value) * self.scale).round() as u32;
        (side(self.size.0), side(self.size.1))
    }

    /// Falso si conviene esperar a que el compositor pida otro cuadro.
    pub fn ready(&self) -> bool {
        !self.waiting && self.size.0 > 0 && self.size.1 > 0
    }

    /// El compositor pidió otro cuadro.
    pub fn frame_done(&mut self) {
        self.waiting = false;
    }

    /// Muestra `scene`, dibujando solo lo que cambió.
    pub fn show<D>(
        &mut self,
        scene: Scene<M>,
        fonts: &mut Fonts,
        shm: &Shm,
        qh: &QueueHandle<D>,
    ) -> Result<(), Error>
    where
        D: Dispatch<WlCallback, FrameCallbackData> + 'static,
    {
        let (width, height) = self.pixels();
        let all = Region::new(0, 0, width as i32, height as i32);
        let damage = if self.blank {
            vec![all]
        } else {
            scene.damage(&self.scene, all, self.scale)
        };
        if damage.is_empty() {
            self.scene = scene;
            return Ok(());
        }
        for frame in &mut self.frames {
            for region in &damage {
                merge(&mut frame.stale, *region);
            }
        }
        let index = self.free_frame(shm, all)?;
        let (Some(pool), frame) = (&mut self.pool, &mut self.frames[index]) else {
            return Ok(());
        };
        let stride = width as usize * 4;
        let canvas = frame
            .buffer
            .canvas(pool)
            .ok_or_else(|| Error("el búfer está en uso".into()))?;
        for region in frame.stale.drain(..) {
            let Some(part) = scene.draw(region, self.scale, fonts) else {
                continue;
            };
            copy(part.data(), canvas, stride, region);
        }
        frame.buffer.attach_to(&self.surface).map_err(Error::new)?;
        for region in damage {
            self.surface
                .damage_buffer(region.x, region.y, region.width, region.height);
        }
        self.commit(qh);
        self.scene = scene;
        Ok(())
    }

    /// Muestra una imagen del tamaño exacto de la superficie y no guarda copias.
    pub fn show_image<D>(&mut self, image: &Image, shm: &Shm, qh: &QueueHandle<D>) -> Result<(), Error>
    where
        D: Dispatch<WlCallback, FrameCallbackData> + 'static,
    {
        let (width, height) = self.pixels();
        if image.size() != (width, height) {
            return Err(Error("la imagen no tiene el tamaño de la superficie".into()));
        }
        // Una reserva nueva: la anterior se libera cuando el compositor deja de usarla.
        self.reset();
        let all = Region::new(0, 0, width as i32, height as i32);
        let index = self.free_frame(shm, all)?;
        if let (Some(pool), frame) = (&mut self.pool, &self.frames[index])
            && let Some(canvas) = frame.buffer.canvas(pool)
        {
            canvas[..image.data().len()].copy_from_slice(image.data());
        }
        self.frames[index]
            .buffer
            .attach_to(&self.surface)
            .map_err(Error::new)?;
        self.surface.damage_buffer(0, 0, all.width, all.height);
        self.commit(qh);
        self.reset();
        self.blank = false;
        Ok(())
    }

    /// Queda transparente en todo su tamaño, sin gastar memoria en eso: sirve para recibir el
    /// puntero donde no hay nada dibujado.
    pub fn show_nothing<D>(&mut self, shm: &Shm, qh: &QueueHandle<D>) -> Result<(), Error>
    where
        D: Dispatch<WlCallback, FrameCallbackData> + 'static,
    {
        // Un píxel estirado, salvo que el compositor no sepa estirar.
        let (width, height) = match self.viewport {
            Some(_) => (1, 1),
            None => self.pixels(),
        };
        self.reset();
        let all = Region::new(0, 0, width as i32, height as i32);
        let index = self.free_frame(shm, all)?;
        if let (Some(pool), frame) = (&mut self.pool, &self.frames[index])
            && let Some(canvas) = frame.buffer.canvas(pool)
        {
            canvas.fill(0);
        }
        self.frames[index]
            .buffer
            .attach_to(&self.surface)
            .map_err(Error::new)?;
        self.surface.damage_buffer(0, 0, all.width, all.height);
        self.commit(qh);
        self.reset();
        self.blank = false;
        Ok(())
    }

    fn commit<D>(&mut self, qh: &QueueHandle<D>)
    where
        D: Dispatch<WlCallback, FrameCallbackData> + 'static,
    {
        match &self.viewport {
            Some(viewport) => viewport.set_destination(self.size.0 as i32, self.size.1 as i32),
            None => self.surface.set_buffer_scale(self.scale as i32),
        }
        self.surface.frame(qh, FrameCallbackData(self.surface.clone()));
        self.surface.commit();
        self.waiting = true;
        self.blank = false;
    }

    /// Búfer que el compositor no está usando; crea otro si hace falta.
    fn free_frame(&mut self, shm: &Shm, all: Region) -> Result<usize, Error> {
        let bytes = all.width as usize * all.height as usize * 4;
        let pool = match &mut self.pool {
            Some(pool) => pool,
            None => self.pool.insert(SlotPool::new(bytes, shm).map_err(Error::new)?),
        };
        if let Some(index) = self
            .frames
            .iter()
            .position(|frame| frame.buffer.canvas(pool).is_some())
        {
            return Ok(index);
        }
        let (buffer, _) = pool
            .create_buffer(all.width, all.height, all.width * 4, wl_shm::Format::Argb8888)
            .map_err(Error::new)?;
        self.frames.push(Frame {
            buffer,
            stale: vec![all],
        });
        Ok(self.frames.len() - 1)
    }
}

impl<M> Drop for Surface<M> {
    fn drop(&mut self) {
        if let Some(fractional) = &self.fractional {
            fractional.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

/// Copia una zona ya dibujada a su lugar.
fn copy(part: &[u8], canvas: &mut [u8], stride: usize, region: Region) {
    let row = region.width as usize * 4;
    let left = region.x as usize * 4;
    let rows = canvas.chunks_exact_mut(stride).skip(region.y as usize);
    for (from, to) in part.chunks_exact(row).zip(rows) {
        to[left..left + row].copy_from_slice(from);
    }
}

#[derive(Debug, thiserror::Error)]
#[error("no se pudo dibujar: {0}")]
pub struct Error(String);

impl Error {
    fn new(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

/// Protocolos sin eventos.
macro_rules! silent {
    ($($interface:ty),*) => {$(
        impl<D> Dispatch2<$interface, D> for Silent {
            fn event(
                &self,
                _: &mut D,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &Connection,
                _: &QueueHandle<D>,
            ) {
            }
        }
    )*};
}

silent!(WpViewporter, WpViewport, WpFractionalScaleManagerV1);

impl<D: ScaleHandler> Dispatch2<WpFractionalScaleV1, D> for ScaleData {
    fn event(
        &self,
        state: &mut D,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            // Viene en 120 avos.
            state.scale_changed(&self.0, f64::from(scale) / 120.0);
        }
    }
}

/// Datos de los protocolos que no mandan eventos.
pub struct Silent;
