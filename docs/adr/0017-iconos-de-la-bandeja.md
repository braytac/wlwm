# 0017. Íconos de otros programas en la barra

**Estado:** aceptado (2026-12-27)

**Contexto.** Hay dos formas de poner un ícono junto al reloj: XEmbed, de X11, y StatusNotifierItem,
por D-Bus.

**Decisión.**
- **Solo StatusNotifierItem**, con menús `com.canonical.dbusmenu`. XEmbed necesita X11, que wlwm no
  tiene.
- **Un ícono nuevo empieza en el panel de ocultos**, como en Windows. Arrastrarlo lo pasa a la barra
  y se recuerda por el identificador que da el programa.
- **Si pide atención, pasa a la barra** mientras dure el pedido.
- **Un programa que se va del bus pierde su ícono y sus menús en el acto.**

**Consecuencias.** Los programas que solo usan XEmbed no muestran ícono. Los de GTK y Qt usan
StatusNotifierItem si encuentran el servicio, que lo da la barra.
