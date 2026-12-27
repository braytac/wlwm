# Fase 0: investigación

Fecha: 2026-12-27. Todo lo marcado **[ejecutado]** se compiló o corrió en un contenedor
Ubuntu 24.04 sin GPU. Nada se probó en hardware real.

## 1. winlook-xfce

Revisión analizada: `b0d7c79`. Es un solo script Bash (`winlook-xfce.sh`, 1726 líneas): no
incluye temas, los descarga de otros proyectos.

| | Windows 10 | Windows 11 |
|---|---|---|
| Tema GTK oscuro | `Windows-10-Dark` (B00merang) | `Fluent-Dark` (vinceliuice, `--tweaks solid`) |
| Tema GTK claro | `Windows-10` (B00merang) | `Fluent-Light` (ídem) |
| Íconos oscuro / claro | `Windows-10-Icons` (paquete kali-undercover) | `Win11-dark` / `Win11` (yeyushengfan258, `-t default`) |
| Cursor oscuro / claro | `Windows-10-Icons` | `Fluent-dark-cursors` / `Fluent-cursors` |
| Fuente | Selawik 9 (respaldo: Noto Sans 9) | ídem |
| Tamaño de cursor | 24 | 24 |

En modo claro el script agrega un tema derivado `<íconos>-Winlook`, que solo oscurece los
íconos de red de la bandeja. wlwm dibuja sus propios indicadores, así que no lo necesita.

Respuestas a lo que pedía la sección 9:

- **Hay variante para Windows 11**, clara y oscura. No hace falta repetir la de Windows 10.
- **Los cuatro temas traen `gtk-3.0`.** No hay que sustituir ninguno.
- **winlook-xfce no usa pcmanfm, usa Thunar.** No existe un "pcmanfm de winlook" contra el
  cual comparar. Se toma como igualdad usar los mismos temas, íconos, cursor y fuente.
- El `gtk.css` que escribe solo afecta a `xfce4-panel`. No se copia.
- No fija versiones de los temas (clona la última). wlwm sí las va a fijar:

| Proyecto | Commit | Licencia declarada |
|---|---|---|
| B00merang-Project/Windows-10-Dark | `10e4bd54b8ca` | GPL-3.0 |
| B00merang-Project/Windows-10 | `3a4116603b66` | GPL-3.0 |
| kali-undercover (GitLab) | `9dbe4a8ba818` | GPL-3.0+ |
| vinceliuice/Fluent-gtk-theme | `781a4b267faf` | GPL-3.0 |
| yeyushengfan258/Win11-icon-theme | `a5b460a407da` | GPL-3.0 |
| vinceliuice/Fluent-icon-theme (cursores) | `c8a244f571ef` | GPL-3.0 |
| microsoft/selawik 1.01 | SHA-256 `3f62c51e05e3…` (coincide) | OFL-1.1 |

**Riesgo de origen.** `Windows-10-Icons` se describe a sí mismo como "the icon pack included
in the Windows 10 Transformation Pack". Declara GPL, pero sus íconos podrían derivar de
Windows, lo que choca con la sección 13. Se resuelve en
[ADR 0003](adr/0003-temas-externos.md): wlwm no los redistribuye.

### pcmanfm GTK3 en Wayland **[ejecutado]**

pcmanfm 1.3.2 de Ubuntu (enlazado a GTK 3.24), en Weston sin pantalla:

- Abre y se ve correctamente con las cuatro combinaciones de tema.
- **GSettings gana siempre.** Con `settings.ini` en oscuro y GSettings en claro, abre claro.
  Con `settings.ini` solo, sin claves de GSettings, abre en Adwaita: ignora el archivo. Hay
  que escribir las dos vías, y `cursor-theme` y `cursor-size`, que winlook no pone en GSettings.
- **Ignora `xdg-decoration`.** En un compositor que lo anuncia (anvil) no lo usa y dibuja su
  propia barra. `libgdk` contiene `org_kde_kwin_server_decoration` y no `zxdg_decoration`.
  Falta comprobar con wlwm que ese protocolo quite la barra doble (Fase 1).
- **`pcmanfm --desktop` se cae** (violación de segmento) en Wayland. Se confirma que
  `wlwm-desktop` debe dibujar el escritorio.
- Falta el ícono `new-win` en ambos temas de íconos: el primer botón de la barra sale como
  advertencia. Hay que aportar uno propio en un tema derivado.
- El binario depende de `libX11.so.6` aunque corra nativo en Wayland. Es dependencia de
  pcmanfm, no de wlwm.

## 2. Crates

Versiones publicadas en crates.io al 2026-12-27. docs.rs está bloqueado en mi red, así que
leí el código fuente de cada paquete.

