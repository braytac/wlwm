# Hoja de ruta

Lo que todavía no existe no aparece en la interfaz. Cada fase termina con algo ejecutable.

| Fase | Contenido | Estado |
|---|---|---|
| 0 | Investigación y referencias visuales | terminada |
| 1 | Compositor mínimo, anidado | terminada |
| 2 | Hardware real, decoraciones, acople, atajos, varios monitores, layer-shell | terminada |
| 3 | `wlwm-ui`, `wlwm-theme`, `wlwm-xdg`, fondo e íconos de escritorio | terminada |
| 4 | Barra y menú inicio de Windows 10 | siguiente |
| 5 | Skin de Windows 11 y cambio en caliente | |
| 6 | Systray, flyouts y notificaciones | |
| 7 | Panel de control XP | |
| 8 | Sesión, bloqueo, portales y paquetes | |
| 9 | Optimización y prueba con una skin de Windows 7 | |

## Lo que las fases terminadas dejan para después

**Fase 4**
- Ícono de la aplicación en la barra de título.
- Textos de `wlwm --help` y del registro en inglés; hoy están en español.
- Menú contextual del escritorio, y mover, renombrar y borrar íconos desde ahí.
- Desplazarse cuando los íconos no entran en la pantalla. Hoy los últimos no se ven.
- Selector visual de Alt+Tab y vista de tareas. Hoy Alt+Tab cambia de ventana directamente.
- Super solo, Super+1 a 9, Super+Tab y los demás atajos de la barra y el menú inicio.

**Fase 5**
- Elegir la skin `win11`, y volver a leer una skin al editar su archivo.
- Menú de diseños de acople de Windows 11.

**Fase 6**
- Avisos en pantalla de configuración inválida o de un programa que no se pudo abrir. Hoy van al
  registro.

**Fases 7 y 8**
- Cambiar los monitores desde otro programa (`wlr-output-management`). Hoy, desde el archivo.
- Métodos de entrada (`text-input`, `input-method`), captura de pantalla y bloqueo de sesión.
- Que la sesión abra `wlwm-desktop` sola y lo reinicie si cae. Hoy se le indica a wlwm al arrancar.
- Un grupo de systemd por programa abierto, y activación por D-Bus (`DBusActivatable`).
- Arrancar con greetd, GDM o SDDM.

**Sin fase asignada**
- Más de una GPU, y cambio de GPU en caliente.
- «Mover» y «Tamaño» con el teclado en el menú de sistema.
- Miniaturas de imágenes en los íconos del escritorio.
- Cursores animados: se muestra el primer cuadro.
