#!/bin/sh
# Instala el paquete de una carpeta, prueba que los programas arranquen y lo quita.
# Cambia el sistema: es para un contenedor limpio, como root.
#
#   packaging/check.sh CARPETA
set -eu

folder="$(realpath "$1")"
# shellcheck disable=SC1091
. /etc/os-release
echo "== $PRETTY_NAME, $(uname -m)"

if command -v dnf >/dev/null; then
    package="$(ls "$folder"/wlwm-*."$(uname -m)".rpm)"
    # Un nombre mal escrito en los recomendados no da error al instalar.
    for name in $(rpm -qp --recommends "$package"); do
        [ -n "$(dnf -q repoquery --whatprovides "$name")" ] || {
            echo "no existe el paquete recomendado $name" >&2
            exit 1
        }
    done
    dnf -y -q install --setopt=install_weak_deps=False "$package"
    files="$(rpm -ql wlwm)"
    remove() { dnf -y -q remove wlwm; }
else
    export DEBIAN_FRONTEND=noninteractive
    package="$(ls "$folder"/wlwm_*_"$(dpkg --print-architecture)".deb)"
    apt-get -qq update
    apt-get -qq install --no-install-recommends "$package" >/dev/null
    files="$(dpkg -L wlwm)"
    remove() { apt-get -qq purge wlwm >/dev/null; }
fi

for name in wlwm wlwm-session wlwm-shell wlwm-desktop wlwm-control wlwm-lock wlwm-screenshot wlwmctl; do
    "$name" --help >/dev/null
    echo "arranca: $name"
done

remove
left="$(echo "$files" | grep wlwm | while read -r path; do
    if [ -e "$path" ]; then echo "$path"; fi
done)"
[ -z "$left" ] || {
    echo "quedó después de quitarlo: $left" >&2
    exit 1
}
echo "se instala y se quita limpio"
