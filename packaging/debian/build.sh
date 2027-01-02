#!/bin/sh
# Arma el paquete para Debian, Ubuntu y derivadas con lo que esté compilado.
#
#   cargo build --release --workspace
#   packaging/debian/build.sh [SALIDA] [BINARIOS]
#
# El paquete pide las versiones de las bibliotecas de este sistema: sirve en esta distribución y en
# las posteriores, no en las anteriores.
set -eu

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(realpath -m "${1:-$root/target}")"
bin="$(realpath "${2:-$root/target/release}")"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")"
arch="$(dpkg --print-architecture)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Con esta forma dpkg-shlibdeps sabe de qué paquete son los programas.
tree="$work/debian/wlwm"
"$root/packaging/install.sh" "$tree" debian "$bin"

install -Dm644 /dev/stdin "$tree/usr/share/doc/wlwm/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: wlwm
Source: https://github.com/braytac/wlwm

Files: *
Copyright: The wlwm authors
License: GPL-3+
 On Debian systems the full text is in /usr/share/common-licenses/GPL-3.
 The origin and license of each resource is in ASSETS.md, next to this file.
EOF

# Las bibliotecas que enlazan los programas, con el paquete y la versión que las trae.
mkdir -p "$tree/DEBIAN"
printf 'Source: wlwm\n\nPackage: wlwm\nArchitecture: any\n' >"$work/debian/control"
libraries="$(cd "$work" && dpkg-shlibdeps -O "$tree"/usr/bin/wlwm "$tree"/usr/bin/wlwm-[!t]* \
    "$tree/usr/bin/wlwmctl" | sed -n 's/^shlibs:Depends=//p')"
[ -n "$libraries" ]

# EGL, OpenGL ES y la de teclado de X11 se cargan al ejecutar, así que no aparecen entre las enlazadas.
cat >"$tree/DEBIAN/control" <<EOF
Package: wlwm
Version: $version
Architecture: $arch
Maintainer: braytac <braytac@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$tree" | cut -f1)
Depends: $libraries, adwaita-icon-theme, ca-certificates, copyq, curl, dbus-bin | dbus, dconf-gsettings-backend, fonts-inter, gnome-icon-theme | adwaita-icon-theme-legacy, gnome-themes-extra, gsettings-desktop-schemas, gvfs, gvfs-backends, libegl1, libgles2, libglib2.0-bin, libpam-runtime, libxkbcommon-x11-0, lxtask, mate-polkit | lxqt-policykit, pkexec, qt6-gtk-platformtheme, qt6-wayland, unzip
Recommends: dbus-user-session, desktop-file-utils, foot, fuse3, libgl1-mesa-dri, libxcb-cursor0, network-manager, pipewire-pulse | pulseaudio, qt5-gtk-platformtheme, qtwayland5, upower, xdg-desktop-portal-gtk, xdg-desktop-portal-wlr, xdg-user-dirs, xwayland
Suggests: accountsservice, bluez, greetd, pcmanfm, sassc
Section: x11
Priority: optional
Homepage: https://github.com/braytac/wlwm
Description: lightweight Wayland desktop that looks like Windows 10 and 11
 wlwm is a Wayland compositor with its own taskbar, start menu, desktop,
 notifications, screen locker, screenshot tool and control panel. Choose
 "wlwm" on the login screen to start it. It does not change the desktops
 that are already installed.
EOF
(cd "$tree" && find etc -type f | sed 's|^|/|' >DEBIAN/conffiles)
(cd "$tree" && find usr -type f -exec md5sum {} + >DEBIAN/md5sums)

mkdir -p "$out"
dpkg-deb --root-owner-group -Zxz --build "$tree" "$out/wlwm_${version}_$arch.deb"
