# 0006. Comportamiento del gestor de ventanas

**Estado:** aceptado (2026-12-27)

**Decisión.**
- **Marco.** Los colores y medidas salen de la skin desde la Fase 3 ([ADR 0008](0008-skins.md)). El marco de una ventana acoplada conserva el borde; el de
  una maximizada solo deja el título.
- **Menú de sistema sin «Mover» ni «Tamaño».** No se muestran porque no existen todavía.
- **Alt+Tab sin selector.** Recorre las ventanas de la última usada a la primera, y el orden
  cambia recién al soltar Alt.
- **Los diálogos siguen a su ventana madre** al minimizar, restaurar y pasar al frente.
- **Arrastrar hasta el borde que comparten dos monitores acopla.** Para pasar de largo alcanza con
  seguir moviendo el puntero.
- **Redimensionar una ventana acoplada la suelta** en el lugar donde está.
- **Activación.** Una aplicación solo puede traer otra ventana al frente con un permiso
  (`xdg-activation`) originado en una acción reciente del usuario.
- **Ctrl+Alt+Retroceso cierra la sesión** hasta que exista el menú de encendido.

**Consecuencias.** Cambiar una medida o un color del marco es editar un `skin.toml`.
