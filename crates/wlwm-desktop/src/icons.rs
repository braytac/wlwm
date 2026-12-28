//! Íconos del escritorio: qué se muestra, qué está seleccionado y cómo responde.
//!
//! No conoce Wayland, así que se prueba solo.

use std::{collections::HashMap, path::PathBuf};

use wlwm_theme::Skin;
use wlwm_ui::{Align, Fonts, Image, Label, Length, Node, Rect, Scene, Style};

use crate::{
    folder::{File, IconRef},
    grid::{Direction, Grid},
};

/// Renglones que se muestran del nombre del único ícono seleccionado.
const FULL_LINES: usize = 6;
/// Lo que se puede mover el puntero entre los dos clics de un doble clic.
const CLICK_DISTANCE: f64 = 4.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
}

struct Click {
    time: u32,
    at: (f64, f64),
    path: PathBuf,
}

/// Recuadro de selección en curso.
struct Marquee {
    from: (f64, f64),
    to: (f64, f64),
    /// Lo que ya estaba seleccionado, si se agrega con Ctrl.
    kept: Vec<bool>,
}

impl Marquee {
    fn rect(&self) -> Rect {
        let (x, y) = (self.from.0.min(self.to.0), self.from.1.min(self.to.1));
        let (width, height) = ((self.from.0 - self.to.0).abs(), (self.from.1 - self.to.1).abs());
        Rect::new(x as f32, y as f32, width as f32, height as f32)
    }
}

#[derive(Default)]
pub struct Icons {
    files: Vec<File>,
    selected: Vec<bool>,
    /// Último ícono tocado: desde ahí se mueven las flechas.
    current: Option<usize>,
    /// Extremo fijo de una selección con Shift.
    anchor: Option<usize>,
    images: HashMap<IconRef, Image>,
    pointer: Option<(f64, f64)>,
    marquee: Option<Marquee>,
    last_click: Option<Click>,
}

impl Icons {
    /// Cambia los archivos y conserva la selección de los que siguen.
    pub fn set_files(&mut self, files: Vec<File>) {
        let old: HashMap<_, _> = self
            .files
            .iter()
            .zip(&self.selected)
            .map(|(file, selected)| (&file.path, *selected))
            .collect();
        let selected = files
            .iter()
            .map(|file| old.get(&file.path).copied().unwrap_or(false))
            .collect();
        let find = |index: Option<usize>| {
            let path = &self.files.get(index?)?.path;
            files.iter().position(|file| file.path == *path)
        };
        (self.current, self.anchor) = (find(self.current), find(self.anchor));
        self.files = files;
        self.selected = selected;
        // El recuadro se refería a la lista anterior.
        self.marquee = None;
        let wanted: Vec<_> = self.files.iter().map(|file| &file.icon).collect();
        self.images.retain(|icon, _| wanted.contains(&icon));
    }

    /// Íconos que todavía no se cargaron, sin repetir.
    pub fn missing(&self) -> Vec<IconRef> {
        let mut missing: Vec<IconRef> = Vec::new();
        for file in &self.files {
            if !self.images.contains_key(&file.icon) && !missing.contains(&file.icon) {
                missing.push(file.icon.clone());
            }
        }
        missing
    }

    pub fn set_image(&mut self, icon: IconRef, image: Image) {
        self.images.insert(icon, image);
    }

    /// Olvida las imágenes: cambió la escala o el tema.
    pub fn clear_images(&mut self) {
        self.images.clear();
    }

    fn selection(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .zip(&self.selected)
            .filter(|(_, selected)| **selected)
            .map(|(file, _)| file.path.clone())
            .collect()
    }

    fn select_only(&mut self, index: usize) {
        self.selected.fill(false);
        self.selected[index] = true;
        (self.current, self.anchor) = (Some(index), Some(index));
    }

    /// Selecciona desde el ancla hasta `index`.
    fn select_to(&mut self, index: usize) {
        let anchor = self.anchor.unwrap_or(index).min(self.files.len() - 1);
        self.selected.fill(false);
        self.selected[anchor.min(index)..=anchor.max(index)].fill(true);
        (self.current, self.anchor) = (Some(index), Some(anchor));
    }

