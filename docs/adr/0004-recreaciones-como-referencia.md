# 0004. Recreaciones web para los huecos de las capturas

**Estado:** aceptado (2026-12-27). Fuentes y precedencia definidas por Henry.

**Contexto.** Faltaban capturas de varios elementos. Se decidió completarlas con dos
recreaciones: [Win10online](https://github.com/siquan001/Win10online) y
[win11React](https://github.com/blueedgetechno/win11React). Ambas imitan Windows, no lo son.

**Decisión.** El orden de precedencia de cada valor es:

1. Medido en una captura real, si el valor se puede leer. Un color mezclado con el fondo de
   pantalla no se puede leer: ahí se usa el de la recreación.
2. El elemento en la recreación de esa versión: win11React para Windows 11 y Win10online para
   Windows 10.
3. Si la recreación no tiene el elemento en ese modo, la geometría sale del otro modo, o de la
   captura real si la hay, y los colores y filas, de los menús y ventanas de la misma recreación.

No se usan otras fuentes. Los tokens de WinUI se evaluaron y se descartaron. En `skin.toml`
cada valor de 2 y 3 lleva su origen en un comentario.

**Consecuencias.** La tolerancia de ±1 px y ΔE2000 ≤ 3 solo prueba parecido con Windows en lo
del nivel 1. En lo demás prueba parecido con la recreación, y los informes de las Fases 4 a 7
lo van a indicar. Si aparece una captura real, reemplaza el valor.

De los dos proyectos se toman medidas y colores. No se copian código, íconos ni imágenes:
incluyen íconos de Microsoft, que la sección 13 excluye.
