# wlwm

Entorno de escritorio Wayland liviano, en Rust, con apariencia similar a Windows 10 y 11.

**Estado: Fase 3, base visual.** Tiene gestor de ventanas, skins, fondo e íconos de escritorio.
Corre como sesión gráfica desde una terminal virtual, o dentro de una ventana de tu sesión actual.
Todavía no trae barra de tareas ni menú inicio. Lo que falta está en la
[hoja de ruta](ROADMAP.md).

## Probarlo

Hace falta Rust 1.91 o posterior y estas bibliotecas (nombres de Debian y Ubuntu):

```sh
sudo apt install pkg-config libxkbcommon-dev libegl-dev libgbm-dev libinput-dev libseat-dev libudev-dev
```

**Dentro de tu escritorio.** Si tu sesión es X11, instalá también `libxkbcommon-x11-0`.

```sh
cargo build --release --workspace --features wlwm-compositor/dev-winit
target/release/wlwm -- target/release/wlwm-desktop
```

**Como sesión.** Desde una terminal virtual (Ctrl+Alt+F3), con systemd-logind o seatd:

```sh
cargo build --release --workspace
target/release/wlwm -- target/release/wlwm-desktop
```

Ctrl+Alt+F1 a F12 cambia de terminal y Ctrl+Alt+Retroceso cierra wlwm.

Lo que sigue a `--` es el programa que wlwm abre al arrancar. El escritorio muestra los archivos de
tu carpeta Escritorio: doble clic abre las carpetas en pcmanfm y los archivos en su programa. Para
tener una terminal a mano, agregá un atajo a la configuración; el [ejemplo](docs/config.example.toml)
trae uno con `foot`.

Si pcmanfm ya está abierto en tu sesión, desde esa terminal usá
`GDK_BACKEND=wayland dbus-run-session pcmanfm`, para que no abra la ventana allá.

## Uso

- Arrastrar el título mueve la ventana; al borde o a una esquina de la pantalla, la acopla.
- Doble clic en el título maximiza; clic derecho abre el menú de sistema.

| Atajo | Acción |
|---|---|
| Alt+F4 | cerrar |
| Alt+Espacio | menú de sistema |
| Alt+Tab, Alt+Shift+Tab | cambiar de ventana |
| Super+flechas | acoplar, maximizar, restaurar, minimizar |
| Super+Shift+← → | mover a otro monitor |
| Super+D | mostrar el escritorio |
| Super+Ctrl+D, Super+Ctrl+F4 | crear y cerrar un escritorio virtual |
| Super+Ctrl+← → | cambiar de escritorio virtual |
| Super+E | abrir pcmanfm |

La skin, el fondo, los atajos, el teclado, el mouse y los monitores se configuran en
`~/.config/wlwm/config.toml`. El archivo es opcional y se aplica al guardarlo; ver el [ejemplo](docs/config.example.toml).

## Desarrollo

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

Las pruebas corren sin pantalla. `dev-winit` arrastra crates de X11, por eso viene desactivado.

- [Investigación](docs/research.md)
- [Arquitectura](docs/architecture.md)
- [Referencias visuales](docs/visual-reference.md)
- [Skins](docs/skins.md)
- [Recursos gráficos](ASSETS.md)
- [Decisiones](docs/adr/)

Licencia GPL-3.0-or-later. Proyecto independiente, sin relación con Microsoft.
