# 0028. Degradados y formas propias en las skins

**Estado:** aceptado (2026-12-28)

**Contexto.** Windows 7 y XP usan degradados, un botón inicio que no es un cuadrado y botones de ventana con
forma. El motor solo conocía colores lisos y rectángulos.

**Decisión.**
- Un color puede tener además un degradado vertical, en su propia sección. El color liso queda para lo que
  no admite degradados.
- El botón inicio, los botones de ventana y el ancho de los programas abiertos son medidas opcionales del
  `skin.toml`. Sin ellas, todo se dibuja como antes.
- El menú es un diseño nuevo, `two-column`, que comparten las dos skins. El campo de búsqueda fijo es una opción.
- `modes` dice qué modos existieron. No se inventa un modo oscuro para Windows 7 ni XP.
- Red, volumen, calendario y notificaciones usan los paneles de Windows 10 con otros colores.

**Consecuencias.** El degradado del título de Windows XP va de arriba hacia abajo, como el real, pero el borde
de sus ventanas tiene un solo tono y el original, cuatro. Una skin sin `inherits` tiene que sumar las claves nuevas.

**Medición.** Para las dos skins, sin contar los archivos de skin:

| Parte | Líneas nuevas |
|---|---|
| Menú de dos columnas | unas 950 |
| Motor de skins, dibujo y barra, que sirven para cualquier skin | unas 680 |
| Compositor: marcos con forma y degradado | unas 190 |
| Código que nombra a Windows 7 o XP | 2, las que las incluyen en el programa |

Cada skin ocupa entre 170 y 190 líneas de `skin.toml`.
