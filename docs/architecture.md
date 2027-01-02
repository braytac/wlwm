# Arquitectura

Estado: las nueve fases están implementadas. Lo que queda fuera está en la [hoja de ruta](../ROADMAP.md).

## Procesos

```
greetd / GDM / SDDM
  └─ wlwm-session            arranque, entorno, supervisión, autostart
       ├─ wlwm               compositor y gestor de ventanas
       ├─ wlwm-shell         barra, menú, systray, flyouts, notificaciones
       ├─ wlwm-desktop       fondo e íconos del escritorio
       ├─ wlwm-control       panel de control; solo mientras está abierto
       ├─ wlwm-screenshot    captura; hasta que se copia otra cosa
       └─ agente de polkit   mate-polkit u otro instalado; se apaga o cambia en el panel
wlwm
  ├─ wlwm-lock              pantalla de bloqueo; solo mientras está bloqueada
  └─ Xwayland               programas de X11; si está instalado
```

- Si `wlwm-shell` o `wlwm-desktop` caen, las ventanas siguen abiertas. `wlwm-session` los
  reinicia con espera de 0,25 s que se duplica hasta 30 s, y vuelve a cero tras 60 s estables.
- Si cae `wlwm-lock`, la pantalla sigue bloqueada y el compositor abre otro ([ADR 0022](adr/0022-bloqueo.md)).
- Al cerrar sesión no queda nada corriendo ([ADR 0024](adr/0024-sesion.md)).
- Si cae el compositor, termina la sesión: los clientes Wayland no sobreviven a su servidor.

## Dependencias entre crates

```
wlwm-config   wlwm-xdg   wlwm-theme   wlwm-ipc      sin Wayland, se prueban solos
                                                     (`wlwm-protocols`: XML propio)
      └──────────┴────┬──────┴───────────┘
                   wlwm-ui                          SCTK, tiny-skia, cosmic-text
        ┌─────────────┼──────────────┐
   wlwm-shell    wlwm-desktop   wlwm-control
        └──────── wlwm-system ───────┘              servicios por D-Bus, y sonido

wlwm-compositor  →  smithay, wlwm-config, wlwm-theme, wlwm-ipc, wlwm-ui sin SCTK
wlwm-ctl         →  wlwm-ipc, wlwm-xdg
wlwm-session     →  wlwm-config, wlwm-ipc, wlwm-xdg, wlwm-system
wlwm-lock, wlwm-screenshot  →  wlwm-ui, wlwm-theme, wlwm-config, wlwm-xdg
```

## Qué va por protocolo y qué por IPC

| Necesidad | Vía |
|---|---|
| Lista de ventanas, activar, minimizar, cerrar | wlr-foreign-toplevel-management |
| Miniaturas en vivo | `wlwm-preview-v1`, propio ([ADR 0012](adr/0012-miniaturas.md)) |
| Lugar de la barra y paneles | wlr-layer-shell |
| Monitores, resolución, escala y rotación | IPC, con prueba de 15 s ([ADR 0020](adr/0020-prueba-de-monitores.md), [0040](adr/0040-rotacion-de-monitores.md)) |
| Bloquear | ext-session-lock |
| Capturar y compartir la pantalla | ext-image-copy-capture y wlr-screencopy ([ADR 0023](adr/0023-capturas.md)) |
| Monitores desde otros programas | wlr-output-management ([ADR 0025](adr/0025-otros-programas.md)) |
| Métodos de entrada | text-input, input-method, virtual-keyboard |
| Escritorios virtuales, íconos de la barra, botón de encendido y tapa, atajos de la barra, mostrar escritorio, vista previa de acople | IPC |

IPC: `$XDG_RUNTIME_DIR/wlwm-$WAYLAND_DISPLAY.sock`, permisos 0600, un objeto JSON por línea.
Hay pedidos con respuesta y una suscripción a eventos. Cada mensaje lleva versión y tamaño
máximo; un mensaje inválido recibe un error y no cierra el compositor.

## Compositor

- Un hilo con `calloop`: Wayland, libinput, DRM, temporizadores e IPC.
- Render con `GlesRenderer` y seguimiento de daño de smithay, por GPU o por CPU según `render`. Sin GPU, el OpenGL lo
  hace Mesa con el procesador ([ADR 0031](adr/0031-modo-de-dibujo.md)). El resto de los programas de wlwm dibuja siempre por CPU.
- Los bordes y botones de ventana son texturas dibujadas con tiny-skia según la skin, y se
  regeneran solo al cambiar tamaño, estado o skin.
- La geometría de acople es una función pura (área útil, zona → rectángulo), con pruebas.
- Super suelto: se marca al pulsar y se descarta ante cualquier otra tecla, clic o rueda
  antes de soltar.
- Desenfoque: se hace en el compositor, apagado por defecto.

## wlwm-ui

- Árbol de widgets retenido, con dos pasadas: medir y ubicar. Cada widget informa su daño.
- `tiny-skia` sobre `wl_shm`, con doble búfer y solo las regiones dañadas.
- Un dibujo se pide solo ante un evento o mientras dura una animación, con `wl_surface.frame`.
- D-Bus, disco e íconos se resuelven en un hilo aparte que envía resultados por canal de
  `calloop`. El hilo que dibuja nunca espera.
