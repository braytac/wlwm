//! Memoria que ya no se usa.

/// Devuelve al sistema lo que se liberó. Después de leer una imagen grande o de cambiar de skin,
/// `malloc` se lo guarda por si hace falta de nuevo.
pub fn trim() {
    #[cfg(target_env = "gnu")]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: está en glibc con esta firma y se puede llamar en cualquier momento y desde
        // cualquier hilo: solo toca memoria que ya está libre.
        unsafe {
            malloc_trim(0);
        }
    }
}
