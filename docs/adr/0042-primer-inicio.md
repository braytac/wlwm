# 0042. El primer inicio de sesión descarga la apariencia

**Estado:** aceptado (2026-12-28)

**Contexto.** La apariencia por defecto es Windows 10, pero sus íconos solo se bajaban al aplicarla desde el Panel de
control: la primera sesión se veía mal. Fuera del `.deb`, el `.rpm` y AUR pueden además faltar programas.

**Decisión.**
- Por defecto, Windows 10 en modo oscuro.
- La sección `[setup]` de `config.toml` marca con 1 lo hecho. Con 1 no se vuelve a mirar el disco; con 0 se descarga
  de nuevo y se pisa lo que haya.
- La barra lo hace en un hilo aparte: primero los íconos, el tema de GTK (con cursor y letra) y el fondo de Windows 10,
  y recién después los fondos y los íconos de los otros tres. Si falla, reintenta a los 10 s, 1, 5 y 30 minutos, y
  otra vez en el próximo inicio.
- Con `dependencies_installed = 0` mira qué falta y lo muestra en un cuadro. Cuando no falta nada, anota 1.

**Consecuencias.** Fedora 44 ya no tiene `gnome-themes-extra`: ahí no se pide, y alcanza `wlwm-dark`. La primera sesión baja de GitHub temas de otros proyectos sin preguntar. Reemplaza en esto al
[ADR 0026](0026-descarga-de-temas.md). Quien venía de 0.1 no tiene marcas: se descarga todo una vez y se pisan esos temas
en `~/.local/share`. `dependencies_installed` no vuelve a mirarse aunque después se quite un paquete.