- Un solo ejecutor async por proceso, el de `zbus`, y solo en shell, control, sesión y `wlwmctl`.

## Skins

Una skin es un directorio con `skin.toml` y SVG propios. La carga es:

1. Leer la skin y su cadena `inherits`, con error si hay ciclos.
2. Fusionar por clave: la hija gana.
3. Validar y convertir a tipos. Los errores indican archivo y campo.
4. Entregar un `Skin` inmutable compartido.

El código consulta tokens (`skin.taskbar.indicator`) y pide los diseños a un registro por
nombre (`tiles`, `pinned-grid`, `two-column`). Una prueba busca nombres de skin en el código y falla si aparece
alguno.

**Cambio en caliente.** Compositor, barra y escritorio vigilan el archivo de configuración y las
carpetas de skins. Al cambiar algo, cada uno carga y valida la skin por su cuenta: si es inválida
sigue la anterior y la barra muestra un aviso; si es válida la aplica y suelta la otra. La barra lleva
además los temas a los programas GTK, en un hilo aparte ([ADR 0013](adr/0013-temas-gtk.md)).

## Configuración

`$XDG_CONFIG_HOME/wlwm/config.toml`, con `version` y migraciones encadenadas. Escritura a un
temporal en el mismo directorio, `fsync` y `rename`. Se vigila el directorio, no el archivo,
porque `rename` cambia el inodo. Si el archivo es inválido se conserva la última configuración
válida y se avisa con archivo, línea y campo.

El panel de control escribe el mismo archivo: solo las claves que cambian, sin perder los comentarios
([ADR 0019](adr/0019-panel-de-control.md)).

## Riesgos

| Riesgo | Mitigación |
|---|---|
| Memoria de 120 MB PSS: medidos 160 MB al arrancar en la Fase 7, y 176 MB después de usar los paneles en la Fase 6, a 1080p sin GPU. El panel de control suma 15 MB mientras está abierto; 48 de ellos son de Mesa dibujando por CPU | repetir en un equipo con GPU; revisar en cada fase |
| smithay cambia su API | revisión fijada, actualizaciones aisladas |
| DRM/KMS solo se probó en una máquina virtual, por CPU y con una GPU simulada (virgl) | falta probar en un equipo real |
| Aplicaciones GTK4 con decoración propia | se respeta la suya; no se fuerza |
| Copiar Mica sin desenfoque | color sólido por defecto, medido de capturas |

## Plan y criterios de la Fase 1

Plan: workspace, compositor con winit, xdg-shell, decoración KDE, teclado y puntero, mover,
redimensionar, enfocar, cerrar, y prueba de integración sin pantalla.

Se acepta si:

- `wlwm` abre anidado y muestra una terminal y pcmanfm a la vez.
- pcmanfm aparece sin barra de título propia duplicada.
- Mover, redimensionar desde los ocho bordes, enfocar y cerrar funcionan, con capturas.
- La prueba automática abre, mueve y cierra una ventana.
- `fmt`, `clippy -D warnings` y `test` pasan en todo el workspace.

## Plan y criterios de la Fase 2

Plan: ventanas (minimizar, maximizar, pantalla completa, acople, escritorios), barra de título,
atajos desde un archivo, protocolos del shell, y pantalla real con varios monitores.

Se acepta si:

- Cada comportamiento tiene una prueba automática o una captura.
- `wlwm` arranca sin otro escritorio debajo, en una máquina virtual con dos monitores, y soporta
  conectar y desconectar uno.
- Una barra externa hecha con layer-shell reserva su espacio, y otra herramienta lista y maneja
  las ventanas.
- Un archivo de configuración inválido no impide arrancar.
- `fmt`, `clippy` y `test` pasan. La compilación para pantalla real no necesita un servidor X ni enlaza `libX11`;
  Xwayland es opcional ([ADR 0043](adr/0043-programas-x11.md)).

## Plan y criterios de la Fase 3

Plan: skins, interfaz propia, aplicaciones e íconos según las normas de freedesktop, y escritorio.

Se acepta si:

- Cambiar un color en `skin.toml` cambia el marco sin tocar código, y una skin inválida no impide
  arrancar.
- Una skin puede heredar de otra; un ciclo de herencia da un error claro.
- Un `.desktop` defectuoso se omite y ningún comando pasa por una shell.
- El fondo y los íconos se ven a la escala de su monitor, y crear o borrar un archivo actualiza el
  escritorio.
- Con doble clic se abre una carpeta en pcmanfm y un archivo en su programa.
- En reposo no usa CPU, y se mide la memoria de compositor y escritorio juntos.
- `fmt`, `clippy` y `test` pasan.

## Plan y criterios de la Fase 4

Plan: comunicación entre compositor y barra, barra, menú inicio, miniaturas, Alt+Tab y vista de
tareas, y comparación con las capturas.

Se acepta si:

