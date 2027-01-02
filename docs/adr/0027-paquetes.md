# 0027. Paquetes

**Estado:** aceptado (2026-12-28)

**Decisión.**
- `packaging/install.sh` es la única lista de archivos; la usan los dos paquetes.
- Debian: un script con `dpkg-shlibdeps` y `dpkg-deb`, sin `debhelper`. Empaqueta lo ya compilado.
- Arch: un `PKGBUILD` que compila el árbol en el que está.
- Las reglas de PAM cambian según la distribución; el resto es igual.
- Red, sonido, portales y terminal son recomendados, no obligatorios: sin ellos
  el indicador no aparece, y wlwm arranca igual.
- `pkexec`, `mate-polkit` y `gvfs` son obligatorios (2027-01-01): en Arch pacman no instala los opcionales,
  y sin agente no se podía instalar ni quitar programas, ni abrir un disco interno. El agente se apaga o se
  cambia en el Panel de control (`polkit` y `polkit_agent` en `[programs]`), y la sesión lo aplica al momento.
  El `.tar.zst` no instala dependencias: su instalador dice cuáles faltan.
- Lo que hace a la apariencia es obligatorio: Adwaita (GTK e íconos), la letra Inter, GSettings, y `curl` y `unzip`
  para las descargas ([ADR 0051](0051-descargas-sin-git.md)). Sin eso wlwm arranca, pero se ve mal.

**Consecuencias.** El `.deb` pide las bibliotecas de la versión en que se armó: hecho en Ubuntu 24.04,
sirve ahí y en posteriores.
