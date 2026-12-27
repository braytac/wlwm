# Hoja de ruta

Lo que todavía no existe no aparece en la interfaz. Cada fase termina con algo ejecutable.

| Fase | Contenido | Estado |
|---|---|---|
| 0 | Investigación y referencias visuales | terminada |
| 1 | Compositor mínimo, anidado | terminada |
| 2 | Hardware real, decoraciones, acople, atajos, varios monitores, layer-shell | terminada |
| 3 | `wlwm-ui`, `wlwm-theme`, `wlwm-xdg`, fondo e íconos de escritorio | siguiente |
| 4 | Barra y menú inicio de Windows 10 | |
| 5 | Skin de Windows 11 y cambio en caliente | |
| 6 | Systray, flyouts y notificaciones | |
| 7 | Panel de control XP | |
| 8 | Sesión, bloqueo, portales y paquetes | |
| 9 | Optimización y prueba con una skin de Windows 7 | |

## Lo que la Fase 2 deja para después

**Fase 3**
- Colores y medidas del marco leídos de la skin. Hoy son los de Windows 10, en `theme.rs`.
- Color de fondo reemplazado por el fondo de pantalla.
- Ícono de la aplicación en la barra de título.
- Textos de `wlwm --help` y del registro en inglés; hoy están en español.

**Fase 4**
- Selector visual de Alt+Tab y vista de tareas. Hoy Alt+Tab cambia de ventana directamente.
- Super solo, Super+1 a 9, Super+Tab y los demás atajos de la barra y el menú inicio.

**Fase 5**
- Menú de diseños de acople de Windows 11.

**Fase 6**
- Aviso en pantalla de configuración inválida. Hoy va al registro.

**Fases 7 y 8**
- Cambiar los monitores desde otro programa (`wlr-output-management`). Hoy, desde el archivo.
- Métodos de entrada (`text-input`, `input-method`), captura de pantalla y bloqueo de sesión.
- Arrancar con greetd, GDM o SDDM.

**Sin fase asignada**
- Más de una GPU, y cambio de GPU en caliente.
- «Mover» y «Tamaño» con el teclado en el menú de sistema.
- Cursores animados: se muestra el primer cuadro.
