# 0056. Desinstalar con el gestor de paquetes

**Estado:** aceptado (2027-01-01); la [0057](0057-agregar-programas.md) cambia quién ejecuta el gestor y deja quitar
varios a la vez

**Contexto.** «Agregar o quitar programas» solo abría el gestor de software instalado. Synaptic pedía la contraseña y no
mostraba nada: corre como root, y Xwayland solo admite al usuario de la sesión.

**Decisión.**
- «Desinstalar» busca qué paquete trae el `.desktop` del programa y lo quita con `apt-get remove`, `pacman -Rs`, `dnf`,
  `yum` o `zypper`. Puede haber más de uno instalado: se usa el primero que conoce el archivo.
- Antes muestra los otros paquetes que se irían. Averiguarlo no necesita permisos.
- La contraseña la pide `pkexec`, con el agente de polkit de la sesión, y no `sudo`, que necesita una terminal.
- Si también se iría wlwm, no lo hace: dejaría la sesión a medias.
- `pacman -Rs` no quita lo que otros necesitan. Se avisa cuáles son, en lugar de usar `-Rsc`.
- wlwm deja que root abra ventanas en Xwayland, como `xhost +si:localuser:root`. Root ya puede todo en el equipo.

**Consecuencias.** Lo que no instaló uno de esos gestores (Flatpak, Snap, AppImage) no se quita desde ahí, y el aviso dice
dónde está su archivo. `dnf` y `pacman` quitan además las dependencias que quedan sin uso; con `dnf` no aparecen en la lista
previa.
