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
| 8 | Sesión, bloqueo, portales y paquetes | terminada |
| 9 | Optimización, skins de Windows 7 y XP, y temas de íconos y de GTK a elección | terminada |

## Lo que queda para después

- Editar un acceso directo ya creado. Hoy se borra y se crea de nuevo.
- Programas X11: verlos nítidos en monitores con escala, arrastrar y soltar con los de Wayland, y volver a abrir
  Xwayland si se cae.
- Imagen del usuario en el menú inicio.
- Reordenar los anclados del menú de Windows 7 y XP arrastrándolos, y submenús con los archivos recientes.
- Paneles propios de Windows 7 y XP: volumen vertical, reloj de agujas y globos de aviso. Hoy usan los de Windows 10.
- Temas de GTK de Windows 7 y XP en `wlwm-themes`, y descargar los de GTK, el cursor y la letra desde el Panel de control.
- Crear y borrar cuentas, y cambiar la contraseña.
- Tema del cursor y velocidad de su parpadeo.
- Programas predeterminados por tipo de archivo, y configurar IP y DNS.
- Modo avión, luz nocturna y VPN en los paneles, y plegar los botones del centro de Windows 10.
- Volumen de cada programa en el panel de Windows 10. Está en el de Windows 11.
- Nombres de las distribuciones de teclado en español: los de xkb vienen en inglés.
- Animaciones al abrir paneles y ventanas, y carpetas de anclados en el menú de Windows 11.
- Al acoplar una ventana, ofrecer las demás para los lugares libres.
- En la Papelera, ver lo que se tiró en discos externos.
- Arrastrar archivos entre el escritorio y otros programas, o soltarlos sobre una carpeta.
- Arrastrar un programa de la lista del menú a los mosaicos o a la barra. Hoy, con clic derecho.
- Vigilar las subcarpetas de `applications` creadas después de arrancar.
- Más de una GPU, y cambio de GPU o de modo de dibujo sin volver a iniciar sesión.
- «Mover» y «Tamaño» con el teclado en el menú de sistema.
- Miniaturas de imágenes en los íconos del escritorio.
- Cursores animados: se muestra el primer cuadro.
- Elegir qué programas pueden notificar, y configurar redes empresariales (802.1X).
- Métodos de entrada en los campos de wlwm, como la búsqueda y Ejecutar. Hoy, solo en los otros programas.
- Compartir una sola ventana. Depende del portal.
- Avisarle a logind que la pantalla está bloqueada (`LockedHint`).
- Usar frecuencia variable en los monitores.
- Límites para programas aislados (`security-context`).
- Entrar desde GDM y SDDM: usan la misma entrada que greetd, pero solo se probó con greetd.
- Compilar el paquete en Arch: la receta se armó con lo compilado en Ubuntu.
