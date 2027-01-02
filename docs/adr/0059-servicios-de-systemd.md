# 0059. Servicios de systemd

**Estado:** aceptado (2027-01-02)

**Contexto.** Para ver, crear o cambiar unidades de systemd había que usar la terminal. Lo del sistema exige ser root;
lo del usuario, no.

**Decisión.**
- «Servicios» está en el panel, en «Rendimiento y mantenimiento», solo si existe `systemctl`. Tiene una pestaña para el
  sistema y otra para el usuario.
- Todo pasa por `systemctl`, `systemd-analyze` y `journalctl`, no por D-Bus: hacen lo mismo y no suman dependencias.
  Listar no necesita permisos.
- Un tercer programa corre como root, `change-units`, con su regla de polkit, que siempre pide la contraseña. Recibe las
  órdenes por la entrada estándar, así que «Desbloquear» la pide una sola vez. El permiso termina con «Bloquear» o al
  cerrar la ventana. Solo acepta nombres de unidades y solo escribe en `/etc/systemd/system`.
- El mismo programa, sin root y con `--user`, cambia las del usuario en `~/.config/systemd/user`.
- El editor muestra las opciones habituales de cada tipo y las avanzadas detrás de «Más opciones». Lo que tiene valores
  fijos es un desplegable, y las unidades se eligen de una lista con búsqueda. Lo que el editor no conoce, y los
  comentarios, quedan como estaban.
- Una unidad de un paquete se edita en una copia entera en `/etc`, que la reemplaza, y «Volver a la original» la borra.
  Un archivo parcial (`.d/*.conf`) seguiría las actualizaciones del paquete, pero obligaría a mostrar dos archivos
  mezclados.
- Antes de guardar, `systemd-analyze verify` revisa el archivo. Si se queja se puede guardar igual.
- Se pregunta antes de borrar y antes de detener algo de lo que depende la sesión.
- Un texto cortado, en cualquier lista del panel, se lee entero al posar el puntero. En «Quitar programas», posarlo sobre
  un nombre cuenta qué es.

**Consecuencias.** Una copia en `/etc` no recibe los cambios que traiga el paquete. La lista se actualiza después de
cada cambio y con «Actualizar», no sola. Los montajes y dispositivos que systemd arma por su cuenta se ven, pero no se
editan. Una unidad propia no se puede enmascarar: systemd pondría el enlace donde está su archivo.
