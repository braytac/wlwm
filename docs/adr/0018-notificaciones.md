# 0018. Notificaciones y avisos

**Estado:** aceptado (2026-12-27)

**Contexto.** `org.freedesktop.Notifications` deja a cada escritorio cuánto se muestra un aviso y qué
se guarda.

**Decisión.**
- La barra es el servidor. Se ven hasta tres avisos a la vez, durante 5 s o lo que pida el
  programa, hasta 25 s. Los críticos quedan hasta que se los cierra.
- «No molestar» no los pierde: van directo al historial. Los críticos se muestran igual.
- El historial vive en memoria y tiene un tope. No se guarda en disco, porque puede traer datos
  privados.
- Del texto se toman las letras, sin formato ni enlaces.
- Los avisos de wlwm (configuración inválida, programa que no se pudo abrir) usan el mismo lugar.
- Un aviso con el panel abierto se ubica arriba del panel, para no taparlo.

**Consecuencias.** Al cerrar la sesión se pierde el historial. Si ya hay otro servidor de
notificaciones en el bus, manda ese.
