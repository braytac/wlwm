# 0034. Logotipo del botón inicio según el tema de íconos

**Estado:** aceptado (2026-12-28)

**Decisión.** Si el tema de íconos activo trae `start-here.png`, el botón inicio lo muestra. Si no, sigue el
símbolo de wlwm.

- El tema activo es el primero instalado de la lista de la skin, con el elegido a mano adelante. No cuentan los
  temas ocultos, como `wlwm-win10`, que solo completan a otro.
- Vale solo el archivo del propio tema, no el de sus padres: heredarían el logotipo de otro escritorio.
- Solo PNG. El tema Win11 no trae ninguno: tiene `start-here.svg`, que en 16, 22 y 24 px es una manzana.
- Se usa el PNG más grande, achicado. En Windows-10 los de 22 y 24 px son blancos y no se ven sobre una barra clara.
- En la skin de Windows 7, donde el botón es solo un dibujo, el logotipo ocupa el botón entero.

**Consecuencias.** wlwm no incluye ninguno de esos logotipos: salen de lo que el usuario instaló
([ADR 0003](0003-temas-externos.md)).
