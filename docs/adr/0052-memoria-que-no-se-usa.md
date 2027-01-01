# 0052. Devolver la memoria que ya no se usa

**Estado:** aceptado (2027-01-01)

**Contexto.** Medido sin GPU, con una ventana de 1280x800: `wlwm-desktop` ocupaba 56 MB, y 49 eran memoria propia, aunque
el fondo ya estaba entregado. `malloc` sube solo el tamaño desde el que pide memoria aparte, y los fondos siguientes
quedaban en la reserva del hilo que los lee, de la que `malloc_trim` no devuelve el final.

El compositor tenía 51 MB pedidos en total. Según `heaptrack`, 50 los pide Mesa: unos 27 al crear el contexto de dibujo
por CPU, 15 al compilar sombreadores y el resto al activarlo y dibujar. Lo de wlwm no llega a 2.

**Decisión.**
- `wlwm-desktop` fija ese tamaño en 1 MiB al arrancar: las imágenes grandes se piden aparte y vuelven al sistema al
  soltarlas.
- Después de compilar su último sombreador, el compositor llama a `glReleaseShaderCompiler`. Es una orden estándar de
  OpenGL ES, y el controlador puede ignorarla. Si se compila otro, Mesa vuelve a preparar lo que necesite.

**Consecuencias.** En la misma prueba, la memoria propia del escritorio baja de 49 a 4 MB y la del compositor de 64 a 57.
Los 27 MB del contexto son de Mesa al dibujar por CPU y no se pueden evitar desde wlwm. Falta medir con una GPU.
