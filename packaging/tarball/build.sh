#!/bin/sh
# Arma el .tar.zst para cualquier distribución con glibc a partir de un .deb: son los mismos programas.
#
#   packaging/tarball/build.sh PAQUETE.deb [SALIDA]
set -eu

root="$(cd "$(dirname "$0")/../.." && pwd)"
deb="$(realpath "$1")"
out="$(realpath -m "${2:-$root/target}")"
version="$(dpkg-deb -f "$deb" Version)"
case "$(dpkg-deb -f "$deb" Architecture)" in
amd64) arch=x86_64 ;;
arm64) arch=aarch64 ;;
*) echo "arquitectura desconocida" >&2 && exit 1 ;;
esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
name="wlwm-$version-$arch"
tree="$work/$name"
mkdir "$tree"
dpkg-deb -x "$deb" "$tree"
# Lo propio de Debian: las reglas de PAM y el aviso de licencia, que apunta a un archivo suyo.
install -m644 "$root/data/pam.d/wlwm-lock.arch" "$tree/etc/pam.d/wlwm-lock"
rm "$tree/usr/share/doc/wlwm/copyright"
install -m644 "$root/LICENSE" "$tree/usr/share/doc/wlwm/LICENSE"
install -m755 "$root/packaging/tarball/install.sh" "$tree/install.sh"
(cd "$tree" && find usr etc ! -type d | sed 's|^|/|' | sort) >"$tree/files"

mkdir -p "$out"
tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner -c "$name" | zstd -q -19 -T0 -f -o "$out/$name.tar.zst"