| Crate | Versión | Rust mínimo | Nota |
|---|---|---|---|
| smithay | git `907cdaa` | 1.88 | [ADR 0001](adr/0001-smithay-desde-git.md); en crates.io hay 0.7.1 |
| calloop | 0.14.5 | 1.86 | |
| smithay-client-toolkit | 0.21.1 | 1.86 | trae layer-shell, session-lock y foreign-toplevel-list |
| wayland-protocols-wlr | 0.3.12 | 1.71 | bindings de los protocolos wlr que faltan en smithay |
| tiny-skia | 0.12.0 | — | |
| cosmic-text | 0.19.0 | 1.89 | |
| resvg | 0.51.0 | 1.89 | |
| png | 0.18.1 | 1.73 | |
| zbus | 6.9.0 | 1.89 | publicada el 26/12; si da problemas, bajar a la anterior |
| serde | 1.0.230 | 1.71 | |
| toml | 1.2.3 | 1.85 | |
| notify | 9.0.1 | 1.91 | define el Rust mínimo del proyecto |
| thiserror / anyhow | 2.0.24 / 1.0.105 | 1.77 / 1.68 | |
| tracing / tracing-subscriber | 0.1.45 / 0.3.24 | 1.71 | |

**[ejecutado]** Un paquete de prueba con todos ellos resuelve y pasa `cargo check` con Rust
1.100.1, tanto con smithay 0.7.1 como con la revisión de git. **Rust mínimo: 1.91.** Los
paquetes de Debian deberán compilarse con una toolchain que lo cumpla.

Licencias: todas permisivas (MIT, Apache-2.0, BSD-3, CC0), compatibles con GPL-3.0-or-later.
niri es GPL-3.0-or-later y smithay/anvil son MIT, ambas compatibles.

Duplicados aceptados: `cosmic-text` y `resvg` traen versiones distintas de `fontdb`,
`skrifa` y `harfrust`. Aumenta el binario; se mide en la Fase 9.

**X11.** El backend `winit` de smithay arrastra `x11-dl` y `x11rb`. **[ejecutado]** Sin
`backend_winit` no queda ningún crate de X11. Por eso será una característica de Cargo
(`dev-winit`) ausente en los paquetes finales.

## 3. Protocolos

"Módulo" indica que smithay `907cdaa` lo trae; el compositor igual debe implementar sus
manejadores. Los marcados ✔ se vieron anunciados al ejecutar anvil **[ejecutado]**.

| Protocolo | En smithay | Trabajo en wlwm |
|---|---|---|
| xdg-shell | módulo ✔ | manejadores |
| xdg-decoration | módulo ✔ | manejadores |
| org_kde_kwin_server_decoration | módulo | manejadores |
| wlr-layer-shell | módulo ✔ | manejadores |
| linux-dmabuf, viewporter, fractional-scale, presentation-time | módulo ✔ | manejadores |
| xdg-activation, primary-selection, xdg-output | módulo ✔ | manejadores |
| data-control (wlr ✔ y ext) | módulo | manejadores |
| cursor-shape, relative-pointer, pointer-constraints ✔ | módulo | manejadores |
| text-input v3 + input-method v2 | módulo ✔ | manejadores |
| idle-notify, idle-inhibit, session-lock | módulo | manejadores |
| ext-image-capture-source + ext-image-copy-capture | módulo ✔ (solo git) | salidas y ventanas; sirve para miniaturas |
| ext-foreign-toplevel-list | módulo | manejadores |
| **wlr-foreign-toplevel-management** | **no** | implementar completo |
| **wlr-output-management** | **no** | implementar completo |
| **wlr-screencopy** | **no** | implementar, para `grim` y versiones viejas del portal |
| wlr-output-power-management | no | implementar (apagar pantalla) |
| ext-workspace | no | opcional; escritorios virtuales van por IPC |

Los que faltan ya tienen bindings en `wayland-protocols-wlr` 0.3.12, así que no hace falta
`wayland-scanner`. niri implementa los tres primeros y sirve de referencia.

`xdg-desktop-portal-wlr` 0.9 usa ext-image-copy-capture y wlr-screencopy. Su `UseIn` no
incluye wlwm, por eso hace falta `wlwm-portals.conf`.

## 4. Entorno de pruebas

**[ejecutado]** anvil compiló y corrió anidado con winit dentro de Weston sin pantalla, con
render por software, y mostró pcmanfm. El mismo esquema sirve para probar wlwm y sacar
capturas sin GPU. **No** cubre DRM/KMS, libinput, varios monitores reales ni suspensión.
Esas pruebas necesitan tu equipo o una máquina virtual.

## 5. Versiones de Windows elegidas

- **Windows 10 22H2.**
- **Windows 11 23H2** ([ADR 0002](adr/0002-version-windows-11.md)). Las versiones actuales
  tienen otro menú Inicio, de una sola página, que no es el que describe la sección 7.2.
- **Windows XP Professional**, Luna azul.

Los huecos de capturas se cubren con dos recreaciones web y los tokens de WinUI, con la
precedencia del [ADR 0004](adr/0004-recreaciones-como-referencia.md).

Varias capturas aceptadas son de versiones anteriores de la misma interfaz (1903 a 20H2 y
21H2/22H2). Cada una indica la suya en [visual-reference.md](visual-reference.md).
