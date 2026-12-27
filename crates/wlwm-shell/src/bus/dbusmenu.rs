//! Menús de otros programas, con `com.canonical.dbusmenu`.

use std::collections::HashMap;

use tracing::warn;
use wlwm_ui::image::{Fit, decode};
use zbus::{Connection, OwnedVariant, Variant};

use super::{bytes, call, fields, flag, list, number, short, text, tray::Icon, unwrap};

const INTERFACE: &str = "com.canonical.dbusmenu";
/// Más niveles o elementos no son un menú que alguien pueda usar.
const MAX_DEPTH: usize = 8;
const MAX_ENTRIES: usize = 500;
/// Lado de un ícono que viene como PNG. Alcanza para una escala de 3.
const ICON: u32 = 48;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    /// Es solo una línea.
    pub separator: bool,
    pub mark: Mark,
    pub icon: Icon,
    /// Elementos del submenú, si abre uno.
    pub submenu: Option<Vec<Entry>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    None,
    Check,
    Radio,
}

/// Lee el menú entero. `id` es el elemento que se está por mostrar; cero, la raíz.
pub async fn read(connection: &Connection, (service, path): (&str, &str), id: i32) -> Vec<Entry> {
    let place = (service, path, INTERFACE);
    // Varios programas arman el menú recién cuando se avisa. Otros no conocen el aviso.
    let _: zbus::Result<bool> = call(connection, place, "AboutToShow", &(id,)).await;
    type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);
    let nothing: [&str; 0] = [];
    let answer: zbus::Result<(u32, Layout)> =
        call(connection, place, "GetLayout", &(0, -1, &nothing[..])).await;
    match answer {
        Ok((_, (_, _, children))) => {
            let children: Vec<&Variant> = children.iter().map(|child| &**child).collect();
            entries(&children, 0, &mut 0)
        }
        Err(error) => {
            warn!(%error, service, "no se pudo leer su menú");
            Vec::new()
        }
    }
}

pub async fn event(connection: &Connection, (service, path): (&str, &str), id: i32, event: &str, time: u32) {
    let body = (id, event, Variant::from(0_i32), time);
    let done: zbus::Result<()> = call(connection, (service, path, INTERFACE), "Event", &body).await;
    if let Err(error) = done {
        warn!(%error, service, event, "no aceptó un pedido de su menú");
    }
}

fn entries(children: &[&Variant], depth: usize, count: &mut usize) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for child in children {
        *count += 1;
        if *count > MAX_ENTRIES || depth >= MAX_DEPTH {
            break;
        }
        entries.extend(entry(child, depth, count));
    }
    // Una línea al principio, al final o repetida no separa nada.
    let mut tidy: Vec<Entry> = Vec::new();
    for entry in entries {
        if !entry.separator || tidy.last().is_some_and(|last| !last.separator) {
            tidy.push(entry);
        }
    }
    if tidy.last().is_some_and(|last| last.separator) {
        tidy.pop();
    }
    tidy
}