    /// Se pulsó el botón izquierdo sobre `target`. Devuelve lo que hay que abrir.
    pub fn press(
        &mut self,
        target: Option<usize>,
        at: (f64, f64),
        time: u32,
        modifiers: Modifiers,
        double_click: u16,
    ) -> Vec<PathBuf> {
        let Some(index) = target.filter(|index| *index < self.files.len()) else {
            if !modifiers.ctrl {
                self.selected.fill(false);
            }
            self.last_click = None;
            self.marquee = Some(Marquee {
                from: at,
                to: at,
                kept: self.selected.clone(),
            });
            return Vec::new();
        };
        let path = self.files[index].path.clone();
        let near = |a: (f64, f64)| (a.0 - at.0).hypot(a.1 - at.1) <= CLICK_DISTANCE;
        let second = self.last_click.take().is_some_and(|click| {
            click.path == path && near(click.at) && time.wrapping_sub(click.time) <= double_click.into()
        });
        if modifiers.shift {
            self.select_to(index);
        } else if modifiers.ctrl {
            self.selected[index] = !self.selected[index];
            (self.current, self.anchor) = (Some(index), Some(index));
        } else {
            self.select_only(index);
            if second {
                return vec![path];
            }
            self.last_click = Some(Click { time, at, path });
        }
        Vec::new()
    }

    /// Clic derecho: lo que hay que tener en cuenta para el menú. `None` si fue sobre el fondo.
    pub fn context(&mut self, target: Option<usize>) -> Option<Vec<PathBuf>> {
        self.last_click = None;
        match target.filter(|index| *index < self.files.len()) {
            Some(index) if self.selected[index] => {}
            Some(index) => self.select_only(index),
            None => {
                self.clear_selection();
                return None;
            }
        }
        Some(self.selection())
    }

    pub fn release(&mut self) {
        self.marquee = None;
    }

    /// Movió el puntero; `None` si salió. `scene` es lo que se está mostrando.
    ///
    /// Verdadero si hay que volver a dibujar.
    pub fn motion(&mut self, at: Option<(f64, f64)>, scene: &Scene<usize>) -> bool {
        let old = std::mem::replace(&mut self.pointer, at);
        if let (Some(marquee), Some(at)) = (&mut self.marquee, at) {
            marquee.to = at;
            self.selected.clone_from(&marquee.kept);
            for index in scene.within(marquee.rect()) {
                if let Some(selected) = self.selected.get_mut(*index) {
                    *selected = true;
                }
            }
            return true;
        }
        let under = |point: Option<(f64, f64)>| point.and_then(|point| scene.at(point));
        under(old) != under(at)
    }

    /// Movió la selección con una flecha.
    pub fn arrow(&mut self, direction: Direction, extend: bool, grid: Grid) {
        let count = self.files.len().min(grid.capacity());
        if count == 0 {
            return;
        }
        let index = match self.current {
            Some(index) => grid.step(index.min(count - 1), direction, count),
            None => 0,
        };
        if extend {
            self.select_to(index);
        } else {
            self.select_only(index);
        }
    }

    pub fn select_all(&mut self) {
        self.selected.fill(true);
    }

    pub fn clear_selection(&mut self) {
        self.selected.fill(false);
    }

    /// Lo que abre la tecla Intro.
    pub fn activate(&self) -> Vec<PathBuf> {
        self.selection()
    }

    /// Lo que se ve en una superficie de `size`.
    /// Lo que hay que dibujar de una superficie de `size`: las columnas con íconos, o todo
    /// mientras se arrastra el recuadro.
    pub fn extent(&self, size: (u32, u32), skin: &Skin) -> (u32, u32) {
        if self.marquee.is_some() {
            return size;
        }
        let metrics = &skin.desktop;
        let grid = Grid::new(size, (metrics.cell_width, metrics.cell_height));
        // Se llenan de arriba abajo, así que el último está en la columna de más a la derecha.
        let last = self.files.len().min(grid.capacity()).saturating_sub(1);
        let right = grid.position(last).0.ceil() as u32 + metrics.cell_width as u32;
        (right.min(size.0), size.1)
    }

