# 0007. Pantalla real con una sola GPU

**Estado:** aceptado (2026-12-27). Lo de los crates de X11 lo reemplaza el [ADR 0043](0043-programas-x11.md), y lo de `dev-winit`, el [ADR 0044](0044-ventana-en-los-paquetes.md).

**Contexto.** smithay ofrece render entre varias GPU, a costa de otro renderizador y de copias
entre placas.

**Decisión.**
- Se usa una sola GPU: la principal del asiento o, si falla, la primera que se pueda abrir. Sus
  monitores funcionan; los conectados a otra placa quedan apagados.
- Cada cambio (conexión, configuración, regreso de otra terminal) compara los monitores
  encendidos con los que deberían estarlo y aplica la diferencia. Hay un solo camino para todos.
- El hardware tiene un único dueño y las fuentes de eventos guardan referencias débiles. Al salir,
  las pantallas se liberan antes que la sesión, y la consola vuelve.
- `dev-winit` deja de estar activado por defecto, como preveía la decisión 0005: la compilación
  normal no incluye crates de X11.

**Consecuencias.** En una notebook con dos GPU, una salida de video cableada a la segunda no se
enciende. Queda anotado en la hoja de ruta.
