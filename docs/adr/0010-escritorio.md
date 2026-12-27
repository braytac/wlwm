# 0010. Fondo e íconos del escritorio

**Estado:** aceptado (2026-12-27)

**Contexto.** `pcmanfm --desktop` termina con un error en Wayland, así que el escritorio es propio.

**Decisión.**
- **Dos superficies.** El fondo va en cada monitor y los íconos solo en el principal, como en
  Windows. El principal es el que está en el origen; si no hay, el de más a la izquierda.
- **Un `.desktop` es un acceso directo solo si es ejecutable.** Si no, se muestra con su nombre real
  y se abre como cualquier archivo. Evita que uno descargado se haga pasar por otra cosa.
- **Ningún comando pasa por una shell.** `Exec` se separa en argumentos según la norma, y un
  archivo con un `Exec` inválido se omite.
- **Las carpetas se abren con pcmanfm** si el usuario no eligió otro programa. Para un archivo sin
  programa predeterminado se usa el primero que declare su tipo, por orden alfabético.
- **Los programas arrancan en la carpeta personal**, salvo que su `.desktop` indique otra.

**Consecuencias.** Los íconos se ordenan solos: carpetas primero y después por nombre. Moverlos
exige guardar posiciones y queda para más adelante.
