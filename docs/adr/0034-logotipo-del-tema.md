# 0034. Logotipo del botón inicio según el tema de íconos

**Estado:** aceptado (2026-12-28)

**Decisión.** Si el tema de íconos activo trae `start-here.png`, el botón inicio lo muestra. Si no, sigue el
símbolo de wlwm.

- El tema activo es el primero instalado de la lista de la skin, con el elegido a mano adelante. No cuentan los
  temas ocultos, como `wlwm-win10`, que solo completan a otro.
- Vale solo el archivo del propio tema, no el de sus padres: heredarían el logotipo de otro escritorio.
- Solo PNG. El tema Win11 no trae ninguno: tiene `start-here.svg`, que en 16, 22 y 24 px es una manzana.
- La skin de Windows 11 usa siempre un mismo logotipo, con cualquier tema de íconos: el
  `status/32/start-here.svg` de Win11-icon-theme. Lo pide con `taskbar.start_logo`. Viene con
  wlwm, así se ve aunque ese tema no esté instalado.
- Se usa el PNG más grande, achicado. En Windows-10 los de 22 y 24 px son blancos y no se ven sobre una barra clara.
- En la skin de Windows 7, donde el botón es solo un dibujo, el logotipo ocupa el botón entero.

**Consecuencias.** El de Windows 11 es una excepción al [ADR 0003](0003-temas-externos.md): se redistribuye un archivo
de un tema externo, con licencia GPL-3.0. Los demás logotipos salen de lo que el usuario instaló.
