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

/// Hace que lo que ocupa cada imagen grande vuelva al sistema apenas se suelta. Va al arrancar.
///
/// Si no, `malloc` aprende del primer fondo que lee y guarda los siguientes en la reserva del hilo
/// que los leyó, y [`trim`] no llega al final de esa reserva: quedaban 45 MB.
pub fn return_images() {
    #[cfg(target_env = "gnu")]
    {
        use std::ffi::c_int;

        unsafe extern "C" {
            fn mallopt(param: c_int, value: c_int) -> c_int;
        }
        const M_MMAP_THRESHOLD: c_int = -3;
        // SAFETY: está en glibc con esta firma. Un valor que no acepta no cambia nada.
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
        }
    }
}
