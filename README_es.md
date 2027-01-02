# wlwm

[English](README.md) | **Español**

Entorno de escritorio Wayland liviano, en Rust, con apariencia similar a Windows 10, 11, 7 o XP.

**Estado: las nueve fases terminadas.** Es un escritorio completo: gestor de ventanas, barra de tareas, menú
inicio, paneles, notificaciones, bloqueo, capturas y panel de control. Tiene el aspecto de Windows 10, 11, 7
o XP, y el panel de control, siempre el de Windows XP, con las ventanas de la apariencia elegida. Se elige en la pantalla de ingreso o se prueba dentro de
una ventana. Lo que falta está en la [hoja de ruta](ROADMAP.md).

## Capturas

Hacé clic en una captura para verla en tamaño completo.

| Windows 10 | Windows 11 |
|---|---|
| [![wlwm con la apariencia de Windows 10](docs/screenshots/windows-10.jpg)](docs/screenshots/windows-10.jpg?raw=true) | [![wlwm con la apariencia de Windows 11](docs/screenshots/windows-11.jpg)](docs/screenshots/windows-11.jpg?raw=true) |
| **Windows 7** | **Windows XP** |
| [![wlwm con la apariencia de Windows 7](docs/screenshots/windows-7.jpg)](docs/screenshots/windows-7.jpg?raw=true) | [![wlwm con la apariencia de Windows XP](docs/screenshots/windows-xp.jpg)](docs/screenshots/windows-xp.jpg?raw=true) |

## Instalarlo

