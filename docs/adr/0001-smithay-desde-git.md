# 0001. smithay fijado a una revisión de git

**Estado:** propuesto (2026-12-27)

**Contexto.** La versión 0.7.1 de crates.io no trae `ext-image-capture-source` ni
`ext-image-copy-capture`. El shell es un proceso aparte y los necesita para las miniaturas en
vivo de la barra y de Alt+Tab.

**Decisión.** Usar la rama principal fijada a `907cdaa774f9d7d62a2767a4de98bd4c6780df12`, la
misma revisión que usa niri hoy. `Cargo.lock` queda en el repositorio.

`backend_winit` va detrás de la característica `dev-winit`, porque arrastra crates de X11.

**Consecuencias.** Actualizar smithay es un cambio deliberado, con su propio commit. Cuando
salga una versión publicada que incluya esos módulos, se vuelve a crates.io.
