# 0024. Sesión

**Estado:** aceptado (2026-12-28)

**Contexto.** La sesión tiene que andar con systemd y sin él, y al cerrarla no puede quedar nada.

**Decisión.**
- `wlwm-session` es un supervisor propio, no unidades de systemd: así el camino es uno solo. Espera
  a que el compositor atienda, abre escritorio, barra, agente de polkit e inicio automático, y reinicia
  los dos primeros si se caen.
- Con systemd, además exporta el entorno, levanta `wlwm-session.target` y cada programa abierto va en su
  propio grupo (`app-wlwm-….scope`). Sin systemd nada de eso hace falta.
- Si no hay bus de D-Bus, o nadie atiende en la dirección recibida (LightDM en Debian sin systemd), abre uno como hijo suyo. `dbus-run-session` dejaba huérfano lo que el bus activaba.
- Es «subreaper»: lo que abre un programa sigue siendo descendiente suyo. Al cerrar pide terminar, espera
  5 s, corta lo que quede y cierra el bus al final. Respeta a quien creó su propia sesión, como `tmux`.
- Si termina el compositor, termina la sesión.
- Un programa que solo se abre por D-Bus (`DBusActivatable` sin `Exec`) se abre con `wlwmctl activate`.
  Si trae `Exec`, se usa: así recibe su grupo y el entorno de quien lo abre.

**Consecuencias.** Sin logind no hay suspensión ni agente de polkit.
