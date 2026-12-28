# Hoja de ruta

Lo que todavía no existe no aparece en la interfaz. Cada fase termina con algo ejecutable.

| Fase | Contenido | Estado |
|---|---|---|
| 0 | Investigación y referencias visuales | terminada |
| 1 | Compositor mínimo, anidado | terminada |
| 2 | Hardware real, decoraciones, acople, atajos, varios monitores, layer-shell | terminada |
| 3 | `wlwm-ui`, `wlwm-theme`, `wlwm-xdg`, fondo e íconos de escritorio | terminada |
| 4 | Barra y menú inicio de Windows 10 | terminada |
| 5 | Skin de Windows 11 y cambio en caliente | terminada |
| 6 | Systray, flyouts y notificaciones | terminada |
| 7 | Panel de control XP | terminada |
| 8 | Sesión, bloqueo, portales y paquetes | siguiente |
| 9 | Optimización y prueba con una skin de Windows 7 | |

## Lo que las fases terminadas dejan para después

**Fase 8**
- Restaurar los temas GTK con un botón. Hoy, desde el archivo.
- Abrir al iniciar los programas de «Inicio automático». Hoy el panel guarda cuáles, pero nadie los abre.
- Protector de pantalla y bloqueo, en el applet «Pantalla».
- Descargar los temas de GTK, íconos y cursor con revisión fija. Hoy se instalan a mano.
- Bloquear, en el menú inicio, y un acceso a la configuración en los paneles.
- Elegir qué programas pueden notificar, y configurar redes empresariales (802.1X).
- Cambiar los monitores desde otro programa (`wlr-output-management`). Hoy, desde el panel.
- Métodos de entrada (`text-input`, `input-method`), captura de pantalla y bloqueo de sesión.
- Que la sesión abra `wlwm-desktop` y `wlwm-shell` sola y los reinicie si caen. Hoy se le
  indican a wlwm al arrancar.
- Un grupo de systemd por programa abierto, y activación por D-Bus (`DBusActivatable`).
- Arrancar con greetd, GDM o SDDM.

**Fase 9**
- Barra y menú translúcidos con desenfoque, apagado por defecto. Hoy son de color sólido.

**Sin fase asignada**
- Imagen del usuario en el menú inicio.
- Crear y borrar cuentas, y cambiar la contraseña.
- Tema del cursor y velocidad de su parpadeo.
- Programas predeterminados por tipo de archivo, y configurar IP y DNS.
- Modo avión, luz nocturna y VPN en los paneles, y plegar los botones del centro de Windows 10.
- Volumen de cada programa en el panel de Windows 10. Está en el de Windows 11.
- Nombres de las distribuciones de teclado en español: los de xkb vienen en inglés.
- Animaciones al abrir paneles y ventanas, y carpetas de anclados en el menú de Windows 11.
- Al acoplar una ventana, ofrecer las demás para los lugares libres.
- Mover, renombrar y borrar íconos del escritorio, papelera, y desplazarse cuando no entran. Hoy los
  últimos no se ven.
- Arrastrar un programa de la lista del menú a los mosaicos o a la barra. Hoy, con clic derecho.
- Vigilar las subcarpetas de `applications` creadas después de arrancar.
- Más de una GPU, y cambio de GPU en caliente.
- «Mover» y «Tamaño» con el teclado en el menú de sistema.
- Miniaturas de imágenes en los íconos del escritorio.
- Cursores animados: se muestra el primer cuadro.
