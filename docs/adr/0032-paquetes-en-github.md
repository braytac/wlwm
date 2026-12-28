# 0032. Paquetes armados por GitHub

**Estado:** aceptado (2026-12-28)

**Decisión.**
- `.github/workflows/packages.yml` compila y arma los paquetes; una etiqueta `vX.Y.Z` los publica.
- Cada paquete se compila en un contenedor de la versión más vieja con soporte: Ubuntu 24.04 y Fedora 44.
- x86_64 y ARM64, cada uno en una máquina de su arquitectura, sin compilación cruzada.
- El `.rpm` sigue al `.deb` ([ADR 0027](0027-paquetes.md)): `rpmbuild` empaqueta lo ya compilado.
- Antes de publicar, cada paquete se instala, arranca con `--help` y se quita en Ubuntu, Debian y Fedora.
- Las acciones van fijadas por commit.

**Consecuencias.** Lo comprobado es el paquete, no la sesión gráfica: las máquinas de GitHub no tienen
pantalla. Al terminar el soporte de una distribución hay que cambiar su imagen.
