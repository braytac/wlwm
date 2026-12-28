# 0043. Programas de X11 por Xwayland, si está instalado

**Estado:** aceptado (2026-12-28)

**Contexto.** Sin servidor X, los programas que solo hablan X11 no abren, y algunos se caen en vez de avisar:
VirtualBox termina con una violación de segmento.

**Decisión.**
- El soporte va en la compilación normal, con la característica `xwayland` de smithay. Reemplaza en esto al
  [ADR 0007](0007-pantalla-real.md): entra `x11rb`, que es Rust puro y no enlaza `libX11`.
- Xwayland es opcional al ejecutar. Si está en el `PATH`, wlwm lo arranca y define `DISPLAY` para lo que abre,
  la barra, el escritorio, D-Bus y systemd. Si no está, `DISPLAY` queda sin definir.
- Los paquetes lo recomiendan, sin exigirlo.
- Las ventanas X11 se manejan como las otras, con el marco de wlwm salvo que pidan dibujar el suyo. Se pasan
  entre los dos mundos el portapapeles y la selección, y se atiende la captura del teclado, que usan las
  máquinas virtuales.

**Consecuencias.** En monitores con escala, los programas X11 se ven agrandados y algo borrosos. No se
arrastra y suelta entre X11 y Wayland. Si Xwayland se cae, sus programas se pierden y no se vuelve a abrir
hasta la próxima sesión.
