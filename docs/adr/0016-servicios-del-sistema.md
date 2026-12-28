# 0016. Un hilo para D-Bus y otro para el sonido

**Estado:** aceptado (2026-12-27)

**Contexto.** La barra consulta red, batería, Bluetooth, brillo, notificaciones e íconos de otros
programas por D-Bus, y no puede esperar respuestas mientras dibuja.

**Decisión.**
- **D-Bus va entero en un hilo**, con el único ejecutor asíncrono del proceso (el de `zbus`). Manda
  cambios de estado por un canal y recibe pedidos por otro.
- **El sonido usa el protocolo de PulseAudio**, con el crate `pulseaudio`, escrito en Rust. PipeWire
  lo atiende con `pipewire-pulse`, así que un solo cliente sirve para los dos. Usa hilos propios,
  porque no es D-Bus.
- **Nada se consulta cada tanto.** Se lee al arrancar y después se esperan los avisos del servicio.
- **Un servicio ausente no es un error.** Su indicador no aparece, y vuelve si el servicio aparece.
- **El brillo se cambia con `SetBrightness` de logind.** wlwm no escribe en `/sys` ni corre como root.

**Consecuencias.** Con PipeWire hace falta `pipewire-pulse`. Las redes empresariales (802.1X) se ven,
pero hay que configurarlas con otro programa.
