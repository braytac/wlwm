//! Comprueba la contraseña con PAM, la biblioteca que usan `login` y `sudo`.
//!
//! Se escribe acá porque solo hacen falta cuatro funciones (ADR 0022). Todo el `unsafe` del
//! bloqueador está en este archivo.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr,
};

use crate::secret::Secret;

/// Nombre de las reglas, en `/etc/pam.d`.
const SERVICE: &str = "wlwm-lock";

// De `security/_pam_types.h` de Linux-PAM.
const SUCCESS: c_int = 0;
const BUFFER_ERROR: c_int = 5;
const CONVERSATION_ERROR: c_int = 19;
const PROMPT_ECHO_OFF: c_int = 1;
const PROMPT_ECHO_ON: c_int = 2;
const ERROR_MESSAGE: c_int = 3;
const TEXT_INFO: c_int = 4;
const REFRESH_CREDENTIALS: c_int = 0x10;
/// Mensajes por vez, como máximo.
const MAX_MESSAGES: c_int = 32;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    /// Sin uso; tiene que ser cero.
    code: c_int,
}

#[repr(C)]
struct Conversation {
    talk: extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_setcred(handle: *mut c_void, flags: c_int) -> c_int;
}

/// Con quién habla PAM mientras comprueba.
pub trait Talk {
    /// Lo que contesta el usuario a `question`, o `None` para abandonar.
    fn ask(&mut self, question: &str) -> Option<Secret>;
    fn tell(&mut self, message: &str);
}

/// Verdadero si hay reglas para bloquear. Sin ellas PAM rechaza toda contraseña y no habría cómo
/// volver a entrar.
pub fn is_configured() -> bool {
    ["/etc/pam.d", "/usr/lib/pam.d", "/usr/etc/pam.d"]
        .iter()
        .any(|folder| Path::new(folder).join(SERVICE).is_file())
}

/// Le pregunta a PAM si quien contesta es `user`. Puede tardar varios segundos.
pub fn authenticate(user: &str, mut talk: &mut dyn Talk) -> bool {
    let (Ok(service), Ok(user)) = (CString::new(SERVICE), CString::new(user)) else {
        return false;
    };
    let conversation = Conversation {
        talk: converse,
        data: (&raw mut talk).cast(),
    };
    let mut handle = ptr::null_mut();
    // SAFETY: las cadenas, `conversation` y `talk` viven hasta después de `pam_end`, y el hilo que
    // llama es el único que usa `handle`. `pam_end` se llama una vez y solo si `pam_start` anduvo.
    unsafe {
        if pam_start(
            service.as_ptr(),
            user.as_ptr(),
            &raw const conversation,
            &raw mut handle,
        ) != SUCCESS
        {
            return false;
        }
        let status = pam_authenticate(handle, 0);
        if status == SUCCESS {
            // Renueva, por ejemplo, un permiso de Kerberos vencido. Que falle no impide entrar.
            pam_setcred(handle, REFRESH_CREDENTIALS);
        }
        pam_end(handle, status);
        status == SUCCESS
    }
}

/// PAM llama acá con sus preguntas y avisos.
extern "C" fn converse(
    count: c_int,
    messages: *mut *const Message,
    responses: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    if !(1..=MAX_MESSAGES).contains(&count) || messages.is_null() || responses.is_null() || data.is_null() {
        return CONVERSATION_ERROR;
    }
    let count = count as usize;
    // SAFETY: `data` es el puntero a `talk` que armó `authenticate`, que sigue esperando.
    let talk = unsafe { &mut *data.cast::<&mut dyn Talk>() };
    // SAFETY: Linux-PAM pasa un arreglo de `count` punteros.
    let messages = unsafe { std::slice::from_raw_parts(messages, count) };
    // SAFETY: `calloc` con un tamaño chico y fijo; se comprueba si falló. Tiene que ser de `malloc`
    // porque la libera PAM.
    let answers = unsafe { libc::calloc(count, size_of::<Response>()) }.cast::<Response>();
    if answers.is_null() {
        return BUFFER_ERROR;
    }
    for (index, message) in messages.iter().enumerate() {
        // SAFETY: cada puntero es a un mensaje válido durante la llamada, con texto terminado en
        // cero o nulo.
        let (style, text) = unsafe {
            let message = &**message;
            let text = if message.text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(message.text).to_string_lossy().into_owned()
            };
            (message.style, text)
        };
        let answer = match style {
            PROMPT_ECHO_OFF | PROMPT_ECHO_ON => talk.ask(&text).and_then(|answer| duplicate(&answer)),
            ERROR_MESSAGE | TEXT_INFO => {
                talk.tell(&text);
                continue;
            }
            _ => None,
        };
        let Some(answer) = answer else {
            forget(answers, count);
            return CONVERSATION_ERROR;
        };
        // SAFETY: `index` es menor que `count`, el largo de `answers`.
        unsafe { (*answers.add(index)).text = answer };
    }
    // SAFETY: PAM pasa un lugar válido, y desde ahora `answers` es suyo.
    unsafe { *responses = answers };
    SUCCESS
}

