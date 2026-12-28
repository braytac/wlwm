# 0030. Temas de íconos y de GTK elegidos a mano

**Estado:** aceptado (2026-12-28)

**Decisión.** El tema elegido va antes que los de la skin, en vez de reemplazarlos. Así, los íconos que le falten
salen de la skin, y si se desinstala todo vuelve a como estaba.

Elegir un tema de GTK activa `gtk = true`, también dentro de otro escritorio: es lo que se pidió. La nota de la
pestaña avisa que ahí cambia los dos.

La muestra de un tema de GTK sale de los colores que declara su hoja de estilos, sin cargar GTK. Si no se
entienden, se muestra solo el nombre.

`animations = false` pide a los programas GTK que no usen animaciones. wlwm no tiene animaciones propias.
