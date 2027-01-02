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
elif command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    package="$(ls "$folder"/wlwm_*_"$(dpkg --print-architecture)".deb)"
    apt-get -qq update
    apt-get -qq install --no-install-recommends "$package" >/dev/null
    files="$(dpkg -L wlwm)"
    remove() { apt-get -qq purge wlwm >/dev/null; }
elif command -v pacman >/dev/null; then
    # La receta de AUR, con el .tar.zst de la carpeta en vez de bajarlo de la release.
    pacman -Syu --noconfirm --needed base-devel >/dev/null
    useradd -m builder
    echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder
    build=/home/builder/wlwm-bin
    tar -C /home/builder -xf "$(ls "$folder"/wlwm-bin-*.src.tar.gz)"
    cp "$folder"/wlwm-*.tar.zst "$build/"
    chown -R builder "$build"
    (cd "$build" && sudo -u builder makepkg -si --noconfirm)
    files="$(pacman -Qlq wlwm-bin)"
    remove() { pacman -Rns --noconfirm wlwm-bin; }
else
    if command -v zypper >/dev/null; then
        zypper -q -n install --no-recommends tar zstd pam dbus-1-daemon \
            libgbm1 libinput10 libseat1 libudev1 libxkbcommon0 >/dev/null
    else
        xbps-install -Syu xbps >/dev/null
        xbps-install -Sy tar zstd pam dbus eudev-libudev libgbm libinput libseat libxkbcommon >/dev/null
    fi
    mkdir /tmp/wlwm
    zstd -dc "$folder"/wlwm-*-"$(uname -m)".tar.zst | tar -C /tmp/wlwm --strip-components=1 -xf -
    /tmp/wlwm/install.sh
    # Repetirlo es actualizar.
    /tmp/wlwm/install.sh >/dev/null
    rm -r /tmp/wlwm
    files="$(cat /usr/share/wlwm/installed-files)"
    remove() { /usr/share/wlwm/install.sh remove; }
fi

for name in wlwm wlwm-session wlwm-shell wlwm-desktop wlwm-control wlwm-lock wlwm-screenshot wlwmctl; do
    "$name" --help >/dev/null
    echo "arranca: $name"
done

# Con las dependencias del paquete no puede faltar nada de lo que se avisa en el primer inicio.
if command -v dnf >/dev/null || command -v apt-get >/dev/null || command -v pacman >/dev/null; then
    missing="$(wlwm-shell --check)"
    [ -z "$missing" ] || {
        echo "faltan con el paquete instalado: $missing" >&2
        exit 1
    }
fi

for name in refresh-packages change-packages change-units; do
    # Sin un pedido válido no hacen nada.
    code=0
    "/usr/lib/wlwm/$name" --help >/dev/null 2>&1 || code=$?
    [ "$code" = 2 ] || {
        echo "no anda $name: $code" >&2
        exit 1
    }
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
