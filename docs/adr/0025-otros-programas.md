# 0025. Métodos de entrada y monitores desde otros programas

**Estado:** aceptado (2026-12-28)

**Decisión.**
- `text-input-v3`, `input-method-v2` y `virtual-keyboard`, con las implementaciones de smithay. La lista de
  sugerencias va al lado del texto, sin taparlo.
- `wlr-output-management` es propio, porque smithay no lo trae. Lo que cambia otro programa vale hasta que
  se vuelve a leer la configuración: el archivo sigue siendo el que manda. Se rechazan el giro, la
  frecuencia variable y apagar el último monitor.

**Consecuencias.** Los campos de texto de wlwm todavía no usan métodos de entrada.