Cada [release](https://github.com/braytac/wlwm/releases) trae paquetes para x86_64 y ARM64. No toca los escritorios
que ya tengas.

| Distribución | Archivo | Instalar | Quitar |
|---|---|---|---|
| Debian 13, Ubuntu 24.04 y posteriores | `.deb` | `sudo apt install ./wlwm_*.deb` | `sudo apt purge wlwm` |
| Fedora 44 y posteriores | `.rpm` | `sudo dnf install ./wlwm-*.rpm` | `sudo dnf remove wlwm` |
| Arch | `wlwm-bin-*.src.tar.gz` (receta de AUR) | descomprimirlo y ejecutar `makepkg -si` adentro | `sudo pacman -Rns wlwm-bin` |
| otras con glibc 2.39 o posterior | `.tar.zst` | descomprimirlo y ejecutar `sudo ./install.sh` adentro | `sudo /usr/share/wlwm/install.sh remove` |

Bajá solo el archivo de tu arquitectura. En Debian y Ubuntu, GDebi también instala el `.deb` con sus dependencias;
`dpkg -i` no las descarga. Si falta alguna biblioteca, `install.sh` dice cuál.

### Compilarlo

Hace falta Rust 1.91 o posterior.

**Debian, Ubuntu y derivadas**

```sh
sudo apt install pkg-config libxkbcommon-dev libegl-dev libgbm-dev libinput-dev libseat-dev libudev-dev libpam0g-dev
cargo build --release --workspace
packaging/debian/build.sh
sudo apt install ./target/wlwm_*.deb      # para quitarlo: sudo apt purge wlwm
```

**Fedora y derivadas**

```sh
sudo dnf install cargo gcc rpm-build libglvnd-devel libinput-devel libseat-devel libxkbcommon-devel mesa-libgbm-devel pam-devel systemd-devel
cargo build --release --workspace
packaging/fedora/build.sh
sudo dnf install ./target/wlwm-*.rpm # para quitarlo: sudo dnf remove wlwm
```

**Arch y derivadas**

```sh
cd packaging/arch && makepkg -si          # para quitarlo: sudo pacman -Rns wlwm
```

Después, en la pantalla de ingreso elegí la sesión «wlwm». Con greetd, el comando es `wlwm-session`. Anda con
systemd, y sin él con elogind o seatd. Los mensajes quedan en `~/.local/state/wlwm/session.log`.

**Primer inicio de sesión.** wlwm arranca como Windows 10 en modo oscuro. En segundo plano descarga a tu carpeta
personal, desde sus proyectos, los íconos, el tema de ventanas, el cursor, la letra y el fondo de Windows 10, y después
los íconos y fondos de las otras apariencias. Lo hecho queda anotado en `[setup]` en `config.toml`; poné una línea en 0
para descargarlo de nuevo. Si falta instalar algo, un cuadro lo nombra.

**Temas.** El tema de ventanas de Windows 11 no se baja solo: ejecutá `wlwm-themes win11`, que necesita `sassc`.

**Fondos.** Cada apariencia tiene su fondo por defecto, que se descarga con `curl` la primera vez que hace falta. Para
usar otros, copiá [`wallpapers.toml`](data/wallpapers.toml) a `~/.config/wlwm/` y cambiá las direcciones; se aplica al
guardar. El fondo que elijas en Panel de control → Pantalla gana sobre esos.

Volumen, red, batería y Bluetooth necesitan PulseAudio o `pipewire-pulse`, NetworkManager, UPower y BlueZ.
El indicador de lo que no esté no aparece. Cambiar la hora o la cuenta usa timedate1 y AccountsService.

Lo que copiás queda en CopyQ, al lado del reloj. Para que no arranque, desactivalo en los programas de inicio del
Panel de control.

Compartir la pantalla usa `xdg-desktop-portal-wlr`. Los métodos de entrada, como fcitx5 o IBus, andan en los
campos de los programas, todavía no en los de wlwm.

## En una ventana

Si ejecutás `wlwm-session` desde una terminal dentro de otro escritorio, X11 o Wayland, wlwm se abre en una ventana.
Cerrarla lo termina. Apagar, reiniciar y suspender desde esa ventana actúan sobre el equipo real. Con el `.tar.zst`,
en X11 hace falta además `libxkbcommon-x11`, que `install.sh` no detecta.

## Programas de X11

Los programas que solo hablan X11, como VirtualBox, necesitan Xwayland. Sin él no abren, y algunos se caen sin
avisar. Los paquetes lo recomiendan sin exigirlo; si no quedó instalado:

| Distribución | Instalar |
|---|---|
| Debian, Ubuntu | `sudo apt install xwayland` |
| Fedora | `sudo dnf install xorg-x11-server-Xwayland` |
| Arch | `sudo pacman -S xorg-xwayland` |

Después volvé a iniciar sesión: wlwm lo busca al arrancar y define `DISPLAY` solo. Sin Xwayland todo lo demás anda
igual. Las ventanas X11 tienen el marco de wlwm, se acoplan y se maximizan como las otras, y comparten el
portapapeles.

- En monitores con escala se ven agrandadas y algo borrosas.
- No se puede arrastrar y soltar entre un programa X11 y uno de Wayland.
- Si Xwayland se cae, se pierden sus programas y vuelve recién en la próxima sesión.

Disponible desde la 0.2.1.

## Probarlo sin instalar

Dentro de tu escritorio. Si tu sesión es X11, instalá también `libxkbcommon-x11-0`.

```sh
cargo build --release --workspace
PATH="$PWD/target/release:$PWD/tools:$PATH" XDG_DATA_DIRS="$PWD/data:$PWD:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}" wlwm-session
```

El bloqueo necesita las reglas de PAM, que instala el paquete.

## Uso

- Arrastrar el título mueve la ventana; al borde o a una esquina de la pantalla, la acopla.
- Doble clic en el título maximiza; clic derecho abre el menú de sistema, que también la deja siempre encima.
- En la barra, clic abre, enfoca o minimiza; clic central abre otra ventana; la rueda recorre las de
  un grupo; arrastrar cambia el orden y clic derecho ancla.
- Los íconos de otros programas empiezan en la flecha junto al reloj; arrastralos a la barra para dejarlos
  a la vista.
- Detenerse sobre «maximizar» muestra los diseños de acople, con la skin de Windows 11.
- Los íconos del escritorio se arrastran y recuerdan su lugar; «Ordenar por nombre» los vuelve a acomodar. Si no
  entran, la rueda muestra el resto. Clic derecho o F2, Supr y Ctrl+C, Ctrl+X y Ctrl+V cambian el nombre, envían a la
  papelera, copian, cortan y pegan.
- Los programas de Craft (PhotoCraft y los demás) bajados como AppImage en `~/Applications`, por ArtCraft Launcher o
  a mano, abren sus archivos con doble clic, sin root. Si ya hay un programa instalado para un tipo, sigue siendo él.
- El primer inicio baja además ArtCraft Launcher como AppImage en `~/Applications`. Queda anclado en el menú inicio,
  igual que WordCraft, GridCraft y PhotoCraft cuando se instalan, con los íconos de Word, Excel y Photoshop de los
  aspectos de Windows. Lo que quites no vuelve a anclarse.
- La Papelera está en el escritorio: soltale archivos encima, abrila para restaurar o eliminar, o vaciala con clic
  derecho. Clic derecho, «Íconos del escritorio…», elige cuáles se ven (Papelera, Carpeta personal, Equipo, Panel de
  control) o los esconde todos. También está en Panel de control, «Pantalla», pestaña «Escritorio».
- Clic derecho sobre un programa del menú inicio, «Enviar al escritorio», crea ahí un acceso directo.
- Clic derecho en el escritorio, «Nuevo acceso directo…», crea uno a un programa instalado, o a un programa, archivo,
  carpeta o dirección que escribas. Los de programas admiten argumentos, carpeta de inicio, ícono y terminal.
- Clic derecho en un acceso directo, «Propiedades», cambia todo eso. Si vaciás el ícono, wlwm elige uno para el destino.
- En el menú inicio, escribir busca. Los mosaicos de Windows 10 se arrastran, cambian de tamaño con clic derecho, y
  un clic sobre el nombre de un grupo lo cambia. El borde redimensiona el menú.
- «Todos los programas» los agrupa por categoría. Para verlos todos juntos: Panel de control, «Barra de tareas y menú
  Inicio», pestaña «Menú de inicio».
- El menú inicio no muestra los programas recién instalados ni los archivos recientes. En esa misma pestaña se activan,
  y «Borrar la lista» olvida los archivos recientes, también en los demás programas.
- Para instalar o actualizar programas: Panel de control, «Agregar o quitar programas», «Agregar o actualizar
  programas». Busca en los repositorios ya configurados de la distribución, con apt, dnf o pacman. La lista se actualiza
  si tiene más de una hora, sin contraseña. En Arch, las actualizaciones van todas juntas.
- Para desinstalar uno o varios: «Quitar programas», en el mismo lugar. Usa el gestor de paquetes que los instaló (apt,
  pacman, dnf, yum o zypper). Flatpak, Snap y AppImage no se quitan desde ahí.
- Las listas se ordenan al hacer clic en el título de una columna. La de «Quitar programas» dice además cuánto ocupa
  cada uno.
- Al agregar o actualizar se muestra antes todo lo que va a cambiar. Al quitar, si otros paquetes dependen de lo elegido,
  se avisa cuántos son y «Detalles» los lista; si no, no se pregunta. La contraseña la pide `mate-polkit`, que los paquetes instalan y
  wlwm abre al iniciar sesión. Se apaga o se cambia por otro en «Inicio automático», pestaña «Contraseña».
- Servicios de systemd: Panel de control, «Rendimiento y mantenimiento», «Servicios», solo si hay `systemctl`. Lista,
  crea, edita, inicia, habilita y enmascara las unidades del sistema y las del usuario. Para cambiar las del sistema,
  «Desbloquear» pide la contraseña una vez, hasta que se cierra la ventana.
- El administrador de tareas es [lxtask](https://github.com/lxde/lxtask). Se cambia por otro con `task_manager` en
  `[programs]`. Si wlwm corre en una ventana o en una máquina virtual, el otro sistema puede quedarse con Ctrl+Alt+Supr:
  usá Ctrl+Shift+Esc.

| Atajo | Acción |
|---|---|
| Super | menú inicio |
| Super+1 a 9 | abrir o alternar un programa de la barra |
| Super+Tab | vista de tareas |
| Super+R | Ejecutar |
| Super+X | menú de administración |
| Ctrl+Alt+Supr, Ctrl+Shift+Esc | administrador de tareas |
| Alt+F4 | cerrar |
| Alt+Espacio | menú de sistema |
| Alt+Tab, Alt+Shift+Tab | cambiar de ventana, con miniaturas |
| Alt+arrastrar con el izquierdo, Alt+arrastrar con el derecho | mover y redimensionar una ventana desde cualquier punto |
| Super+flechas | acoplar, maximizar, restaurar, minimizar |
| Super+Z | diseños de acople, con la skin de Windows 11 |
| Super+Shift+← → | mover a otro monitor |
| Super+D | mostrar el escritorio |
| Super+Ctrl+D, Super+Ctrl+F4 | crear y cerrar un escritorio virtual |
| Super+Ctrl+← → | cambiar de escritorio virtual |
| Super+L | bloquear |
| Impr Pant, Super+Shift+S | capturar la pantalla o una zona |
| Super+E | abrir pcmanfm |
| Super+Espacio | cambiar la distribución de teclado |
| teclas de volumen y brillo | cambiarlos, con un aviso en pantalla |

`wlwmctl` maneja wlwm desde una terminal: `wlwmctl --help`.

El aspecto, los temas de íconos y de GTK, el fondo, la barra, el teclado, el mouse, los monitores (resolución, escala y giro) y la
energía (apagar la pantalla, suspender, botón de encendido y tapa) se cambian en el panel de control, sin cerrar
nada. Todo queda en `~/.config/wlwm/config.toml`, junto con los atajos, que se
editan ahí. El archivo es opcional y se aplica al guardarlo; ver el [ejemplo](docs/config.example.toml).

Los programas GTK y los de Qt cambian de íconos, colores y letra junto con la apariencia, también los que están
abiertos. Para los de Qt, la sesión define `QT_QPA_PLATFORMTHEME=gtk3`; si ya la tenés definida, por ejemplo para usar
`qt6ct`, se respeta y los de Qt siguen lo que diga esa otra herramienta. Los de Qt 5 necesitan su complemento de GTK
(en Debian y Ubuntu, `qt5-gtk-platformtheme`, que el paquete recomienda).
Con los íconos de las apariencias de Windows, `pcmanfm-qt`, Thunar y Dolphin se muestran con el mismo ícono que
`pcmanfm`, y CopyQ va en la bandeja con el ícono de pegar.
Dentro de su ventana, Dolphin dibuja sus propios íconos (Breeze).

La pantalla la dibuja la GPU si hay una; si no, el procesador. Para elegirlo está Pantalla → Aceleración en el
panel de control, `render = "cpu"` en el archivo o `wlwm-session --render cpu`, que sirve si con la GPU no se ve
nada. Es lo único que pide volver a iniciar sesión. `wlwmctl render` muestra quién está dibujando.

## Desarrollo

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

Las pruebas corren sin pantalla y necesitan `dbus-daemon` y `curl`. Las que comparan imágenes
necesitan Inter y Noto Sans (paquetes `fonts-inter` y `fonts-noto-core`), y fallan con DejaVu Sans Condensed instalada:
el ancho de los botones depende de la tipografía. Las de programas X11 necesitan
`Xwayland`, y sin él se saltean.

- [Investigación](docs/research.md)
- [Arquitectura](docs/architecture.md)
- [Referencias visuales](docs/visual-reference.md)
- [Skins](docs/skins.md)
- [Recursos gráficos](ASSETS.md)
- [Decisiones](docs/adr/)

**Publicar una versión.** Con la versión puesta en `Cargo.toml` y en `packaging/arch/PKGBUILD`, crear la etiqueta
`vX.Y.Z` en `main`. GitHub compila, arma los `.deb`, `.rpm` y `.tar.zst` para x86_64 y ARM64 y la receta de AUR,
los prueba y crea la release. Después, la receta se sube a AUR a mano: `PKGBUILD`, `.SRCINFO` y `wlwm.install`.

Licencia GPL-3.0-or-later. Proyecto independiente, sin relación con Microsoft.
