#!/bin/sh
# Arma el paquete para Fedora y derivadas con lo que esté compilado. Necesita rpm-build.
#
#   cargo build --release --workspace
#   packaging/fedora/build.sh [SALIDA] [BINARIOS]
#
# Como el de Debian, sirve en esta versión de la distribución y en las posteriores.
set -eu

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$(realpath -m "${1:-$root/target}")"
bin="$(realpath "${2:-$root/target/release}")"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$out"
rpmbuild -bb "$root/packaging/fedora/wlwm.spec" \
    --define "_topdir $work" \
    --define "_rpmdir $out" \
    --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
    --define "wlwm_root $root" \
    --define "wlwm_bin $bin" \
    --define "wlwm_version $version"