    pub fn view(&self, size: (u32, u32), skin: &Skin, fonts: &mut Fonts) -> Scene<usize> {
        let metrics = &skin.desktop;
        let grid = Grid::new(size, (metrics.cell_width, metrics.cell_height));
        let single = self.selected.iter().filter(|selected| **selected).count() == 1;
        let mut children = Vec::new();
        let mut front = None;
        for (index, file) in self.files.iter().enumerate().take(grid.capacity()) {
            let selected = self.selected[index];
            let lines = if selected && single {
                FULL_LINES
            } else {
                metrics.label_lines as usize
            };
            let child = (
                grid.position(index),
                self.icon(index, file, selected, lines, skin),
            );
            // El nombre completo puede tapar al ícono de abajo.
            if selected && single {
                front = Some(child);
            } else {
                children.push(child);
            }
        }
        children.extend(front);
        if let Some(marquee) = &self.marquee {
            let rect = marquee.rect();
            let accent = skin.colors.accent;
            let fill = wlwm_ui::Color { a: 0x50, ..accent };
            children.push((
                (rect.x, rect.y),
                Node::row(Vec::new())
                    .width(Length::Fixed(rect.width))
                    .height(Length::Fixed(rect.height))
                    .style(style(fill, accent)),
            ));
        }
        // Mientras se dibuja el recuadro nada se resalta bajo el puntero.
        let pointer = self.pointer.filter(|_| self.marquee.is_none());
        let size = (size.0 as f32, size.1 as f32);
        Scene::new(Node::stack(children), size, fonts, pointer)
    }

    fn icon(&self, index: usize, file: &File, selected: bool, lines: usize, skin: &Skin) -> Node<usize> {
        /// Separación entre celdas, que también es la del ícono con su borde.
        const GAP: f32 = 2.0;
        let (metrics, colors) = (&skin.desktop, &skin.colors);
        let width = metrics.cell_width as f32 - GAP;
        let side = Length::Fixed(metrics.icon_size as f32);
        let picture = match self.images.get(&file.icon) {
            Some(image) => Node::image(image.clone()),
            None => Node::row(Vec::new()),
        };
        let label = Label {
            shadow: Some(colors.desktop_text_shadow),
            align: Align::Center,
            lines,
            ..Label::new(file.label.as_str(), colors.desktop_text)
        };
        let hover = style(colors.desktop_item_hover, colors.desktop_item_border);
        let chosen = style(colors.desktop_item_selected, colors.desktop_item_border);
        let node = Node::column(vec![
            picture.width(side).height(side),
            Node::label(label).width(Length::Fixed(width - 2.0 * GAP)),
        ])
        .width(Length::Fixed(width))
        .padding(GAP)
        .gap(GAP)
        .centered()
        .on(index);
        if selected {
            node.style(chosen)
        } else {
            node.hover(hover)
        }
    }
}

