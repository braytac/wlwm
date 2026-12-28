# 0023. Capturas y compartir la pantalla

**Estado:** aceptado (2026-12-28)

**Decisión.**
- El compositor ofrece `ext-image-copy-capture` (monitores y ventanas) y `wlr-screencopy`, que todavía
  usan `grim` y xdg-desktop-portal-wlr 0.7, el de Ubuntu 24.04.
- `wlr-screencopy` copia también a búferes de la GPU: esa versión del portal no comparte sin ellos.
- `wlwm-screenshot` guarda el archivo y queda abierto para pegar la imagen, porque en Wayland el
  contenido del portapapeles lo entrega quien lo copió. Termina cuando se copia otra cosa.
- El portal le pregunta a `wlwm-screenshot --choose-monitor` qué pantalla compartir.
- Bloqueada la pantalla, las ventanas no se pueden capturar.

**Consecuencias.** Se comparten monitores, no ventanas sueltas: el portal 0.7 no lo permite.
