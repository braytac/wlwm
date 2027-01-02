//! Agentes de polkit: el programa que pide la contraseña cuando algo necesita permiso.

use std::path::Path;

use crate::{
    entry::{Entry, Kind},
    launch::is_installed,
};

/// Los que andan en Wayland, con su nombre y dónde los deja cada distribución. Primero el que traen
/// los paquetes de wlwm; después, del más liviano al más pesado.
const KNOWN: [(&str, &[&str]); 6] = [
    (
        "MATE",
        &[
            "/usr/lib/mate-polkit/polkit-mate-authentication-agent-1",
            "/usr/libexec/polkit-mate-authentication-agent-1",
            "/usr/lib/x86_64-linux-gnu/polkit-mate/polkit-mate-authentication-agent-1",
            "/usr/lib/aarch64-linux-gnu/polkit-mate/polkit-mate-authentication-agent-1",
        ],
    ),
    (
        "GNOME",
        &[
            "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1",
            "/usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1",
            "/usr/libexec/polkit-gnome-authentication-agent-1",
        ],
    ),
    (
        "Xfce",
        &["/usr/lib/xfce-polkit/xfce-polkit", "/usr/libexec/xfce-polkit"],
    ),
    ("LXQt", &["lxqt-policykit-agent"]),
    (
        "Hyprland",
        &[
            "/usr/lib/hyprpolkitagent/hyprpolkitagent",
            "/usr/libexec/hyprpolkitagent",
        ],
    ),
    (
        "KDE Plasma",
        &[
            "/usr/lib/polkit-kde-authentication-agent-1",
            "/usr/lib/x86_64-linux-gnu/libexec/polkit-kde-authentication-agent-1",
            "/usr/lib/aarch64-linux-gnu/libexec/polkit-kde-authentication-agent-1",
        ],
    ),
];

/// Los instalados: nombre y programa.
pub fn installed() -> Vec<(&'static str, &'static str)> {
    KNOWN
        .into_iter()
        .filter_map(|(name, places)| {
            let program = places.iter().find(|program| is_installed(program))?;
            Some((name, *program))
        })
        .collect()
}

/// El que hay que abrir: el elegido en la configuración o el primero instalado.
pub fn command(chosen: &[String]) -> Option<Vec<String>> {
    if !chosen.is_empty() {
        return Some(chosen.to_vec());
    }
    let first = installed().into_iter().next()?;
    Some(vec![first.1.to_owned()])
}

/// Si una entrada de inicio automático abre un agente de polkit. Algunos paquetes la traen, como
/// `mate-polkit`: la sesión no la abre, porque el agente lo abre según la configuración de wlwm.
pub fn is_agent(entry: &Entry) -> bool {
    let Kind::Application { exec, .. } = &entry.kind else {
        return false;
    };
    let name = |program: &str| Path::new(program).file_name().map(ToOwned::to_owned);
    let Some(run) = exec.program().and_then(name) else {
        return false;
    };
    let mut known = KNOWN.into_iter().flat_map(|(_, places)| places);
    known.any(|program| name(program).as_ref() == Some(&run))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::Locale;

    #[test]
    fn the_autostart_entry_of_an_agent_is_recognized() {
        let entry = |exec: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName=a\nExec={exec}\n");
            Entry::parse(Path::new("/a.desktop"), &text, &Locale::new("es")).unwrap()
        };
        assert!(is_agent(&entry(
            "/usr/libexec/polkit-mate-authentication-agent-1"
        )));
        assert!(is_agent(&entry("lxqt-policykit-agent")));
        assert!(!is_agent(&entry("nm-applet")));
    }
}
