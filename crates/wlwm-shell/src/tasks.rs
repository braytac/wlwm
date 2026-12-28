//! Elementos de la barra: programas anclados y ventanas abiertas, agrupadas por programa.

/// Ventana según la informa el compositor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    pub title: String,
    pub app_id: String,
    pub active: bool,
    pub minimized: bool,
}

/// Un botón de la barra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Distingue a los botones de un mismo programa.
    pub id: String,
    /// `.desktop` del programa, o el `app_id` si no se encontró.
    pub key: String,
    /// Hay un `.desktop`: se puede abrir y anclar.
    pub known: bool,
    pub pinned: bool,
    /// En el orden en que se abrieron.
    pub windows: Vec<Window>,
}

impl Task {
    pub fn active(&self) -> bool {
        self.windows.iter().any(|window| window.active)
    }
}

/// Qué hacer con un clic en un botón de la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Open,
    Activate(u32),
    Minimize(u32),
    /// Hay varias ventanas: elegir una.
    Choose,
}

impl Task {
    pub fn click(&self) -> Click {
        match self.windows.as_slice() {
            [] => Click::Open,
            [only] if only.active => Click::Minimize(only.id),
            [only] => Click::Activate(only.id),
            _ => Click::Choose,
        }
    }

    /// Ventana siguiente o anterior a la activa, para la rueda y Super+número.
    pub fn next(&self, forward: bool) -> Option<u32> {
        let count = self.windows.len();
        let current = self.windows.iter().position(|window| window.active);
        let index = match current {
            Some(index) => (index + if forward { 1 } else { count - 1 }) % count,
            None if forward => 0,
            None => count.checked_sub(1)?,
        };
        self.windows.get(index).map(|window| window.id)
    }
}

/// Arma los botones: los anclados en su orden y después los demás, según aparecieron.
/// `order` recuerda el orden de los que no están anclados.
pub fn group(
    pins: &[String],
    order: &mut Vec<String>,
    windows: &[Window],
    find: impl Fn(&str) -> Option<String>,
) -> Vec<Task> {
    let mut tasks: Vec<Task> = pins
        .iter()
        .map(|key| Task {
            id: key.clone(),
            key: key.clone(),
            known: true,
            pinned: true,
            windows: Vec::new(),
        })
        .collect();
    let mut others: Vec<Task> = Vec::new();
    for window in windows {
        let found = find(&window.app_id);
        let known = found.is_some();
        let key = found.unwrap_or_else(|| window.app_id.clone());
        if let Some(task) = tasks
            .iter_mut()
            .chain(&mut others)
            .find(|task| task.key == key && task.known == known)
        {
            task.windows.push(window.clone());
        } else {
            others.push(Task {
                id: key.clone(),
                key,
                known,
                pinned: false,
                windows: vec![window.clone()],
            });
        }
    }
    order.retain(|key| others.iter().any(|task| task.key == *key));
    for task in &others {
        if !order.contains(&task.key) {
            order.push(task.key.clone());
        }
    }
    others.sort_by_key(|task| order.iter().position(|key| *key == task.key));
    tasks.extend(others);
    tasks
}

/// Un botón por ventana, en vez de uno por programa. Los de un programa quedan juntos.
pub fn split(tasks: Vec<Task>) -> Vec<Task> {
    let mut buttons = Vec::with_capacity(tasks.len());
    for mut task in tasks {
        let others = task.windows.split_off(task.windows.len().min(1));
        let twins = others.into_iter().map(|window| Task {
            // Un `.desktop` no puede tener un salto de línea en su nombre.
            id: format!("{}\n{}", task.key, window.id),
            windows: vec![window],
            ..task.clone()
        });
        let twins: Vec<Task> = twins.collect();
        buttons.push(task);
        buttons.extend(twins);
    }
    buttons
}

/// Programas de `tasks` en orden, sin repetir, con el del botón `from` corrido `steps` botones.
pub fn moved(tasks: &[Task], from: usize, steps: isize) -> Vec<String> {
    let mut keys: Vec<String> = tasks.iter().map(|task| task.key.clone()).collect();
    keys.dedup();
    let place = |index: usize| {
        let key = tasks
            .get(index.min(tasks.len().saturating_sub(1)))
            .map(|task| &task.key);
        keys.iter()
            .position(|other| Some(other) == key)
            .unwrap_or_default()
    };
    let (from, to) = (place(from), place(from.saturating_add_signed(steps)));
    move_item(&mut keys, from, to);
    keys
}

/// Lleva el elemento `from` al lugar `to`.
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() {
        let item = items.remove(from);
        items.insert(to.min(items.len()), item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u32, app_id: &str, active: bool) -> Window {
        Window {
            id,
            title: String::new(),
            app_id: app_id.into(),
            active,
            minimized: false,
        }
    }

    fn find(app_id: &str) -> Option<String> {
        (app_id != "raro").then(|| format!("{app_id}.desktop"))
    }

    fn keys(tasks: &[Task]) -> Vec<(&str, usize)> {
        tasks
            .iter()
            .map(|task| (task.key.as_str(), task.windows.len()))
            .collect()
    }

    #[test]
    fn windows_are_grouped_and_keep_their_place() {
        let pins = ["foot.desktop".to_owned()];
        let mut order = Vec::new();
        let windows = [
            window(1, "raro", false),
            window(2, "foot", false),
            window(3, "vim", true),
            window(4, "foot", false),
        ];
        let tasks = group(&pins, &mut order, &windows, find);
        assert_eq!(
            keys(&tasks),
            [("foot.desktop", 2), ("raro", 1), ("vim.desktop", 1)]
        );
        assert!(!tasks[1].known);

        // Al reordenar, el lugar se conserva mientras quede una ventana.
        move_item(&mut order, 1, 0);
        let tasks = group(&pins, &mut order, &windows, find);
        assert_eq!(
            keys(&tasks),
            [("foot.desktop", 2), ("vim.desktop", 1), ("raro", 1)]
        );
        let buttons = split(tasks);
        let ids: Vec<_> = buttons.iter().map(|task| task.id.as_str()).collect();
        assert_eq!(ids, ["foot.desktop", "foot.desktop\n4", "vim.desktop", "raro"]);
        assert_eq!(moved(&buttons, 1, 1), ["vim.desktop", "foot.desktop", "raro"]);
        assert_eq!(moved(&buttons, 3, -9), ["raro", "foot.desktop", "vim.desktop"]);
        assert!(moved(&[], 0, 3).is_empty());
        let tasks = group(&pins, &mut order, &windows[..1], find);
        assert_eq!(keys(&tasks), [("foot.desktop", 0), ("raro", 1)]);
        assert_eq!(order, ["raro"]);
    }

    #[test]
    fn clicks_and_wheel() {
        let mut task = Task {
            id: String::new(),
            key: "a".into(),
            known: true,
            pinned: true,
            windows: Vec::new(),
        };
        assert_eq!(task.click(), Click::Open);
        assert_eq!(task.next(true), None);
        assert_eq!(task.next(false), None);
        task.windows.push(window(1, "a", true));
        assert_eq!(task.click(), Click::Minimize(1));
        task.windows.push(window(2, "a", false));
        assert_eq!(task.click(), Click::Choose);
        assert_eq!((task.next(true), task.next(false)), (Some(2), Some(2)));
        task.windows[0].active = false;
        assert_eq!((task.next(true), task.next(false)), (Some(1), Some(2)));
    }
}
