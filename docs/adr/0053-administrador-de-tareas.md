# 0053. Administrador de tareas

**Estado:** aceptado (2027-01-01)

**Contexto.** Faltaba ver y terminar procesos. Tiene que ser liviano, con pocas dependencias, y estar en Debian, Arch y
Fedora.

**Decisión.**
- Se usa `lxtask`: solo depende de GTK 3, pesa menos de medio megabyte y anda en Wayland sin Xwayland. Los de Xfce,
  LXQt y GNOME traen X11, Qt 6 o GTK 4. Los paquetes dependen de él.
- Lo abren Ctrl+Alt+Supr, Ctrl+Shift+Esc, el menú de Super+X y el clic derecho en la barra. Con la pantalla bloqueada,
  no. `task_manager`, en `[programs]`, lo cambia por otro.
- `lxtask` abre otra ventana cada vez. Por eso la barra busca primero una suya, en cualquier escritorio virtual, y la
  trae al frente.

**Consecuencias.** Un `task_manager` que corre en una terminal abre siempre otra ventana: la que se ve es de la terminal.
Con wlwm en una ventana o una máquina virtual, el otro sistema puede quedarse con Ctrl+Alt+Supr.
