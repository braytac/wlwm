#!/bin/sh
# Instala wlwm en un sistema que no usa .deb, .rpm ni AUR, y lo quita.
#
#   sudo ./install.sh           instala o actualiza
#   sudo ./install.sh remove    quita todo lo que instaló, también lo de /etc
#
# Una copia queda en /usr/share/wlwm/install.sh, para quitarlo sin este archivo.
set -eu

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in
es*) say() { echo "$2"; } ;;
*) say() { echo "$1"; } ;;
esac
fail() {
    say "$@" >&2
    exit 1
}

here="$(cd "$(dirname "$0")" && pwd)"
list=/usr/share/wlwm/installed-files

remove() {
    while IFS= read -r path; do
        rm -f "$path"
        folder="$(dirname "$path")"
        while rmdir "$folder" 2>/dev/null; do folder="$(dirname "$folder")"; done
    done
}

[ "$(id -u)" = 0 ] || fail "Run it as root: sudo $0" "Hay que ejecutarlo como root: sudo $0"

case "${1:-install}" in
install) ;;
remove)
    [ -f "$list" ] || fail "wlwm was not installed with this script." "wlwm no se instaló con este script."
    files="$(cat "$list")"
    echo "$files" | remove
    say "wlwm was removed." "wlwm se quitó."
    exit
    ;;
*) fail "usage: $0 [install|remove]" "uso: $0 [install|remove]" ;;
esac

[ -d "$here/usr" ] || fail "Run it from the extracted archive." "Hay que ejecutarlo desde el archivo descomprimido."
[ -f "$list" ] || [ ! -e /usr/bin/wlwm ] ||
    fail "wlwm is already installed by other means. Remove it first." \
        "wlwm ya está instalado de otra forma. Quitalo primero."

# Todo lo que puede fallar se mira antes de copiar.
missing="$(for program in "$here"/usr/bin/*; do ldd "$program" 2>&1 || true; done |
    grep -E 'not found' | sed 's/^[[:space:]]*//' | sort -u)"
[ -z "$missing" ] || {
    echo "$missing" >&2
    fail "Install the packages that provide these libraries and try again." \
        "Instalá los paquetes que traen esas bibliotecas y probá de nuevo."
}
login=
for name in system-auth common-auth; do
    for folder in /etc/pam.d /usr/lib/pam.d /usr/etc/pam.d; do
        [ -n "$login" ] || [ ! -e "$folder/$name" ] || login=$name
    done
done
[ -n "$login" ] || fail "No PAM rules found (system-auth or common-auth): the screen could not be unlocked." \
    "No hay reglas de PAM (system-auth ni common-auth): no se podría desbloquear la pantalla."

files="$(cd "$here" && find usr etc ! -type d | sed 's|^|/|' | sort)
/usr/share/wlwm/install.sh
$list"
# Al actualizar, lo que la versión nueva ya no trae.
if [ -f "$list" ]; then
    old="$(cat "$list")"
    echo "$old" | while IFS= read -r path; do
        echo "$files" | grep -qxF "$path" || echo "$path"
    done | remove
fi

umask 022
(cd "$here" && find usr etc ! -type d) | while IFS= read -r path; do
    # La configuración que ya está puede tener cambios.
    case "$path" in etc/*) [ ! -e "/$path" ] || continue ;; esac
    mkdir -p "/$(dirname "$path")"
    # Borrar antes permite actualizar con wlwm abierto.
    rm -f "/$path"
    cp -P "$here/$path" "/$path"
    [ -L "/$path" ] || case "$path" in
    usr/bin/*) chmod 755 "/$path" ;;
    etc/pam.d/*) sed "s/system-auth/$login/" "$here/$path" >"/$path" && chmod 644 "/$path" ;;
    *) chmod 644 "/$path" ;;
    esac
done
cp "$here/install.sh" /usr/share/wlwm/install.sh
chmod 755 /usr/share/wlwm/install.sh
echo "$files" >"$list"

say 'Done. Choose "wlwm" on the login screen. With greetd, the command is wlwm-session.' \
    'Listo. Elegí «wlwm» en la pantalla de ingreso. Con greetd, el comando es wlwm-session.'
say "To remove it: sudo /usr/share/wlwm/install.sh remove" "Para quitarlo: sudo /usr/share/wlwm/install.sh remove"
