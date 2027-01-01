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
# Con esta variable el cargador de glibc lista las bibliotecas y no ejecuta el programa: es lo que hace
# ldd, que no está en todas las distribuciones. wlwm-themes es un script.
problems="$(for program in "$here"/usr/bin/*; do
    [ "${program##*/}" != wlwm-themes ] || continue
    if output="$(LD_TRACE_LOADED_OBJECTS=1 "$program" 2>&1)"; then
        echo "$output" | grep 'not found' || true
    else
        echo "$output"
    fi
done | sed 's/^[[:space:]]*//' | sort -u)"
[ -z "$problems" ] || {
    echo "$problems" >&2
    fail "wlwm cannot run here. Install the missing libraries, or download the file for $(uname -m)." \
        "wlwm no puede arrancar acá. Instalá las bibliotecas que faltan, o bajá el archivo para $(uname -m)."
}
login=
for name in system-auth common-auth; do
    for folder in /etc/pam.d /usr/lib/pam.d /usr/etc/pam.d; do
        [ -n "$login" ] || [ ! -e "$folder/$name" ] || login=$name
    done
done
[ -n "$login" ] || fail "No PAM rules found (system-auth or common-auth): the screen could not be unlocked." \
    "No hay reglas de PAM (system-auth ni common-auth): no se podría desbloquear la pantalla."

files="$(cat "$here/files")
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
while IFS= read -r path; do
    path="${path#/}"
    # La configuración que ya está puede tener cambios.
    case "$path" in etc/*) [ ! -e "/$path" ] || continue ;; esac
    mkdir -p "/$(dirname "$path")"
    # Borrar antes permite actualizar con wlwm abierto.
    rm -f "/$path"
    cp -P "$here/$path" "/$path"
    [ -L "/$path" ] || case "$path" in
    usr/bin/* | usr/lib/wlwm/*) chmod 755 "/$path" ;;
    etc/pam.d/*) sed "s/system-auth/$login/" "$here/$path" >"/$path" && chmod 644 "/$path" ;;
    *) chmod 644 "/$path" ;;
    esac
done <"$here/files"
cp "$here/install.sh" /usr/share/wlwm/install.sh
chmod 755 /usr/share/wlwm/install.sh
echo "$files" >"$list"

say 'Done. Choose "wlwm" on the login screen. With greetd, the command is wlwm-session.' \
    'Listo. Elegí «wlwm» en la pantalla de ingreso. Con greetd, el comando es wlwm-session.'
say "To remove it: sudo /usr/share/wlwm/install.sh remove" "Para quitarlo: sudo /usr/share/wlwm/install.sh remove"
