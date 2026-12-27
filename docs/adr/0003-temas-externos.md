# 0003. Los temas GTK e íconos no se redistribuyen

**Estado:** propuesto (2026-12-27)

**Contexto.** La sección 9 exige los temas de winlook-xfce y la 13 prohíbe archivos extraídos
de Windows. `Windows-10-Icons` declara GPL, pero su origen es un paquete de transformación de
Windows y no puedo verificar que sus dibujos sean propios.

**Decisión.** Hacer lo mismo que winlook-xfce: descargar los temas en el equipo del usuario, a
pedido, con revisión fijada y suma verificada. No van en el repositorio ni en los paquetes.
Sin ellos wlwm funciona igual, con Adwaita y los íconos propios.

Lo que le falta a un pack se aporta en un tema derivado, con SVG propios. Para `Windows-10-Icons` es
`icons/wlwm-win10`: nueve dibujos, y enlaces para los demás tipos que los comparten. El resto sale
del pack. A Win11 no le falta ninguno de los tipos revisados.

**Consecuencias.** La primera instalación necesita red. `ASSETS.md` registra origen y licencia.
