# 0036. Descarga automática de los íconos de cada apariencia

**Estado:** aceptado (2026-12-28); `git` y la revisión fija los reemplaza el [ADR 0051](0051-descargas-sin-git.md)

**Contexto.** Los temas solo se bajaban con `wlwm-themes` en una terminal, y nada lo avisaba. Los de Windows 7 y XP no
estaban, y un repositorio ajeno puede desaparecer.

**Decisión.**
- Al aplicar una apariencia en el Panel de control, si su tema de íconos no está instalado se descarga a
  `~/.local/share/icons`. Se activa cuando está completo. Mientras tanto se ven los íconos que haya.
- Descarga `wlwm-themes --icons`, con la lista de temas de la skin: baja el primero que conoce. Así sirve también para
  una skin que herede de otra, y el código no nombra ninguna.
- Cada tema se busca en dos repositorios, en la misma revisión: el original y una copia en github.com/braytac. El de
  Windows 10 al revés: primero la copia de `kali-undercover`, porque así se pidió, y después el original de GitLab.
- La barra y el escritorio vigilan esa carpeta. Por eso la descarga sigue y se activa aunque se cierre el panel, y también
  se activa un tema instalado a mano.
- Cambiar de apariencia deja el tema de íconos en «Según la apariencia». Con uno elegido a mano no se descarga nada.
- Volver a aplicar la apariencia que ya está reintenta una descarga que falló.
- En Windows 7 y XP, `wlwm-win10` pasa a completar al tema propio en vez de ir adelante. Y un tema oculto no se les da a
  los programas GTK si falta el que completa.

**Alternativas.** Incluir los temas en los paquetes los redistribuiría ([ADR 0003](0003-temas-externos.md)).

**Consecuencias.** Reemplaza «nadie lo ejecuta solo» del [ADR 0026](0026-descarga-de-temas.md). `git` pasa a ser
recomendado, y en Arch, obligatorio. Los temas de GTK, el cursor y la letra se siguen bajando a mano.
