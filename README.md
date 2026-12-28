# wlwm

Entorno de escritorio Wayland liviano, en Rust, con apariencia similar a Windows 10 y 11.

**Estado: Fase 7, panel de control.** Tiene gestor de ventanas, escritorio, barra de tareas, menú inicio,
paneles de volumen, red, Bluetooth y calendario, y notificaciones, con el aspecto de Windows 10 o de
Windows 11, y un panel de control con el de Windows XP. Corre como sesión gráfica desde una terminal
virtual, o dentro de una ventana de tu sesión actual. Todavía no trae bloqueo de sesión. Lo que falta está en la [hoja de ruta](ROADMAP.md).

## Probarlo

Hace falta Rust 1.91 o posterior y estas bibliotecas (nombres de Debian y Ubuntu):

```sh
sudo apt install pkg-config libxkbcommon-dev libegl-dev libgbm-dev libinput-dev libseat-dev libudev-dev
```

**Dentro de tu escritorio.** Si tu sesión es X11, instalá también `libxkbcommon-x11-0`.

```sh
cargo build --release --workspace --features wlwm-compositor/dev-winit
target/release/wlwm -- sh -c "target/release/wlwm-desktop & exec target/release/wlwm-shell"
```

**Como sesión.** Desde una terminal virtual (Ctrl+Alt+F3), con systemd-logind o seatd:

```sh
cargo build --release --workspace
target/release/wlwm -- sh -c "target/release/wlwm-desktop & exec target/release/wlwm-shell"
```

Ctrl+Alt+F1 a F12 cambia de terminal y Ctrl+Alt+Retroceso cierra wlwm.

Lo que sigue a `--` es lo que wlwm abre al arrancar: el escritorio y la barra. Si se cierra la
barra, las ventanas siguen abiertas.

Si pcmanfm ya está abierto en tu sesión, desde una terminal de wlwm usá
`GDK_BACKEND=wayland dbus-run-session pcmanfm`, para que no abra la ventana allá.

Volumen, red, batería y Bluetooth necesitan PulseAudio o `pipewire-pulse`, NetworkManager, UPower y
BlueZ. El indicador de lo que no esté no aparece.

**Íconos.** wlwm usa el pack que nombra cada skin, si está instalado. Con `Windows-10-Icons`, agregá los
que le faltan:

```sh
mkdir -p ~/.local/share/icons && cp -r icons/wlwm-win10 ~/.local/share/icons/
```

**Panel de control.** Se abre con `target/release/wlwm-control`. Para que aparezca en el menú inicio y en
los menús de la barra y del escritorio, instalá el programa y su `.desktop`:

```sh
install -Dm755 target/release/wlwm-control ~/.local/bin/wlwm-control
install -Dm644 data/applications/wlwm-control.desktop -t ~/.local/share/applications/
```

`~/.local/bin` tiene que estar en el `PATH` de la sesión. Cambiar la hora o la cuenta usa timedate1 y
AccountsService, y hace falta un agente de polkit para que pregunte la contraseña.

## Uso

- Arrastrar el título mueve la ventana; al borde o a una esquina de la pantalla, la acopla.
- Doble clic en el título maximiza; clic derecho abre el menú de sistema.
- En la barra, clic abre, enfoca o minimiza; clic central abre otra ventana; la rueda recorre las de
  un grupo; arrastrar cambia el orden y clic derecho ancla.
- Los íconos de otros programas empiezan en la flecha junto al reloj; arrastralos a la barra para dejarlos
  a la vista.
- Detenerse sobre «maximizar» muestra los diseños de acople, con la skin de Windows 11.
- En el menú inicio, escribir busca. Los mosaicos de Windows 10 se arrastran, cambian de tamaño con clic derecho, y
  un clic sobre el nombre de un grupo lo cambia. El borde redimensiona el menú.

| Atajo | Acción |
|---|---|
| Super | menú inicio |
| Super+1 a 9 | abrir o alternar un programa de la barra |
| Super+Tab | vista de tareas |
| Super+R | Ejecutar |
| Super+X | menú de administración |
| Alt+F4 | cerrar |
| Alt+Espacio | menú de sistema |
| Alt+Tab, Alt+Shift+Tab | cambiar de ventana, con miniaturas |
| Super+flechas | acoplar, maximizar, restaurar, minimizar |
| Super+Z | diseños de acople, con la skin de Windows 11 |
| Super+Shift+← → | mover a otro monitor |
| Super+D | mostrar el escritorio |
| Super+Ctrl+D, Super+Ctrl+F4 | crear y cerrar un escritorio virtual |
| Super+Ctrl+← → | cambiar de escritorio virtual |
| Super+E | abrir pcmanfm |
| Super+Espacio | cambiar la distribución de teclado |
| teclas de volumen y brillo | cambiarlos, con un aviso en pantalla |

El aspecto, el fondo, la barra, el teclado, el mouse, los monitores y la energía se cambian en el panel de
control, sin cerrar nada. Todo queda en `~/.config/wlwm/config.toml`, junto con los atajos, que se
editan ahí. El archivo es opcional y se aplica al guardarlo; ver el [ejemplo](docs/config.example.toml).

## Desarrollo

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

Las pruebas corren sin pantalla y necesitan `dbus-daemon` (paquete `dbus-daemon`). `dev-winit` arrastra crates de X11, por eso viene desactivado.

- [Investigación](docs/research.md)
- [Arquitectura](docs/architecture.md)
- [Referencias visuales](docs/visual-reference.md)
- [Skins](docs/skins.md)
- [Recursos gráficos](ASSETS.md)
- [Decisiones](docs/adr/)

Licencia GPL-3.0-or-later. Proyecto independiente, sin relación con Microsoft.
