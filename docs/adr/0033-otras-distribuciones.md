# 0033. Paquetes para otras distribuciones

**Estado:** aceptado (2026-12-28)

**Contexto.** Faltaban Arch y las distribuciones que no usan `.deb` ni `.rpm`. AppImage y Flatpak no
sirven para una sesión: tiene que instalar su entrada de la pantalla de ingreso, reglas de PAM y servicios.

**Decisión.**
- `.tar.zst` con el árbol de archivos y un `install.sh` que instala, actualiza y quita. Se arma con el
  `.deb` de cada arquitectura: son los mismos programas, sin compilar otra vez.
- `install.sh` revisa antes de copiar que estén las bibliotecas y las reglas de PAM del sistema. No
  pisa la configuración que ya está en `/etc`, y anota lo que instaló para poder quitarlo. No usa `ldd` ni `find`: Void y openSUSE no los traen siempre.
- AUR: `wlwm-bin`, que instala ese `.tar.zst`. Se genera en cada release, con las dependencias de
  `packaging/arch/PKGBUILD`, como paquete fuente (`.src.tar.gz`, con `PKGBUILD`, `.SRCINFO` y `wlwm.install`).
- Con el nombre de una release, el workflow le agrega estos dos sin tocar lo que ya tenía.

**Consecuencias.** Pide glibc 2.39 o posterior: no sirve en Alpine (musl) ni en NixOS. Subir la receta a
aur.archlinux.org es manual: necesita la cuenta del mantenedor. Arch no publica su imagen para ARM64, así
que ahí la receta no se prueba.
