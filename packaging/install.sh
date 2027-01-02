#!/bin/sh
# Copia lo ya compilado a una carpeta con la forma del sistema. Lo usan todos los paquetes.
#
#   packaging/install.sh DESTINO debian|arch [BINARIOS]
#
# El segundo elige las reglas de PAM; las de Arch sirven también en Fedora.
set -eu

[ $# -ge 2 ] || {
    echo "uso: $0 DESTINO debian|arch [BINARIOS]" >&2
    exit 2
}
dest="$1"
pam="$2"
cd "$(dirname "$0")/.."
bin="${3:-target/release}"

file() { install -Dm644 "$1" "$dest/$2"; }

for name in wlwm wlwm-session wlwm-shell wlwm-desktop wlwm-control wlwm-lock wlwm-screenshot wlwmctl; do
    install -Dm755 "$bin/$name" "$dest/usr/bin/$name"
done
install -Dm755 tools/wlwm-themes "$dest/usr/bin/wlwm-themes"
# Los ejecuta pkexec como root: la regla de polkit los nombra por esta ruta.
for name in refresh-packages change-packages change-units; do
    install -Dm755 "tools/$name" "$dest/usr/lib/wlwm/$name"
done
file data/polkit-1/io.github.braytac.wlwm.policy usr/share/polkit-1/actions/io.github.braytac.wlwm.policy

file "data/pam.d/wlwm-lock.$pam" etc/pam.d/wlwm-lock
file data/xdg-desktop-portal-wlr/wlwm etc/xdg/xdg-desktop-portal-wlr/wlwm
file data/xdg-desktop-portal/wlwm-portals.conf usr/share/xdg-desktop-portal/wlwm-portals.conf
file data/wayland-sessions/wlwm.desktop usr/share/wayland-sessions/wlwm.desktop
file data/applications/wlwm-control.desktop usr/share/applications/wlwm-control.desktop
file data/autostart/wlwm-copyq.desktop etc/xdg/autostart/wlwm-copyq.desktop
file data/systemd/user/wlwm-session.target usr/lib/systemd/user/wlwm-session.target
file docs/config.example.toml usr/share/doc/wlwm/config.example.toml
file data/wallpapers.toml usr/share/doc/wlwm/wallpapers.toml
file docs/skins.md usr/share/doc/wlwm/skins.md
file ASSETS.md usr/share/doc/wlwm/ASSETS.md

for skin in skins/*/; do
    name="$(basename "$skin")"
    file "$skin/skin.toml" "usr/share/wlwm/skins/$name/skin.toml"
done
# Con sus enlaces: muchos tipos de archivo comparten dibujo.
mkdir -p "$dest/usr/share/icons"
cp -a icons/wlwm-win10 "$dest/usr/share/icons/"
chmod -R u=rwX,go=rX "$dest/usr/share/icons/wlwm-win10"
(cd themes && find wlwm-dark -type f) | while read -r path; do file "themes/$path" "usr/share/themes/$path"; done
