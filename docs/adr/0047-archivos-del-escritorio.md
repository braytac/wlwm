# 0047. Archivos y lugares de los íconos del escritorio

**Contexto.** El escritorio solo abría y creaba carpetas, y no mostraba lo que no entraba en la pantalla.

**Decisión.**

- Borrar envía a la papelera de freedesktop.org (`$XDG_DATA_HOME/Trash`), sin preguntar. El borrado definitivo es desde la Papelera (ADR 0048).
- Pegar nunca pisa: agrega un número al nombre.
- El portapapeles usa `x-special/gnome-copied-files` y `text/uri-list`, como los gestores de archivos.
- Los lugares se guardan en `$XDG_STATE_HOME/wlwm/desktop.toml`, por nombre, recién al arrastrar un ícono.
- Lo que no entra queda en columnas a la derecha, que se recorren con la rueda o las flechas.

**Consecuencias.** La papelera no usa la carpeta `.Trash` de otros discos. Arrastrar archivos entre programas
queda para después.
