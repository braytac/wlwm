# 0035. Ventanas siempre encima y foco de pcmanfm

**Estado:** aceptado (2026-12-28)

**Contexto.** Faltaba poder dejar una ventana encima de las demás. Y pcmanfm, si ya está abierto, suma la carpeta
como pestaña en su ventana y pide el foco sin un permiso válido: no reenvía el que recibió, y desde una
terminal no recibe ninguno. wlwm lo rechazaba y la carpeta nueva quedaba tapada.

**Decisión.**
- El menú de sistema tiene «Siempre encima». En una ventana que ya lo está dice «Quitar siempre encima».
- Vale para la ventana y sus diálogos, y dura hasta que se cierra: no se recuerda entre sesiones.
- Entre varias que están encima, queda adelante la última usada. También tapan a una en pantalla completa, sin
  que por eso aparezca la barra de tareas.
- pcmanfm puede traer su ventana al frente sin permiso. Se lo reconoce por su `app_id`. Los demás programas siguen
  necesitando uno ([ADR 0006](0006-gestor-de-ventanas.md)).

**Alternativas.** Abrir siempre pcmanfm con `--new-win` no alcanza a lo que se escribe en una terminal, y suma una
ventana por carpeta. Aceptar el pedido de cualquier programa dejaría que uno le saque el teclado a otro.

**Consecuencias.** Un programa que se haga pasar por pcmanfm también podría tomar el foco. Una ventana que está siempre
encima puede tapar a pcmanfm aunque tenga el foco.
