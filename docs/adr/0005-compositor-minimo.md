# 0005. Alcance y atajos del compositor mínimo

**Estado:** aceptado (2026-12-27)

**Contexto.** La Fase 1 pide un compositor anidado que abra una terminal y pcmanfm.

**Decisión.**
- **Marco provisorio.** El compositor dibuja una barra de título sin texto, con botón de cerrar,
  usando las medidas ya tomadas de Windows 10. La Fase 2 la reemplaza por la que define la skin.
- **Quién lleva marco.** Las ventanas que negocian `xdg-decoration` o
  `org_kde_kwin_server_decoration`, salvo que pidan dibujar el suyo. Las que no negocian nada se
  decoran solas.
- **Sin capacidades falsas.** `xdg_toplevel.wm_capabilities` no anuncia maximizar, minimizar ni
  pantalla completa hasta que existan.
- **`dev-winit` activado por defecto** mientras sea el único backend. Cuando exista el de
  hardware real, pasa a ser opcional.
- **Sin seguimiento de daño en el backend anidado.** smithay no deja leer la edad del búfer
  mientras presta el renderizador. Se repinta la ventana completa, pero solo cuando algo cambia.
- **smithay sin control de desborde en desarrollo.** Suma posiciones que manda el cliente sin
  controlarlas; con el control activo, un menú en una posición absurda tiraba el compositor.
  En release Rust no lo controla, así que ambos perfiles se comportan igual.

**Consecuencias.** El dibujo con daño parcial se comprueba recién con el backend de la Fase 2.
