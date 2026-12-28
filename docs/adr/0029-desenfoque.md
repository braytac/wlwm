# 0029. Desenfoque de la barra y los paneles

**Estado:** aceptado (2026-12-28)

**Decisión.** Lo hace el compositor, porque solo él ve lo que hay detrás. Dibuja esa parte cuatro veces más
chica en una textura propia, la desenfoca a lo ancho y a lo alto, y la muestra agrandada debajo de la barra o
el panel. La rehace solo si algo de atrás cambió.

Está apagado de fábrica y necesita la transparencia. Vale para las superficies de wlwm, no para otros programas.

**Alternativas.** El protocolo `ext-background-effect` para que cualquier programa lo pida: ningún programa de los
que usa wlwm lo necesita hoy.

**Consecuencias.** Sin un sombreador compatible queda translúcido, sin desenfocar. Apagado no ocupa memoria.
