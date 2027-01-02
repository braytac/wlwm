# 0058. No apagar la pantalla durante un video

**Estado:** aceptado (2027-01-02)

**Contexto.** Con «apagar monitor» a los 15 minutos, la pantalla se apagaba viendo una película. El
compositor solo contaba `idle-inhibit`, que usa mpv en Wayland. SMPlayer corre por Xwayland y VLC 3 piden
que no se apague por D-Bus, con `org.freedesktop.ScreenSaver`, que nadie ofrecía.

**Decisión.** La barra, que ya cuenta el tiempo sin uso, ofrece ese servicio. Mientras haya un pedido no
espera nada: ni protector, ni pantallas apagadas, ni suspensión. El pedido termina con `UnInhibit` o al irse
el programa del bus. Anidado no se ofrece.

**Consecuencias.** Un mpv suelto por X11 sigue sin cubrirse: solo le avisa al servidor X. Otros programas que
usen `ext-idle-notify` no se enteran de estos pedidos.
