//! Búsqueda de aplicaciones.

use std::collections::BTreeMap;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use wlwm_xdg::apps::Apps;

/// Puntaje de una coincidencia con letras salteadas. El uso suma menos que lo que le falta para
/// llegar a la siguiente.
const SCATTERED: u32 = 20;

/// Texto sin tildes ni mayúsculas.
pub fn plain(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Qué tan bien coincide `text` con lo buscado; más es mejor. Los dos ya pasaron por [`plain`].
fn score(text: &str, query: &str) -> Option<u32> {
    if text == query {
        return Some(100);
    }
    if text.starts_with(query) {
        return Some(90);
    }
    let words = || {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
    };
    if words().any(|word| word.starts_with(query)) {
        return Some(75);
    }
    // Iniciales: «ed» encuentra «Editor de documentos».
    let initials: String = words().filter_map(|word| word.chars().next()).collect();
    if query.chars().count() > 1 && initials.starts_with(query) {
        return Some(60);
    }
    if text.contains(query) {
        return Some(50);
    }
    // Las mismas letras en orden, con otras en el medio.
    let mut letters = text.chars();
    let scattered = query.chars().all(|wanted| letters.any(|letter| letter == wanted));
    (query.chars().count() > 2 && scattered).then_some(SCATTERED)
}

/// IDs de las aplicaciones que coinciden, de la mejor a la peor. `usage` cuenta las veces que se
/// abrió cada una.
pub fn search(query: &str, apps: &Apps, usage: &BTreeMap<String, u32>, desktops: &[&str]) -> Vec<String> {
    let query = plain(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, String, &str)> = apps
        .iter()
        .filter(|(_, entry)| entry.shown_in(desktops))
        .filter_map(|(id, entry)| {
            let name = plain(&entry.name);
            let by_name = score(&name, &query);
            // En los demás textos, solo palabras que empiecen igual.
            let others = entry.generic_name.iter().chain(&entry.keywords);
            let by_other = others
                .filter_map(|text| score(&plain(text), &query))
                .filter(|score| *score >= 75)
                .max()
                .map(|score| score - 35);
            let best = by_name.max(by_other)?;
            let used = usage.get(id).copied().unwrap_or(0);
            // El uso desempata entre coincidencias parecidas, sin tapar a una mucho mejor.
            Some((best + (used + 1).ilog2().min(6) * 2, name, id))
        })
        .collect();
    // Las letras salteadas sirven para un error de tipeo: con algo mejor, solo molestan.
    if found.iter().any(|(score, ..)| *score >= 40) {
        found.retain(|(score, ..)| *score >= 40);
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, id)| id.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::apps;

    #[test]
    fn best_match_first() {
        let apps = apps(&[
            (
                "calc.desktop",
                "Name=Calculadora\nExec=calc\nKeywords=suma;cuentas;",
            ),
            ("cal.desktop", "Name=Calendario\nExec=cal"),
            (
                "img.desktop",
                "Name=Edición de imágenes\nExec=img\nGenericName=Retoque",
            ),
            ("oculta.desktop", "Name=Calco\nExec=x\nNoDisplay=true"),
            ("kde.desktop", "Name=Calor\nExec=x\nOnlyShowIn=KDE;"),
        ]);
        let mut usage = BTreeMap::new();
        let find = |query: &str, usage: &BTreeMap<_, _>| search(query, &apps, usage, &["wlwm"]);
        assert_eq!(find("CAL", &usage), ["calc.desktop", "cal.desktop"]);
        assert_eq!(find("calen", &usage), ["cal.desktop"]);
        assert_eq!(find("cuentas", &usage), ["calc.desktop"]);
        assert_eq!(find("edicion", &usage), ["img.desktop"]);
        assert_eq!(find("imág", &usage), ["img.desktop"]);
        assert_eq!(find("edi", &usage), ["img.desktop"]);
        assert_eq!(find("clnd", &usage), ["cal.desktop"]);
        assert!(find("  ", &usage).is_empty());
        assert!(find("zzz", &usage).is_empty());
        usage.insert("cal.desktop".to_owned(), 20);
        assert_eq!(find("cal", &usage)[0], "cal.desktop");
    }

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(plain("Ñandú ÁRBOL"), "nandu arbol");
    }
}
