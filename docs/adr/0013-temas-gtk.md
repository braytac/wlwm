# 0013. La barra lleva la skin a los programas GTK

**Estado:** aceptado (2026-12-27)

**Contexto.** Un cambio de skin tiene que alcanzar a los programas GTK abiertos. En Wayland, GTK 3
obedece a GSettings antes que a `settings.ini`, y solo con GSettings cambia sin reiniciarse. Esas dos
configuraciones son del usuario y también las usan otros escritorios.

**Decisión.** Lo hace `wlwm-shell`, en un hilo aparte, por las dos vías. Usa el comando `gsettings`
en vez de sumar una dependencia de GLib. Antes de tocar nada guarda los valores previos en un
archivo; si no puede guardarlos, no cambia nada. Cambia solo sus seis claves y respeta el resto del
archivo. `appearance.gtk = false` devuelve cada valor, o la deja sin definir si no lo estaba.

Dentro de otro escritorio no cambia nada salvo que se pida: es la sesión en uso del usuario. El
compositor lo indica con la variable `WLWM_NESTED`.

**Consecuencias.** El respaldo es de la primera vez: lo que el usuario cambie después por fuera se
pierde al restaurar. Sin `gsettings` instalado, los programas toman el tema al abrirse. El cambio
vale también en otros escritorios que lean GSettings, hasta que se restaure.
