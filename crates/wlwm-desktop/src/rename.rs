//! Cuadro para cambiar el nombre de un archivo.

use std::path::PathBuf;

use smithay_client_toolkit::seat::keyboard::Keysym;
use wlwm_theme::Skin;
use wlwm_ui::{
    Fonts, Label, Length, Node, Style,
    field::{Edit, Field},
};
use wlwm_xdg::trash::split_name;

use crate::i18n::Texts;

pub const SIZE: (u32, u32) = (360, 112);
const MARGIN: f32 = 14.0;
const TEXT: u16 = 13;

pub struct Rename {
    path: PathBuf,
    field: Field,
    /// Sin tocar todavía: lo primero que se escriba reemplaza el nombre y deja la extensión.
    pristine: bool,
}

impl Rename {
    /// `None` si el nombre no es texto válido.
    pub fn new(path: PathBuf) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_owned();
        let (_, extension) = split_name(&name, path.is_dir());
        let mut field = Field::default();
        field.insert(&name);
        // El cursor queda antes de la extensión.
        for _ in extension.chars() {
            field.edit(Edit::Left);
        }
        Some(Self {
            path,
            field,
            pristine: true,
        })
    }

    /// El archivo y el nombre que se escribió.
    pub fn accept(&self) -> (PathBuf, String) {
        (self.path.clone(), self.field.text())
    }

    pub fn key(&mut self, key: Keysym, text: Option<&str>, ctrl: bool) {
        let edit = match key {
            Keysym::BackSpace => Some(Edit::Backspace),
            Keysym::Delete => Some(Edit::Delete),
            Keysym::Left => Some(Edit::Left),
            Keysym::Right => Some(Edit::Right),
            Keysym::Home => Some(Edit::Home),
            Keysym::End => Some(Edit::End),
            _ => None,
        };
        let typed = text.filter(|text| !ctrl && text.chars().any(|c| !c.is_control()));
        if edit.is_none() && typed.is_none() {
            return;
        }
        let replace =
            std::mem::take(&mut self.pristine) && (typed.is_some() || edit == Some(Edit::Backspace));
        if replace {
            let extension = self.field.parts().1.to_owned();
            self.field = Field::default();
            self.field.insert(&extension);
            self.field.edit(Edit::Home);
        }
        match (edit, typed) {
            // Borrar lo marcado ya es todo lo que hacía la tecla.
            (Some(Edit::Backspace), _) if replace => {}
            (Some(edit), _) => self.field.edit(edit),
            (None, Some(text)) => self.field.insert(text),
            (None, None) => {}
        }
    }

    pub fn view(&self, skin: &Skin, texts: &Texts, fonts: &mut Fonts) -> Node<usize> {
        let colors = &skin.colors;
        let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
        let inner = width - 2.0 * MARGIN;
        let label = |content: &str| Label::new(content, colors.panel_text).size(TEXT);
        let fixed = |node: Node<usize>, width: f32, height: f32| {
            node.width(Length::Fixed(width)).height(Length::Fixed(height))
        };
        let (before, after) = self.field.parts();
        let mut measure = |text: &str| {
            if text.is_empty() {
                0.0
            } else {
                fonts.measure(&label(text), 4000.0).0
            }
        };
        let (left, right) = (measure(before), measure(after));
        // Si no entra, se corre para que el cursor quede a la vista.
        let room = inner - 12.0;
        let shift = (left - room).max(0.0);
        let mut text = Vec::new();
        if self.pristine && !before.is_empty() {
            let mark = Node::space(left, 18.0).style(Style::fill(colors.row_hover));
            text.push(((6.0, 4.0), mark));
        }
        if !before.is_empty() {
            text.push((
                (6.0 - shift, 4.0),
                fixed(Node::label(label(before)), left + 2.0, 18.0),
            ));
        }
        let cursor = Node::space(1.0, 16.0).style(Style::fill(colors.panel_text));
        text.push(((6.0 + left - shift, 5.0), cursor));
        if !after.is_empty() && left - shift < room {
            text.push((
                (7.0 + left - shift, 4.0),
                fixed(Node::label(label(after)), right + 2.0, 18.0),
            ));
        }
        let input = fixed(Node::stack(text), inner, 26.0)
            .style(Style::fill(colors.panel_background).border(1.0, colors.accent));
        let children = vec![
            (
                (MARGIN, 12.0),
                fixed(Node::label(label(&texts.new_name)), inner, 18.0),
            ),
            ((MARGIN, 40.0), input),
            (
                (MARGIN, 80.0),
                fixed(Node::label(label(&texts.rename_help)), inner, 18.0),
            ),
        ];
        fixed(Node::stack(children), width, height)
            .style(Style::fill(colors.panel_background).border(1.0, colors.panel_border))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_after(keys: &[(Keysym, Option<&str>)]) -> String {
        let mut rename = Rename::new("/h/informe.txt".into()).unwrap();
        for (key, text) in keys {
            rename.key(*key, *text, false);
        }
        rename.accept().1
    }

    #[test]
    fn typing_replaces_the_name_and_keeps_the_extension() {
        let a = (Keysym::a, Some("a"));
        assert_eq!(name_after(&[]), "informe.txt");
        assert_eq!(name_after(&[a, a]), "aa.txt");
        assert_eq!(name_after(&[(Keysym::BackSpace, Some("\u{8}"))]), ".txt");
        assert_eq!(name_after(&[(Keysym::Left, None), a]), "informae.txt");
        assert_eq!(name_after(&[(Keysym::Shift_L, None), a]), "a.txt");
    }
}
