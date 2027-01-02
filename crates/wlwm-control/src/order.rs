//! Orden de las listas que se ordenan por el título de una columna.

use std::cmp::Ordering;

use wlwm_xdg::locale::plain;

/// Columna elegida y si es de menor a mayor.
pub type Sort = Option<(usize, bool)>;

/// Un clic en el título de `column`: la misma columna se da vuelta. Una nueva empieza de menor a
/// mayor, salvo las que están en `largest`, donde interesa primero lo más grande.
pub fn clicked(sort: Sort, column: usize, largest: &[usize]) -> Sort {
    match sort {
        Some((old, ascending)) if old == column => Some((column, !ascending)),
        _ => Some((column, !largest.contains(&column))),
    }
}

/// Compara dos textos sin mirar mayúsculas ni tildes, y los números por su valor: 2.9 va antes que
/// 2.10. Lo vacío va siempre al final, también al dar vuelta el orden.
pub fn texts(a: &str, b: &str, ascending: bool) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (false, false) => {}
        (a, b) => return a.cmp(&b),
    }
    let order = natural(&plain(a), &plain(b));
    if ascending { order } else { order.reverse() }
}

fn natural(mut a: &str, mut b: &str) -> Ordering {
    loop {
        let (Some(first), Some(second)) = (a.chars().next(), b.chars().next()) else {
            return a.len().cmp(&b.len());
        };
        if first.is_ascii_digit() && second.is_ascii_digit() {
            let digits = |text: &str| text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
            let (x, rest_a) = a.split_at(digits(a));
            let (y, rest_b) = b.split_at(digits(b));
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (rest_a, rest_b);
        } else {
            if first != second {
                return first.cmp(&second);
            }
            (a, b) = (&a[first.len_utf8()..], &b[second.len_utf8()..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_by_value_and_empty_at_the_end() {
        let mut list = vec!["1.10-1", "", "1.9-1", "Árbol", "zsh"];
        list.sort_by(|a, b| texts(a, b, true));
        assert_eq!(list, ["1.9-1", "1.10-1", "Árbol", "zsh", ""]);
        list.sort_by(|a, b| texts(a, b, false));
        assert_eq!(list, ["zsh", "Árbol", "1.10-1", "1.9-1", ""]);
    }

    #[test]
    fn a_second_click_turns_it_around() {
        assert_eq!(clicked(None, 0, &[2]), Some((0, true)));
        assert_eq!(clicked(Some((0, true)), 0, &[2]), Some((0, false)));
        assert_eq!(clicked(Some((0, false)), 2, &[2]), Some((2, false)));
    }
}
