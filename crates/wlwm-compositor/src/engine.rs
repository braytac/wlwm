//! Quién dibuja: la GPU, o el procesador con el OpenGL de Mesa ([ADR 0031]).
//!
//! [ADR 0031]: ../../../docs/adr/0031-modo-de-dibujo.md

use std::ffi::{CStr, OsString};

use smithay::backend::renderer::gles::{GlesRenderer, ffi};
use tracing::{info, warn};
use wlwm_config::Render;

use crate::Wlwm;

/// Lo que Mesa mira para dibujar por CPU: la primera vale en una pantalla propia y la segunda en
/// una ventana. La última deja de lado el GBM de NVIDIA, que no sabe hacerlo.
const SOFTWARE: [(&str, &str); 3] = [
    ("GBM_ALWAYS_SOFTWARE", "true"),
    ("LIBGL_ALWAYS_SOFTWARE", "true"),
    ("GBM_BACKEND", "dri"),
];

#[derive(Default)]
pub(crate) struct Engine {
    /// Lo que se pidió al arrancar.
    pub(crate) mode: Render,
    /// Se le pidió a Mesa que use el procesador.
    pub(crate) forced: bool,
    /// Variables que se cambiaron y lo que tenían: los programas reciben lo de antes.
    pub(crate) before: Vec<(&'static str, Option<OsString>)>,
    /// Dibuja el procesador.
    software: bool,
    driver: String,
}

impl Engine {
    /// # Safety
    ///
    /// Cambia variables de entorno: ningún otro hilo puede estar usándolas.
    unsafe fn force(&mut self, software: bool) {
        // SAFETY: lo asegura quien llama.
        unsafe { self.restore() };
        self.forced = software;
        for (name, value) in SOFTWARE {
            // El GBM que haya elegido la persona sirve igual para la GPU.
            if !software && name == "GBM_BACKEND" {
                continue;
            }
            self.before.push((name, std::env::var_os(name)));
            // SAFETY: lo asegura quien llama.
            unsafe {
                if software {
                    std::env::set_var(name, value);
                } else {
                    std::env::remove_var(name);
                }
            }
        }
    }

    /// # Safety
    ///
    /// Como [`Self::force`].
    unsafe fn restore(&mut self) {
        for (name, value) in self.before.drain(..) {
            // SAFETY: lo asegura quien llama.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            }
        }
    }

    /// Si no se pudo iniciar el dibujo, cambia al otro modo.
    ///
    /// # Safety
    ///
    /// Como [`Self::force`].
    pub(crate) unsafe fn switch(&mut self) {
        let software = !self.forced;
        // SAFETY: lo asegura quien llama.
        unsafe { self.force(software) };
    }

    pub(crate) fn describe(&self) -> wlwm_ipc::Render {
        wlwm_ipc::Render {
            mode: self.mode.name().into(),
            software: self.software,
            driver: self.driver.clone(),
        }
    }
}

impl Wlwm {
    /// Elige quién va a dibujar. Hay que llamarla antes de abrir la pantalla.
    ///
    /// # Safety
    ///
    /// Cambia variables de entorno: ningún otro hilo puede estar usándolas.
    pub unsafe fn choose_render(&mut self, mode: Render) {
        self.engine.mode = mode;
        if mode != Render::Auto {
            // SAFETY: lo asegura quien llama.
            unsafe { self.engine.force(mode == Render::Cpu) };
        }
    }

    /// Anota quién dibuja de verdad, y avisa si no es quien se pidió.
    pub(crate) fn notice_renderer(&mut self, renderer: &mut GlesRenderer) {
        let driver = renderer.with_context(|gl| {
            // SAFETY: el contexto está activo, y OpenGL devuelve un texto fijo o nulo.
            unsafe {
                let name = gl.GetString(ffi::RENDERER);
                (!name.is_null()).then(|| CStr::from_ptr(name.cast()).to_string_lossy().into_owned())
            }
        });
        let engine = &mut self.engine;
        engine.driver = driver.ok().flatten().unwrap_or_default();
        engine.software = renderer.is_software();
        let (mode, driver) = (engine.mode.name(), &engine.driver);
        info!(mode, driver, software = engine.software, "quién dibuja");
        match engine.mode {
            Render::Cpu if !engine.software => warn!("se pidió dibujar por CPU, pero dibuja la GPU"),
            Render::Gpu if engine.software => warn!("se pidió dibujar por GPU, pero dibuja la CPU"),
            _ => {}
        }
    }
}
