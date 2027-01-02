# 0056. Desinstalar con el gestor de paquetes

**Estado:** aceptado (2027-01-01); la [0057](0057-agregar-programas.md) cambia quién ejecuta el gestor y deja quitar
varios a la vez

**Contexto.** «Agregar o quitar programas» solo abría el gestor de software instalado. Synaptic pedía la contraseña y no
mostraba nada: corre como root, y Xwayland solo admite al usuario de la sesión.

**Decisión.**
- «Desinstalar» busca qué paquete trae el `.desktop` del programa y lo quita con `apt-get remove`, `pacman -Rsc`, `dnf`,
  `yum` o `zypper`. Puede haber más de uno instalado: se usa el primero que conoce el archivo.
- Si otros paquetes dependen de lo elegido, antes avisa cuántos son, nombra cinco y deja ver todos en «Detalles»
  (2027-01-02). Si no hay ninguno, no pregunta. Averiguarlo no necesita permisos.
- La contraseña la pide `pkexec`, con el agente de polkit de la sesión, y no `sudo`, que necesita una terminal.
- Si también se iría wlwm, no lo hace: dejaría la sesión a medias.
- Con `pacman` se usa `-Rsc`, que quita en cascada los que dependen, como `apt` y `dnf` (2027-01-02).
- wlwm deja que root abra ventanas en Xwayland, como `xhost +si:localuser:root`. Root ya puede todo en el equipo.

**Consecuencias.** Lo que no instaló uno de esos gestores (Flatpak, Snap, AppImage) no se quita desde ahí, y el aviso dice
dónde está su archivo. `dnf` y `pacman` quitan además lo que queda sin uso: figura en «Detalles», y por sí solo no
abre el aviso.
