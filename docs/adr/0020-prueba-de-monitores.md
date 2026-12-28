# 0020. Probar una configuración de monitores

**Estado:** aceptado (2026-12-28)

**Contexto.** Una resolución que el monitor no soporta deja sin ver la pantalla para volver atrás.

**Decisión.**
- El panel pide probar los monitores por IPC, y no escribe nada hasta que se confirma.
- **La cuenta de 15 s la lleva el compositor.** Si el panel se cierra o se cuelga, la configuración
  anterior vuelve igual.
- En la pregunta, Intro y Escape significan «No».
- Un cambio del archivo durante la prueba no la corta, salvo que toque los monitores.
- El compositor rechaza dejar todos los monitores apagados.
- El arrastre pega cada monitor a otro: no quedan huecos por los que el puntero no pase.

**Consecuencias.** La resolución elegida se guarda en `[[outputs]]` por el nombre del conector.
