# 0015. El panel de diseños de acople es del compositor

**Estado:** aceptado (2026-12-27)

**Contexto.** El panel sale de un botón que dibuja el compositor y termina acomodando una ventana.

**Decisión.** Lo dibuja y atiende el compositor, como el menú de sistema. Aparece si la skin tiene
`window.snap_layouts`, a los 500 ms sobre «maximizar» o con Super+Z. Los diseños de tres columnas
solo se ofrecen con 1920 px útiles o más, como hace Windows.

**Consecuencias.** No hace falta un protocolo más. Los programas que dibujan su propia barra de título
solo tienen el atajo, porque el compositor no sabe dónde está su botón.
