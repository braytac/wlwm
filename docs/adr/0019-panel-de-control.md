# 0019. Panel de control

**Estado:** aceptado (2026-12-28)

**Contexto.** El panel tiene que verse siempre como Windows XP, aunque la skin sea otra, y cambiar la
configuración de wlwm y del sistema sin quedar residente.

**Decisión.**
- Es un programa aparte, `wlwm-control`, con controles propios sobre `wlwm-ui`. Los colores y medidas
  de XP van en su código: no son una skin, porque no cambian. El título y los bordes los dibuja el
  compositor, con la apariencia elegida (desde la [0057](0057-agregar-programas.md)).
- `wlwm-control display` abre un applet directo. Así llegan los accesos del menú inicio, la barra y el
  escritorio, por las acciones de su `.desktop`.
- Lo de wlwm se cambia **escribiendo `config.toml`**, que todos ya vigilan. No hay un segundo camino
  por IPC: el archivo y el panel nunca se contradicen. Se escriben solo las claves que cambiaron,
  con `toml_edit`, y se conservan los comentarios y el orden. Un archivo con errores no se pisa.
- Los servicios del sistema se hablan por D-Bus y los permisos los decide polkit. El panel no corre
  como root ni pide la contraseña de administrador.
- `wlwm-system` reúne esos servicios (red, sonido, batería, Bluetooth, brillo, hora, cuentas), que antes
  eran de la barra.
- Al cerrarse la última ventana, el proceso espera a que terminen los cambios pedidos y sale. Si
  polkit está preguntando, sigue hasta la respuesta, y un rechazo se muestra.
- Los nombres de redes, programas y usuarios son texto y nunca comandos.

**Consecuencias.**
- XP no tiene modo oscuro, así que el panel tampoco.
- Los íconos salen del pack de la skin, como en los demás programas, así que no son los de XP.
- Los íconos visibles de la barra los conoce solo la barra: el compositor le pasa el pedido.
- Falta la imagen de usuario en el menú inicio; hoy la usan la pantalla de ingreso y otros
  programas.
