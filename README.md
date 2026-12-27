# wlwm

Entorno de escritorio Wayland liviano, en Rust, con apariencia similar a Windows 10 y 11.

**Estado: Fase 1, compositor mínimo.** Corre dentro de una ventana de tu sesión actual. Muestra
programas Wayland y permite moverlos, redimensionarlos, enfocarlos y cerrarlos. La barra de
título es provisoria. Lo que falta está en la [hoja de ruta](ROADMAP.md).

## Probarlo

Hace falta Rust 1.91 o posterior y las bibliotecas de desarrollo de `libxkbcommon` y EGL
(en Debian y Ubuntu: `libxkbcommon-dev libegl-dev`). Si tu sesión actual es X11, también
`libxkbcommon-x11-0`.

```sh
cargo run --release -- -- foot
```

`foot` es la terminal; sirve cualquier otra que sea Wayland. Desde esa terminal se abren los
demás programas, por ejemplo `GDK_BACKEND=wayland pcmanfm`. Si pcmanfm ya está abierto en tu
sesión, usá `GDK_BACKEND=wayland dbus-run-session pcmanfm`, para que no abra la ventana allá.

- Arrastrar el título mueve la ventana; los bordes y las esquinas la redimensionan.
- Alt+F4 o el botón de la esquina la cierran.
- Cerrar la ventana de wlwm termina la sesión anidada.

## Desarrollo

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Las pruebas corren sin pantalla. El backend anidado (`dev-winit`) arrastra crates de X11 y viene
activado; `--no-default-features` lo quita.

- [Investigación](docs/research.md)
- [Arquitectura](docs/architecture.md)
- [Referencias visuales](docs/visual-reference.md)
- [Decisiones](docs/adr/)

Licencia GPL-3.0-or-later. Proyecto independiente, sin relación con Microsoft.
