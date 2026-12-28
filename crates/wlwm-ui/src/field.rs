//! Edición de un renglón de texto.

/// Largo máximo, en caracteres.
const MAX: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Field {
    before: String,
    after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}

impl Field {
    pub fn text(&self) -> String {
        format!("{}{}", self.before, self.after)
    }

    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }

    /// Texto a cada lado del cursor.
    pub fn parts(&self) -> (&str, &str) {
        (&self.before, &self.after)
    }

    /// Lo mismo con un punto por letra, para una contraseña.
    pub fn masked(&self) -> Self {
        let dots = |text: &str| "•".repeat(text.chars().count());
        Self {
            before: dots(&self.before),
            after: dots(&self.after),
        }
    }

    pub fn insert(&mut self, text: &str) {
        let room = MAX.saturating_sub(self.text().chars().count());
        self.before
            .extend(text.chars().filter(|c| !c.is_control()).take(room));
    }

    pub fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Backspace => {
                self.before.pop();
            }
            Edit::Delete => {
                if let Some(c) = self.after.chars().next() {
                    self.after.drain(..c.len_utf8());
                }
            }
            Edit::Left => {
                if let Some(c) = self.before.pop() {
                    self.after.insert(0, c);
                }
            }
            Edit::Right => {
                if let Some(c) = self.after.chars().next() {
                    self.after.drain(..c.len_utf8());
                    self.before.push(c);
                }
            }
            Edit::Home => {
                self.after.insert_str(0, &self.before);
                self.before.clear();
            }
            Edit::End => {
                self.before.push_str(&self.after);
                self.after.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut field = Field::default();
        field.insert("añó\n\u{8}");
        assert_eq!(field.parts(), ("añó", ""));
        field.edit(Edit::Left);
        field.edit(Edit::Backspace);
        assert_eq!(field.parts(), ("a", "ó"));
        field.edit(Edit::Home);
        field.edit(Edit::Backspace);
        field.edit(Edit::Delete);
        field.insert("x");
        assert_eq!(field.parts(), ("x", "ó"));
        field.edit(Edit::Right);
        field.edit(Edit::Right);
        field.edit(Edit::End);
        assert_eq!(field.parts(), ("xó", ""));
        field.insert(&"a".repeat(MAX * 2));
        assert_eq!(field.text().chars().count(), MAX);
    }
}
