# 0037. Mover y redimensionar con Alt

**Estado:** aceptado (2026-12-28)

**Contexto.** Una ventana solo se movía desde su título y se redimensionaba desde sus bordes. En los programas que dibujan
su propio marco, depende de lo que ofrezca cada uno.

**Decisión.**
- Alt y arrastrar con el botón izquierdo mueve la ventana desde cualquier punto. Se acopla y se suelta de su acople
  igual que desde el título.
- Alt y arrastrar con el derecho la redimensiona desde la esquina más cercana al puntero.
- La ventana pasa al frente y el programa no recibe el clic. Alt se puede soltar durante el arrastre.
- Una maximizada se mueve, pero no se redimensiona. Una en pantalla completa ninguna de las dos: el clic es del
  programa.
- Con otro modificador además de Alt, el clic también es del programa.

**Alternativas.** Super en vez de Alt no choca con los programas, pero lo pedido fue Alt. Redimensionar un solo borde
según la zona de la ventana es más preciso y más difícil de anticipar.

**Consecuencias.** Los programas que usan Alt+clic, como algunos de dibujo, no lo reciben salvo en pantalla completa.
Si wlwm corre dentro de otro escritorio que usa el mismo gesto, lo toma ese escritorio.
