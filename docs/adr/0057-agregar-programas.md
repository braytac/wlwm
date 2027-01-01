# 0057. Agregar y actualizar programas

**Estado:** aceptado (2027-01-01)

**Contexto.** El panel desinstalaba, pero para agregar había que tener otro gestor de software. `apt-get update` y
`pacman -Sy` exigen ser root aunque solo se quiera mirar qué hay.

**Decisión.**
- Dos cuadros: «Agregar o actualizar programas» y «Quitar programas», que ahora quita varios a la vez. Los dos tienen el
  contenido de Windows XP.
- El panel y todos sus cuadros llevan el marco de la apariencia elegida, que dibuja el compositor. Se pidió así: con el
  marco de XP parecían de otro escritorio.
- Solo usa los repositorios que la distribución ya tiene configurados, con apt, dnf y pacman. yum y zypper, por ahora,
  solo desinstalan.
- Dos programas corren como root, en `/usr/lib/wlwm`, cada uno con su regla de polkit:
  - `refresh-packages` trae la lista. La sesión activa puede hacerlo sin contraseña, así que no acepta nada más que el
    nombre del gestor. dnf no lo usa: guarda una lista por usuario.
  - `change-packages` instala, actualiza y quita, siempre con contraseña. Revisa cada nombre, para que ninguno pueda ser
    una opción, una ruta o un comodín.
- Son dos y no uno con una regla por pedido: así que polkit elija la regla equivocada no puede dar más permisos.
- Al abrir, la lista se trae de nuevo si tiene más de una hora. Mientras tanto se puede buscar en la anterior.
- En Arch la lista va a una copia, como hace `checkupdates`, y todo cambio es `pacman -Syu`: instalar un paquete suelto
  con la base al día y los programas no puede romper otros. Por eso marcar una actualización marca todas.
- Antes de cambiar algo se muestra todo: lo pedido, lo que hace falta y lo que se quitaría. Si se iría wlwm, no se hace.
  `apt` recibe `--no-remove` salvo que se haya mostrado qué quita.
- Las bibliotecas y los paquetes de desarrollo no se muestran salvo que se pida: en Ubuntu hay 90.000 paquetes. Se
  reconocen por el nombre y, con apt, también por la sección. Los que se pueden actualizar se ven siempre.
- Con apt, los archivos de configuración cambiados se conservan, porque no hay una terminal donde preguntar.

**Consecuencias.** dnf 4 no dice qué cambiaría sin ser root: el cuadro lo avisa. La salida del gestor queda en
`~/.local/state/wlwm/changes.log`. AUR, Flatpak, Snap, agregar repositorios y cambiar de versión de la distribución quedan
afuera.
