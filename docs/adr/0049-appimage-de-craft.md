# 0049. Asociaciones de los AppImage de Craft

**Contexto.** Los paquetes `.deb` y `.rpm` de Craft declaran qué abre cada programa, pero instalarlos pide la
contraseña de root. El AppImage en `~/Applications` no la pide, y ni ArtCraft Launcher ni el programa declaran sus
tipos en ese caso.

**Decisión.**

- `wlwm-session` mira `~/Applications` (al empezar y con inotify) y saca de adentro de cada AppImage su `.desktop` y
  sus tipos (`--appimage-extract`, que no monta nada ni abre el programa).
- Escribe `wlwm-craft-<programa>.desktop`, que apunta a un enlace y no al AppImage: así el `AppRun`
  del programa sigue creando su entrada del menú, y el lanzador puede reescribir la suya sin pisar esta.
- El que no tiene entrada de menú propia (bajado a mano) sale en el menú con la de wlwm.
- Solo declara los tipos que no abre ningún otro programa instalado. Lo que elija el usuario siempre gana.
- Mira los AppImage que anotó ArtCraft Launcher en el menú, estén donde estén, y en `~/Applications` los que tienen
  nombre de programa de Craft. Siempre con permiso de ejecución, porque extraer ejecuta el archivo.

**Consecuencias.** Un programa nuevo bajado a mano hay que sumarlo a la lista; instalado por el lanzador, no. Un visor instalado después de la asociación
se tiene en cuenta recién en la sesión siguiente o al cambiar algo en `~/Applications`. Fuera de una sesión de wlwm no
se asocia nada.
