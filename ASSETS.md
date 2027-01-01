# Recursos gráficos

Lo que viene en el repositorio. Ningún archivo proviene de Windows ni de las recreaciones usadas
como referencia.

| Archivo | Contenido | Origen | Licencia |
|---|---|---|---|
| `crates/wlwm-ui/assets/wallpaper.svg` | fondo que trae wlwm, y el de Windows 10 | dibujado para wlwm | GPL-3.0-or-later |
| `wallpapers/*.svg` | fondos por defecto de Windows XP, 7 y 11: una pradera, una luz azul y una flor. No van en los paquetes: se descargan ([ADR 0039](docs/adr/0039-fondos-por-apariencia.md)) | dibujados para wlwm | GPL-3.0-or-later |
| `crates/wlwm-desktop/assets/folder.svg` | ícono de carpeta, si no hay tema de íconos | dibujado para wlwm | GPL-3.0-or-later |
| `crates/wlwm-desktop/assets/file.svg` | ícono de archivo, si no hay tema de íconos | dibujado para wlwm | GPL-3.0-or-later |
| `crates/wlwm-desktop/assets/app.svg` | ícono de aplicación, si no hay tema de íconos | dibujado para wlwm | GPL-3.0-or-later |
| `crates/wlwm-lock/assets/*.svg` | símbolos de la pantalla de bloqueo | dibujados para wlwm | GPL-3.0-or-later |
| `crates/wlwm-shell/assets/*.svg` | símbolos de la barra y los menús, salvo `windows_11.svg`; `start.svg`, el cubo del botón inicio, es propio | dibujados para wlwm | GPL-3.0-or-later |
| `crates/wlwm-shell/assets/windows_11.svg` | logotipo del botón inicio en la skin de Windows 11 ([ADR 0034](docs/adr/0034-logotipo-del-tema.md)) | `src/status/32/start-here.svg` de [Win11-icon-theme](https://github.com/braytac/Win11-icon-theme), de yeyushengfan258, sin cambios | GPL-3.0 |
| `crates/wlwm-control/icons/*.svg` | ícono del panel de control y de sus vistas | dibujados para wlwm | GPL-3.0-or-later |
| `icons/wlwm-win10/**/*.svg` | íconos que le faltan a `Windows-10-Icons`: archivo sin tipo, Markdown, documento, código, base de datos, certificado, libro, biblioteca y carpeta de recientes | dibujados para wlwm | GPL-3.0-or-later |
| `themes/wlwm-dark/**` | tema GTK de una línea que nombra al Adwaita oscuro incluido en GTK ([ADR 0041](docs/adr/0041-oscuro-sin-preferencia.md)) | escrito para wlwm | GPL-3.0-or-later |
| `crates/wlwm-shell/tests/images/*.png`, `crates/wlwm-control/tests/images/*.png` | capturas de wlwm sin textos ni íconos, para las pruebas | generadas por las pruebas | GPL-3.0-or-later |

Los botones de las ventanas, y el marco y los controles del panel de control, se dibujan por código. Los temas de íconos y GTK y las tipografías se
toman del sistema: no se incluyen ni se redistribuyen
([ADR 0003](docs/adr/0003-temas-externos.md)).

## Lo que baja `wlwm-themes`

No viene en el repositorio ni en los paquetes. Las direcciones están en
[`tools/wlwm-themes`](tools/wlwm-themes), y los motivos en los ADR [0026](docs/adr/0026-descarga-de-temas.md),
[0036](docs/adr/0036-iconos-de-cada-apariencia.md) y [0051](docs/adr/0051-descargas-sin-git.md). Los íconos:

| Tema | Origen | Licencia que declara |
|---|---|---|
| `Windows-10-Icons` | [kali-undercover](https://gitlab.com/kalilinux/packages/kali-undercover), de los íconos de B00merang | GPL-3.0 o posterior, según Kali |
| `Win11`, `Win11-dark` | [Win11-icon-theme](https://github.com/yeyushengfan258/Win11-icon-theme) | GPL-3.0 |
| `Windows-7` | [B00merang-Artwork/Windows-7](https://github.com/B00merang-Artwork/Windows-7) | ninguna |
| `Windows-XP` | [B00merang-Artwork/Windows-XP](https://github.com/B00merang-Artwork/Windows-XP) | GPL-2.0 |
