# 0045. Historial del portapapeles con CopyQ

**Estado:** aceptado (2026-12-30)

**Contexto.** Falta un historial del portapapeles que se use desde el área de notificación.

**Decisión.**
- Se usa CopyQ, que está en Debian, Ubuntu, Fedora y Arch y tiene su ícono. `cliphist` y `clipman` son más
  chicos, pero no lo tienen.
- Los paquetes lo exigen, con el complemento de Wayland de Qt 6.
- Arranca por inicio automático, solo en wlwm (`OnlyShowIn=wlwm`): no cambia otros escritorios, y se
  desactiva desde el Panel de control.
- En el primer inicio su ícono queda a la vista y no en el panel de ocultos.

**Consecuencias.** En un sistema sin Qt, instalar wlwm instala también Qt. Si otro escritorio abierto ya tiene
CopyQ andando, el de una sesión en ventana no arranca.
