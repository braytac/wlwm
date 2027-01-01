# 0054. Elementos recientes escondidos

**Estado:** aceptado (2027-01-01)

**Contexto.** Los menús de Windows 10 y 11 mostraban los programas recién instalados y los archivos abiertos hace poco.

**Decisión.**
- De fábrica no se muestran. `recent`, en `[start_menu]`, los activa, y tiene su casilla en el Panel de control, «Barra
  de tareas y menú Inicio». Vale para todas las skins.
- Escondidos, el historial ni se lee. En el menú de Windows 11, los anclados ocupan el lugar de «Recomendado».
- «Borrar la lista» vacía `recently-used.xbel`, que comparten todos los programas. No toca los archivos.

**Consecuencias.** Los programas siguen anotando lo que abren: wlwm no desactiva el historial.
