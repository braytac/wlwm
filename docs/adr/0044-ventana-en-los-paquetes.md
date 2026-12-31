# 0044. La ventana dentro de otro escritorio va en los paquetes

**Estado:** aceptado (2026-12-30)

**Contexto.** Quien instala wlwm y ejecuta `wlwm-session` sin cerrar su sesión recibía un error que pedía
compilar de nuevo. El motivo para dejar `dev-winit` afuera, no incluir crates de X11, ya no corre desde el
[ADR 0043](0043-programas-x11.md).

**Decisión.**
- `dev-winit` está activado por defecto. Reemplaza en esto al [ADR 0007](0007-pantalla-real.md). Conserva el
  nombre para no romper los comandos que ya lo usan.
- Con otro escritorio abierto, wlwm corre en una ventana. Sin él usa la pantalla, como antes.
- Los paquetes exigen `libxkbcommon-x11`, que se carga al abrir la ventana en X11 y sin ella falla.
- Recomiendan lo que necesitan los programas Qt: el complemento de Wayland de Qt 5 y `xcb-util-cursor`
  para los que van por Xwayland. El de Qt 6 lo exigen, por el [ADR 0045](0045-portapapeles.md).

**Consecuencias.** El binario `wlwm` crece 3,2 MB, unos 0,8 MB comprimido. En un sistema sin Qt, los
recomendados instalan también sus bibliotecas. Apagar, reiniciar y suspender desde la ventana actúan sobre
el equipo real. `wlwm` solo, sin `wlwm-session`, abre la ventana sin barra ni escritorio.
