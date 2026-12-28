# 0022. Bloqueo y contraseña

**Estado:** aceptado (2026-12-28)

**Contexto.** Un bloqueador que se cae no puede dejar la sesión a la vista, y wlwm no guarda contraseñas.

**Decisión.**
- `ext-session-lock`: el compositor tapa todo y solo desbloquea si el bloqueador lo pide. Si se cae, la
  pantalla sigue tapada y se abre otro. `[lock] command` admite otro bloqueador, como swaylock.
- La contraseña la comprueba PAM con las reglas de `/etc/pam.d/wlwm-lock`. Se llama a las cuatro funciones
  de `libpam` que hacen falta, sin otra dependencia; ese archivo concentra el `unsafe` del bloqueador.
- La contraseña vive en memoria que se borra al soltarla. No se registra ni se escribe.
- Con la pantalla bloqueada no participan los métodos de entrada ni los teclados virtuales.
- wlwm-session bloquea antes de suspender, y cuando logind lo pide.

**Consecuencias.** Sin el archivo de PAM el bloqueador avisa en vez de encerrar al usuario.