/// `None` si está oculto o no se entiende.
fn entry(value: &Variant, depth: usize, count: &mut usize) -> Option<Entry> {
    let [id, properties, children] = fields(value) else {
        return None;
    };
    let mut values: HashMap<&str, &Variant> = HashMap::new();
    if let Variant::Dict(properties) = unwrap(properties) {
        for (name, value) in properties.iter() {
            if let Variant::Str(name) = name {
                values.insert(name.as_str(), unwrap(value));
            }
        }
    }
    let read = |name: &str| values.get(name).and_then(|value| text(value));
    // Lo que falta vale lo que dice la norma.
    let set = |name: &str| values.get(name).is_none_or(|value| flag(value));
    if !set("visible") {
        return None;
    }
    let on = values.get("toggle-state").and_then(|state| number(state)) == Some(1);
    let mark = match read("toggle-type").as_deref() {
        Some("checkmark") if on => Mark::Check,
        Some("radio") if on => Mark::Radio,
        _ => Mark::None,
    };
    let data = values.get("icon-data").and_then(|data| bytes(data, 1 << 20));
    let icon = match (data, read("icon-name").filter(|name| !name.is_empty())) {
        (Some(data), _) => decode(&data, ICON, ICON, Fit::Contain).map_or(Icon::None, Icon::Pixels),
        (None, Some(name)) => Icon::Name { name, folder: None },
        (None, None) => Icon::None,
    };
    let submenu = (read("children-display").as_deref() == Some("submenu")).then(|| {
        let children: Vec<&Variant> = list(children).iter().collect();
        entries(&children, depth + 1, count)
    });
    Some(Entry {
        id: i32::try_from(number(id)?).ok()?,
        label: short(&without_mnemonic(&read("label").unwrap_or_default()), 200),
        enabled: set("enabled"),
        separator: read("type").as_deref() == Some("separator"),
        mark,
        icon,
        submenu,
    })
}

/// `_` marca la letra del atajo; `__` es un guion bajo de verdad.
fn without_mnemonic(label: &str) -> String {
    let mut clean = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '_' {
            clean.push(c);
        } else if chars.next_if_eq(&'_').is_some() {
            clean.push('_');
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use zbus::Structure;

    use super::*;

    fn node(
        id: i32,
        items: Vec<(&'static str, Variant<'static>)>,
        children: Vec<Variant<'static>>,
    ) -> Variant<'static> {
        let properties: HashMap<&str, Variant> = items.into_iter().collect();
        Variant::from(Structure::from((id, properties, children)))
    }

    #[test]
    fn menus_with_everything() {
        let label = |text: &'static str| ("label", Variant::from(text));
        let line = || node(9, vec![("type", "separator".into())], vec![]);
        let children = [
            line(),
            node(1, vec![label("_Abrir __todo")], vec![]),
            line(),
            line(),
            node(2, vec![label("Oculto"), ("visible", false.into())], vec![]),
            node(
                3,
                vec![
                    label("Silencio"),
                    ("enabled", false.into()),
                    ("toggle-type", "checkmark".into()),
                    ("toggle-state", 1_i32.into()),
                ],
                vec![],
            ),
            node(
                4,
                vec![label("Más"), ("children-display", "submenu".into())],
                vec![node(
                    5,
                    vec![label("Adentro"), ("icon-name", "foot".into())],
                    vec![],
                )],
            ),
            Variant::from("basura"),
            line(),
        ];
        let found = entries(&children.iter().collect::<Vec<_>>(), 0, &mut 0);
        let names: Vec<_> = found
            .iter()
            .map(|entry| (entry.id, entry.label.as_str()))
            .collect();
        assert_eq!(names, [(1, "Abrir _todo"), (9, ""), (3, "Silencio"), (4, "Más")]);
        assert_eq!((found[2].enabled, found[2].mark), (false, Mark::Check));
        let inside = found[3].submenu.as_ref().unwrap();
        assert_eq!(inside[0].label, "Adentro");
        assert!(matches!(&inside[0].icon, Icon::Name { name, .. } if name == "foot"));
    }

    #[test]
    fn an_endless_menu_is_cut() {
        let mut menu = node(0, vec![], vec![]);
        for id in 0..50 {
            menu = node(id, vec![("children-display", "submenu".into())], vec![menu]);
        }
        let mut found = entries(&[&menu], 0, &mut 0);
        let mut depth = 0;
        while let Some(entry) = found.pop() {
            depth += 1;
            found = entry.submenu.unwrap_or_default();
        }
        assert_eq!(depth, MAX_DEPTH);
        let many: Vec<Variant> = (0..2000).map(|id| node(id, vec![], vec![])).collect();
        assert_eq!(
            entries(&many.iter().collect::<Vec<_>>(), 0, &mut 0).len(),
            MAX_ENTRIES
        );
    }
}
