# 0026. Descarga de los temas

**Estado:** aceptado (2026-12-28); las revisiones exactas las reemplaza el [ADR 0051](0051-descargas-sin-git.md)

**Contexto.** Los temas de Windows no se redistribuyen ([ADR 0003](0003-temas-externos.md)) y
winlook-xfce los baja sin fijar la versión.

**Decisión.** `wlwm-themes win10|win11|all` los baja a `~/.local/share` del usuario, cada uno en una
revisión exacta de git, y Selawik con su suma SHA-256. No pisa lo que ya está. Nadie lo ejecuta solo, salvo para los íconos ([ADR 0036](0036-iconos-de-cada-apariencia.md)).

Sin ellos, los íconos salen de Adwaita y del tema clásico de GNOME, en ese orden.

**Consecuencias.** Actualizar un tema es cambiar la revisión en el script.
