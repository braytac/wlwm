# 0012. Miniaturas en vivo por un protocolo propio

**Estado:** aceptado (2026-12-27)

**Contexto.** La barra muestra ventanas en vivo. Con `ext-image-copy-capture` recibiría cada cuadro
de cada ventana, lo achicaría por CPU y lo mandaría de vuelta.

**Decisión.** `wlwm-preview-v1`: la barra dice qué ventana va en qué rectángulo de su panel, y el
compositor la dibuja ahí con la textura que ya tiene. La barra nunca ve el contenido.

**Consecuencias.** Las miniaturas no copian memoria y siguen a la ventana sin pedidos extra. Alt+Tab
y la vista de tareas usan el mismo dibujo dentro del compositor. La barra de wlwm muestra miniaturas
solo sobre wlwm; en otro compositor queda el nombre de la ventana. Una barra ajena puede usar el
protocolo.