/// Copia para PAM, que la borra y la libera.
fn duplicate(secret: &Secret) -> Option<*mut c_char> {
    let bytes = secret.as_bytes();
    // SAFETY: `calloc` deja lugar para el cero del final, y se copian solo los bytes que hay.
    unsafe {
        let copy = libc::calloc(bytes.len() + 1, 1).cast::<u8>();
        if copy.is_null() {
            return None;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), copy, bytes.len());
        Some(copy.cast())
    }
}

/// Borra y libera respuestas que PAM no va a recibir.
fn forget(answers: *mut Response, count: usize) {
    // SAFETY: `answers` tiene `count` elementos de `calloc`, y cada texto es nulo o de `duplicate`.
    unsafe {
        for index in 0..count {
            let text = (*answers.add(index)).text;
            if !text.is_null() {
                libc::explicit_bzero(text.cast(), libc::strlen(text));
                libc::free(text.cast());
            }
        }
        libc::free(answers.cast());
    }
}

/// El usuario de la sesión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub login: String,
    /// El real, o con el que inicia sesión si no lo cargó.
    pub name: String,
    pub home: String,
}

/// Quién corre este programa, según el sistema y no el entorno, que se puede cambiar.
pub fn user() -> Option<User> {
    let mut buffer = vec![0 as c_char; 16 * 1024];
    let mut found = ptr::null_mut();
    // SAFETY: `passwd` es un struct de C que admite ceros. `getpwuid_r` escribe solo en lo que
    // recibe y deja `found` nulo si no hay usuario; los textos apuntan a `buffer`, que sigue vivo.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let status = libc::getpwuid_r(
            libc::getuid(),
            &raw mut entry,
            buffer.as_mut_ptr(),
            buffer.len(),
            &raw mut found,
        );
        if status != 0 || found.is_null() {
            return None;
        }
        let text = |text: *const c_char| {
            if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        };
        let login = text(entry.pw_name);
        // El primer campo es el nombre; después van la oficina y los teléfonos.
        let details = text(entry.pw_gecos);
        let name = details.split(',').next().unwrap_or_default().trim();
        Some(User {
            name: if name.is_empty() { &login } else { name }.to_owned(),
            home: text(entry.pw_dir),
            login,
        })
    }
}

/// Evita que un volcado de memoria, u otro programa del usuario, lean lo que se escribe.
pub fn hide_memory() -> bool {
    // SAFETY: solo cambia un atributo de este proceso.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Vec<&'static str>, Vec<String>);

    impl Talk for Fixed {
        fn ask(&mut self, question: &str) -> Option<Secret> {
            self.1.push(question.into());
            let mut secret = Secret::default();
            secret.push(self.0.pop()?);
            Some(secret)
        }

        fn tell(&mut self, message: &str) {
            self.1.push(message.into());
        }
    }

    fn call(talk: &mut dyn Talk, messages: &[(c_int, &CStr)]) -> (c_int, Vec<Option<String>>) {
        let mut talk = talk;
        let messages: Vec<Message> = messages
            .iter()
            .map(|(style, text)| Message {
                style: *style,
                text: text.as_ptr(),
            })
            .collect();
        let mut pointers: Vec<*const Message> = messages.iter().map(ptr::from_ref).collect();
        let mut responses = ptr::null_mut();
        let status = converse(
            pointers.len() as c_int,
            pointers.as_mut_ptr(),
            &raw mut responses,
            (&raw mut talk).cast(),
        );
        if responses.is_null() {
            return (status, Vec::new());
        }
        // SAFETY: con éxito hay una respuesta por mensaje.
        let answers = unsafe { std::slice::from_raw_parts(responses, pointers.len()) };
        let texts = answers
            .iter()
            .map(|answer| {
                (!answer.text.is_null())
                    // SAFETY: `duplicate` termina el texto en cero.
                    .then(|| {
                        unsafe { CStr::from_ptr(answer.text) }
                            .to_str()
                            .unwrap()
                            .to_owned()
                    })
            })
            .collect();
        forget(responses, pointers.len());
        (status, texts)
    }

    #[test]
    fn it_answers_in_order_and_gives_up_cleanly() {
        let mut talk = Fixed(vec!["456", "clave"], Vec::new());
        let messages = [
            (TEXT_INFO, c"Hola"),
            (PROMPT_ECHO_OFF, c"Password: "),
            (PROMPT_ECHO_ON, c"Code: "),
        ];
        let (status, answers) = call(&mut talk, &messages);
        assert_eq!(status, SUCCESS);
        assert_eq!(answers, [None, Some("clave".into()), Some("456".into())]);
        assert_eq!(talk.1, ["Hola", "Password: ", "Code: "]);
        assert_eq!(call(&mut talk, &messages).0, CONVERSATION_ERROR);
        assert_eq!(call(&mut talk, &[(99, c"?")]).0, CONVERSATION_ERROR);
        assert_eq!(call(&mut talk, &[]).0, CONVERSATION_ERROR);
    }

    #[test]
    fn the_user_comes_from_the_system() {
        let user = user().unwrap();
        assert!(!user.login.is_empty() && !user.name.is_empty());
    }
}
