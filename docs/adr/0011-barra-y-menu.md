# 0011. Barra y menú inicio

**Estado:** aceptado (2026-12-27)

**Decisión.**
- **Versión de referencia: 20H2.** Los íconos de la lista miden 24 px sin placa y los mosaicos
  oscuros son grises translúcidos, como en las versiones finales de Windows 10. Las capturas 19H1
  dan la misma geometría para el resto.
- **Colores sólidos.** En las capturas la barra y el menú dejan pasar el fondo de pantalla. wlwm usa
  un color fijo, así que el fondo de esos paneles difiere más de ΔE 3 de cualquier captura. El
  desenfoque va en el compositor y queda para la Fase 9.
- **Los atajos los detecta el compositor** y los manda por el socket de wlwm. También avisa de un
  clic fuera de un panel que tiene el teclado: Wayland no se lo informa al panel.
- **Lo anclado va en `~/.local/state/wlwm/shell.toml`**, no en la configuración: lo escribe el
  programa y el usuario no lo edita.
- **El menú inicio conserva su superficie solo mientras está abierto.** Sus íconos se cargan antes,
  para que aparezca completo.
- **`zbus` y `jiff` con versión fija.** `zbus` habla con logind desde un hilo aparte. `jiff` da la
  hora local con la zona del sistema.
- **Cada programa se abre con un permiso de xdg-activation**, para que pueda pasar al frente.
- **El registro queda en español.** Es para diagnóstico y se busca por texto. La ayuda y la interfaz
  siguen el idioma de la sesión.

**Consecuencias.** pcmanfm no reenvía el permiso a su ventana ya abierta; desde el
[ADR 0035](0035-siempre-encima-y-foco.md) pasa al frente igual. Bloquear y el panel de control no aparecen en el menú hasta que
existan.