fn style(fill: wlwm_ui::Color, border: wlwm_ui::Color) -> Style {
    Style::fill(fill).border(1.0, border)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::Generic;

    const SIZE: (u32, u32) = (400, 320);
    const NONE: Modifiers = Modifiers {
        ctrl: false,
        shift: false,
    };
    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        shift: false,
    };
    const SHIFT: Modifiers = Modifiers {
        ctrl: false,
        shift: true,
    };

    struct Desktop {
        icons: Icons,
        fonts: Fonts,
        skin: Skin,
    }

    impl Desktop {
        /// Tres por columna: `a` a `e`.
        fn new() -> Self {
            let mut skin = Skin::builtin(wlwm_theme::Mode::Light);
            (skin.desktop.cell_width, skin.desktop.cell_height) = (100, 100);
            let mut desktop = Self {
                icons: Icons::default(),
                fonts: Fonts::new(&skin.fonts),
                skin,
            };
            desktop.set("abcde");
            desktop
        }

        fn set(&mut self, names: &str) {
            let files = names.chars().map(|name| File {
                path: format!("/{name}").into(),
                label: name.into(),
                icon: IconRef {
                    names: vec!["x".into()],
                    generic: Generic::File,
                },
            });
            self.icons.set_files(files.collect());
        }

        fn scene(&mut self) -> Scene<usize> {
            self.icons.view(SIZE, &self.skin, &mut self.fonts)
        }

        fn press(&mut self, at: (f64, f64), time: u32, modifiers: Modifiers) -> Vec<PathBuf> {
            let target = self.scene().at(at).copied();
            let opened = self.icons.press(target, at, time, modifiers, 500);
            self.icons.release();
            opened
        }

        fn selected(&self) -> String {
            self.icons
                .selection()
                .iter()
                .map(|path| path.to_str().unwrap().trim_start_matches('/'))
                .collect()
        }
    }

    const A: (f64, f64) = (50.0, 20.0);
    const B: (f64, f64) = (50.0, 120.0);
    const D: (f64, f64) = (150.0, 20.0);
    const EMPTY: (f64, f64) = (350.0, 250.0);

    #[test]
    fn clicks_select() {
        let mut desktop = Desktop::new();
        desktop.press(A, 0, NONE);
        assert_eq!(desktop.selected(), "a");
        desktop.press(D, 5000, NONE);
        assert_eq!(desktop.selected(), "d");
        desktop.press(A, 9000, CTRL);
        assert_eq!(desktop.selected(), "ad");
        desktop.press(A, 9100, CTRL);
        assert_eq!(desktop.selected(), "d");
        desktop.press(B, 20_000, NONE);
        desktop.press(D, 30_000, SHIFT);
        assert_eq!(desktop.selected(), "bcd");
        desktop.press(A, 40_000, SHIFT);
        assert_eq!(desktop.selected(), "ab");
        desktop.press(EMPTY, 50_000, CTRL);
        assert_eq!(desktop.selected(), "ab");
        desktop.press(EMPTY, 60_000, NONE);
        assert_eq!(desktop.selected(), "");
    }

    #[test]
    fn double_click_opens() {
        let mut desktop = Desktop::new();
        assert!(desktop.press(A, 1000, NONE).is_empty());
        assert_eq!(desktop.press((51.0, 21.0), 1300, NONE), [PathBuf::from("/a")]);
        // El tercero no es otro doble clic.
        assert!(desktop.press(A, 1500, NONE).is_empty());
        assert!(desktop.press(A, 2500, NONE).is_empty(), "muy tarde");
        assert!(desktop.press(B, 2600, NONE).is_empty(), "otro ícono");
        assert!(desktop.press((70.0, 120.0), 2700, NONE).is_empty(), "lejos");
    }

    #[test]
    fn the_box_selects_what_it_touches() {
        let mut desktop = Desktop::new();
        let scene = desktop.scene();
        desktop.press(D, 0, NONE);
        desktop.icons.press(None, EMPTY, 10, CTRL, 500);
        assert!(desktop.icons.motion(Some((120.0, 110.0)), &scene));
        assert_eq!(desktop.selected(), "de");
        assert!(desktop.icons.motion(Some((90.0, 110.0)), &scene));
        assert_eq!(desktop.selected(), "bcde");
        // Al achicarlo se suelta lo que ya no toca.
        assert!(desktop.icons.motion(Some(EMPTY), &scene));
        assert_eq!(desktop.selected(), "d");
        desktop.icons.release();
        assert!(!desktop.icons.motion(Some((349.0, 250.0)), &scene));
        assert!(desktop.icons.motion(Some(A), &scene));
    }

    #[test]
    fn keyboard() {
        let mut desktop = Desktop::new();
        let grid = Grid::new(SIZE, (100, 100));
        desktop.icons.arrow(Direction::Down, false, grid);
        assert_eq!(desktop.selected(), "a");
        desktop.icons.arrow(Direction::Down, false, grid);
        desktop.icons.arrow(Direction::Right, true, grid);
        assert_eq!(desktop.selected(), "bcde");
        desktop.icons.select_all();
        assert_eq!(desktop.icons.activate().len(), 5);
        desktop.set("");
        desktop.icons.arrow(Direction::Down, true, grid);
        assert!(desktop.icons.activate().is_empty());
    }

    #[test]
    fn a_new_list_keeps_the_selection() {
        let mut desktop = Desktop::new();
        desktop.press(B, 0, NONE);
        desktop.set("ab0");
        assert_eq!(desktop.selected(), "b");
        desktop.set("a");
        assert_eq!(desktop.selected(), "");
        assert_eq!(desktop.icons.current, None);
        assert_eq!(desktop.icons.missing().len(), 1);
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let mut desktop = Desktop::new();
        desktop.set("abcdefghijklmnopqrstuvwxyz");
        let scene = desktop.scene();
        let all = scene.within(Rect::new(0.0, 0.0, 1e6, 1e6)).count();
        assert_eq!(all, 12);
    }
}
