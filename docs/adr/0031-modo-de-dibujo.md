# 0031. Dibujar por CPU o por GPU

**Estado:** aceptado (2026-12-28)

**Decisión.** `render` elige con qué arma la pantalla el compositor: `auto` (la GPU si hay una), `cpu` o `gpu`.
Está en la configuración, en `--render` de `wlwm` y `wlwm-session`, que gana, y en el panel de control.

- El modo CPU es el mismo OpenGL, hecho por Mesa con el procesador (llvmpipe). Se ve igual y no hay otro motor que
  mantener.
- En una pantalla propia no alcanza con `LIBGL_ALWAYS_SOFTWARE`: el que decide es GBM, con `GBM_ALWAYS_SOFTWARE`.
  `GBM_BACKEND=dri` evita el GBM de NVIDIA, que no dibuja por CPU. wlwm pone las tres antes de abrir la pantalla y
  no se las pasa a los programas que abre.
- `gpu` ignora esas variables si venían en el entorno; `auto` las respeta.
- Si el modo elegido no arranca, se prueba el otro y se avisa en el registro: una mala elección no deja sin
  sesión.
- Se lee al arrancar. Los programas abiertos ya saben con qué memoria de GPU trabaja el compositor y no se les
  puede cambiar, así que el panel pide volver a iniciar sesión.

**Alternativas.** `pixman` ahorraba los 46 MB de Mesa, a cambio de un segundo motor sin desenfoque, y con sombras y
esquinas por rehacer. `wgpu`, Skia o Vulkan para la barra y los paneles sumaban memoria en cada programa sin una
mejora visible.

**Consecuencias.**
- En modo CPU no se ofrecen búferes de GPU: el procesador no siempre puede leer la memoria de una placa. Los
  programas con OpenGL también dibujan por CPU, los que exigen Vulkan pueden no abrir y xdg-desktop-portal-wlr 0.7
  (Ubuntu 24.04) no comparte la pantalla ([ADR 0023](0023-capturas.md)).
- Se probó en una máquina virtual con una GPU simulada (virgl). Falta un equipo real, y en especial NVIDIA.
