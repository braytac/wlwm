# Hoja de ruta

Lo que todavía no existe no aparece en la interfaz. Cada fase termina con algo ejecutable.

| Fase | Contenido | Estado |
|---|---|---|
| 0 | Investigación y referencias visuales | terminada |
| 1 | Compositor mínimo, anidado | terminada |
| 2 | Hardware real, decoraciones, acople, atajos, varios monitores, layer-shell | siguiente |
| 3 | `wlwm-ui`, `wlwm-theme`, `wlwm-xdg`, fondo e íconos de escritorio | |
| 4 | Barra y menú inicio de Windows 10 | |
| 5 | Skin de Windows 11 y cambio en caliente | |
| 6 | Systray, flyouts y notificaciones | |
| 7 | Panel de control XP | |
| 8 | Sesión, bloqueo, portales y paquetes | |
| 9 | Optimización y prueba con una skin de Windows 7 | |

## Lo que la Fase 1 deja para después

**Fase 2**
- Backend DRM/KMS, libinput y libseat. Hoy `wlwm` solo corre dentro de otra sesión.
- Barra de título definitiva: texto, ícono, minimizar, maximizar, menú de sistema y colores de la skin.
- Maximizar, minimizar, pantalla completa y acople.
- Atajos configurables. Hoy el único es Alt+F4.
- Escala por monitor, dmabuf, selección primaria, cursor-shape, activación y los demás protocolos.

**Fase 3**
- Textos en español e inglés fuera del código. Hoy el único texto es el de `wlwm --help`, en español.
- Color de fondo reemplazado por el fondo de pantalla.
