# 0004. Recreaciones web para los huecos de las capturas

**Estado:** aceptado (2026-12-27). Las fuentes las eligió Henry.

**Contexto.** Faltaban capturas de varios elementos. Se decidió completarlas con dos
recreaciones: [Win10online](https://github.com/siquan001/Win10online) y
[win11React](https://github.com/blueedgetechno/win11React). Ambas imitan Windows, no lo son.

**Decisión.** El orden de precedencia de cada valor es:

1. Medido en una captura real.
2. Token publicado por Microsoft en WinUI (microsoft-ui-xaml, MIT). Describe los controles de
   aplicaciones; para la barra y los paneles es una aproximación.
3. win11React, que coincide con las capturas reales dentro de 4 px en lo comparable, salvo el
   alto de los ajustes rápidos.
4. Win10online, que se aparta más: su barra mide 45 en vez de 40.
5. Derivado: la geometría de un modo vale para el otro; lo que no tiene ninguna fuente usa los
   tokens del panel más parecido.

En `skin.toml` cada valor de 2 a 5 lleva su origen en un comentario.

**Consecuencias.** La tolerancia de ±1 px y ΔE2000 ≤ 3 solo prueba parecido con Windows en lo
del nivel 1. En lo demás prueba parecido con la recreación, y los informes de las Fases 4 a 7
lo van a indicar. Si aparece una captura real, reemplaza el valor.

De los dos proyectos se toman medidas y colores. No se copian código, íconos ni imágenes:
incluyen íconos de Microsoft, que la sección 13 excluye.