- La lista de programas sale solo de archivos `.desktop` y se actualiza sola al instalar o quitar.
- Lo anclado y su orden se conservan al reiniciar, y las ventanas se agrupan por programa.
- Super solo abre el menú; Super con otra tecla no.
- El menú se maneja entero con el teclado, y la búsqueda ignora tildes y mayúsculas.
- Si la barra se cae, las ventanas siguen abiertas.
- La geometría difiere hasta 1 px de las capturas y los colores planos hasta ΔE 3; lo que no llegue
  se informa con su causa.
- El menú aparece en 50 ms o menos y en reposo no se usa CPU.
- `fmt`, `clippy` y `test` pasan, con pruebas de imagen de la barra y el menú.

## Plan y criterios de la Fase 5

Plan: skin de Windows 11, menú con anclados y recomendado, esquinas y sombras, diseños de acople,
cambio en caliente con temas GTK, y comparación con las capturas.

Se acepta si:

- Pasar de Windows 10 a 11 y volver no cierra ventanas ni reinicia procesos, y tarda 500 ms o menos.
- pcmanfm abierto cambia de tema sin reiniciarse, y se puede restaurar la configuración GTK previa.
- El menú se maneja entero con el teclado, y «Recomendado» sale de archivos recientes y programas
  nuevos.
- El código no pregunta qué skin está activa, y una skin inválida deja la anterior.
- La geometría difiere hasta 1 px y los colores planos hasta ΔE 3; se informa lo que no llegue.
- `fmt`, `clippy` y `test` pasan, con pruebas de imagen de la skin nueva.

## Plan y criterios de la Fase 6

Plan: íconos de otros programas y sus menús, indicadores propios, paneles de cada Windows,
notificaciones, avisos de volumen y brillo, y avisos de wlwm.

Se acepta si:

- Un programa real muestra su ícono y su menú, y el ícono desaparece si el programa se cierra.
- Los íconos se muestran u ocultan arrastrándolos, y se recuerda.
- Cada indicador aparece solo si existen el servicio y el hardware, y refleja los cambios.
- Volumen, red y Bluetooth se manejan desde los paneles de cada Windows.
- Las notificaciones tienen acciones, urgencia, reemplazo, historial y «no molestar».
- Una configuración inválida o un programa que no abre avisan en pantalla.
- En reposo no se usa CPU.
- La geometría difiere hasta 1 px y los colores planos hasta ΔE 3; se informa lo que no llegue.
- `fmt`, `clippy` y `test` pasan, con pruebas contra un bus de D-Bus de verdad.

## Plan y criterios de la Fase 7

Plan: guardar la configuración desde un programa, controles y marco de XP, ventana principal, catorce
applets, accesos desde el menú, la barra y el escritorio, y comparación con las capturas.

Se acepta si:

- El panel se ve igual con cualquier skin y recuerda la vista elegida.
- El selector de apariencia muestra las skins que hay en el disco, sin tocar código.
- Un cambio de resolución pide confirmación y se deshace solo a los 15 s.
- Cada opción visible hace algo de verdad, y lo que necesita permisos pasa por polkit.
- Si falta un servicio, el applet lo dice y no se cuelga.
- Todo se maneja también con el teclado.
- Al cerrarlo no queda nada corriendo.
- La geometría difiere hasta 1 px y los colores planos hasta ΔE 3; se informa lo que no llegue.
- `fmt`, `clippy` y `test` pasan, con pruebas de imagen y de uso del panel.

## Plan y criterios de la Fase 8

Plan: programa que inicia y vigila la sesión, bloqueo, capturas y portales, agente de polkit, y paquetes
para Debian y Arch.

Se acepta si:

- La sesión arranca desde la pantalla de ingreso, con systemd y sin él.
- Si la barra o el escritorio se caen, vuelven solos y las ventanas siguen abiertas.
- Si el bloqueador se cae la pantalla sigue bloqueada, y wlwm nunca guarda ni registra la contraseña.
- Cerrar sesión no deja nada corriendo.
- Una captura se guarda y se puede pegar, y un programa puede compartir la pantalla.
- Los paquetes se instalan y se desinstalan limpios.
- El escritorio queda usable en 1,5 s o menos, o se muestran la medición y la causa.
- `fmt`, `clippy` y `test` pasan.

## Plan y criterios de la Fase 9

Plan: medir y bajar el consumo, desenfoque opcional, skins de Windows 7 y XP con el menú de dos columnas, y
pestañas para elegir los temas de íconos y de GTK.

Se acepta si:

- Cada objetivo de rendimiento tiene su medición y, si no se cumple, su causa.
- Las skins nuevas aparecen solas en el panel de control y se cambian sin cerrar ventanas.
- Su menú sale de los programas instalados y se maneja entero con el teclado.
- El compositor y el panel de control no tienen código que nombre a una skin.
- Las capturas comparadas informan sus diferencias. No se inventa un modo oscuro.
- Los temas de íconos y de GTK se eligen, se aplican y se puede volver a los de la skin.
- `fmt`, `clippy` y `test` pasan.
