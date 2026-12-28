//! Agente de polkit: el programa que pide la contraseña cuando algo necesita permiso.

use std::ffi::OsString;

use wlwm_xdg::launch::is_installed;

/// Los que andan en Wayland, del más liviano al más pesado, y dónde los deja cada distribución.
const KNOWN: [&str; 15] = [
    "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1",
    "/usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1",
    "/usr/libexec/polkit-gnome-authentication-agent-1",
    "/usr/lib/mate-polkit/polkit-mate-authentication-agent-1",
    "/usr/libexec/polkit-mate-authentication-agent-1",
    "/usr/lib/x86_64-linux-gnu/polkit-mate/polkit-mate-authentication-agent-1",
    "/usr/lib/aarch64-linux-gnu/polkit-mate/polkit-mate-authentication-agent-1",
    "/usr/lib/xfce-polkit/xfce-polkit",
    "/usr/libexec/xfce-polkit",
    "lxqt-policykit-agent",
    "/usr/lib/hyprpolkitagent/hyprpolkitagent",
    "/usr/libexec/hyprpolkitagent",
    "/usr/lib/polkit-kde-authentication-agent-1",
    "/usr/lib/x86_64-linux-gnu/libexec/polkit-kde-authentication-agent-1",
    "/usr/lib/aarch64-linux-gnu/libexec/polkit-kde-authentication-agent-1",
];

/// El elegido en la configuración o el primero instalado.
pub fn command(chosen: &[String]) -> Option<Vec<OsString>> {
    if !chosen.is_empty() {
        return Some(chosen.iter().map(OsString::from).collect());
    }
    KNOWN
        .into_iter()
        .find(|program| is_installed(program))
        .map(|program| vec![program.into()])
}
