# 0014. Esquinas y sombras en la GPU

**Estado:** aceptado (2026-12-27)

**Contexto.** Windows 11 redondea ventanas y paneles y les da sombra. Dibujar cada sombra como imagen
gastaría memoria según el tamaño de cada ventana y habría que rehacerla al redimensionar.

**Decisión.** Dos sombreadores cortos: uno dibuja un rectángulo con relleno, borde y sombra a partir
de sus medidas, y otro recorta las esquinas de la ventana. Una ventana acoplada, maximizada o de
Windows 10 no pasa por el segundo. La sombra es una curva aproximada y no un desenfoque real.

Los paneles de wlwm se reconocen por el nombre de su superficie (`wlwm-menu`, `wlwm-panel`,
`wlwm-tip`); los de otros programas no reciben sombra.

**Consecuencias.** Una sombra no ocupa memoria. Si el controlador no compila los sombreadores quedan
esquinas rectas, sin sombras y sin el panel de diseños de acople, y se avisa en el registro. Una ventana
redondeada no puede ir directo a un plano de la pantalla.
