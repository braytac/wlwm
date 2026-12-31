# 0048. Papelera e íconos del sistema

**Contexto.** Lo que se enviaba a la papelera solo se recuperaba desde un gestor de archivos, y no todos muestran
`trash:///` sin servicios extra. Tampoco se podía elegir qué íconos ver.

**Decisión.**

- La Papelera es una ventana propia de `wlwm-control` (`trash`): restaurar, eliminar y vaciar. No depende del gestor
  de archivos. La lógica está en `wlwm-xdg`.
- Eliminar y vaciar preguntan antes, con «No» por defecto. Restaurar no pisa: agrega un número al nombre.
- Íconos del sistema: Papelera (se ve por defecto), Carpeta personal, Equipo y Panel de control. Se eligen en un
  cuadro (`wlwm-control desktop-icons`), al que se llega con clic derecho o desde Pantalla, y se guardan en
  `[desktop]`.
- Esconder todos los íconos deja andando el clic derecho del escritorio, para poder volver a mostrarlos.

**Consecuencias.** La Papelera solo muestra la de `$XDG_DATA_HOME`. Se vuelve a leer cada 2 segundos mientras está
abierta.
