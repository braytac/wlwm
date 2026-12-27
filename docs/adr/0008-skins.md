# 0008. Formato y carga de las skins

**Estado:** aceptado (2026-12-27)

**Decisión.**
- **Herencia clave por clave**, con ocho niveles como máximo. Un ciclo es un error.
- **La skin `win10` va dentro del binario.** Así siempre hay una válida, aunque falten archivos.
- **Un solo tipo inmutable por modo de color.** Se resuelve al cargar; quien dibuja no pregunta
  por el modo ni por el nombre de la skin.
- **Todas las claves son obligatorias** en la skin ya resuelta, y una clave desconocida es un error.
  Un valor por defecto en el código escondería un error de tipeo.
- **Las secciones de fases futuras se aceptan sin validar**, porque guardan medidas ya tomadas.
- **`win11` no se puede elegir todavía.** Le faltan valores que se completan en la Fase 5.

**Consecuencias.** Agregar una clave obliga a definirla en `win10`; las skins que heredan de ella
siguen funcionando.
