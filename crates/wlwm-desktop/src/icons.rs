//! Íconos del escritorio: qué se muestra, qué está seleccionado y cómo responde.
//!
//! No conoce Wayland, así que se prueba solo.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use wlwm_theme::Skin;
use wlwm_ui::{Align, Fonts, Image, Label, Length, Node, Rect, Scene, Style};

use crate::{
    folder::{File, IconRef, System},
    grid::{self, Direction, Grid},
    places::{Cell, Places},
};

/// Renglones que se muestran del nombre del único ícono seleccionado.
const FULL_LINES: usize = 6;
/// Puntos que junta un touchpad o la rueda antes de correr una columna.
const SCROLL_STEP: f64 = 15.0;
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

/// Qué pasó al soltar el botón.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Released {
    Nothing,
    /// Se movieron íconos y hay que guardar sus lugares.
    Moved,
    /// Se soltaron sobre la papelera.
    Trash(Vec<PathBuf>),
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

/// Íconos tomados con el botón izquierdo.
struct Drag {
    from: (f64, f64),
    to: (f64, f64),
    /// Ya se movió lo suficiente para no ser un clic.
    moving: bool,
    /// Sobre el que se pulsó.
    index: usize,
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
    drag: Option<Drag>,
    places: Places,
    /// Columnas que quedaron fuera de la vista, a la izquierda.
    scroll: u32,
    scrolled: f64,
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
        // El recuadro y lo arrastrado se referían a la lista anterior.
        self.marquee = None;
        self.drag = None;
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

    pub fn set_places(&mut self, places: Places) {
        self.places = places;
    }

    pub fn places(&self) -> &Places {
        &self.places
    }

    /// Cambió el nombre de un archivo: conserva su lugar.
    pub fn renamed(&mut self, from: &Path, to: &Path) {
        self.places.rename(from, to);
    }

    /// Vuelve al orden por nombre.
    pub fn sort(&mut self) {
        self.places.clear();
        self.scroll = 0;
    }

    /// El único seleccionado.
    fn single(&self) -> Option<&File> {
        let mut selected = self
            .files
            .iter()
            .zip(&self.selected)
            .filter(|(_, selected)| **selected);
        let (file, _) = selected.next()?;
        selected.next().is_none().then_some(file)
    }

    /// El único seleccionado, si es un acceso directo.
    pub fn shortcut(&self) -> Option<PathBuf> {
        self.single()
            .filter(|file| file.shortcut)
            .map(|file| file.path.clone())
    }

    /// El único seleccionado, si su nombre es el del archivo: un acceso directo muestra otro.
    pub fn renamable(&self) -> Option<PathBuf> {
        let file = self.single()?;
        let name = file.path.file_name()?.to_str()?;
        (name == file.label).then(|| file.path.clone())
    }

    fn cells(&self, grid: Grid) -> Vec<Cell> {
        let paths = self.files.iter().map(|file| file.path.as_path());
        self.places.arrange(paths, grid.rows())
    }

    /// Cuánto se puede correr la vista.
    fn max_scroll(cells: &[Cell], grid: Grid) -> u32 {
        let last = cells.iter().map(|cell| cell.0 + 1).max().unwrap_or(0);
        last.saturating_sub(grid.columns())
    }

    /// Movió la rueda. Verdadero si cambió la vista.
    pub fn wheel(&mut self, amount: f64, grid: Grid) -> bool {
        self.scrolled += amount;
        let columns = (self.scrolled / SCROLL_STEP).trunc();
        self.scrolled -= columns * SCROLL_STEP;
        let max = Self::max_scroll(&self.cells(grid), grid);
        let old = self.scroll;
        self.scroll = (i64::from(old.min(max)) + columns as i64).clamp(0, max.into()) as u32;
        old != self.scroll
    }

    /// Deja a la vista la columna.
    fn reveal(&mut self, column: u32, grid: Grid) {
        let first = column.saturating_sub(grid.columns() - 1);
        self.scroll = self.scroll.clamp(first, column);
    }

    pub fn selection(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .zip(&self.selected)
            .filter(|(_, selected)| **selected)
            .map(|(file, _)| file.path.clone())
            .collect()
    }

    /// Lo seleccionado que es un archivo: lo que se puede copiar, cortar o tirar.
    pub fn selected_files(&self) -> Vec<PathBuf> {
        let mut paths = self.selection();
        paths.retain(|path| System::of(path).is_none());
        paths
    }

    /// Si la papelera que se muestra tiene algo.
    pub fn trash_full(&self) -> bool {
        self.files.iter().any(|file| {
            System::of(&file.path) == Some(System::Trash)
                && file
                    .icon
                    .names
                    .first()
                    .is_some_and(|name| name == "user-trash-full")
        })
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
            // Sobre uno ya elegido no se toca la selección: quizás se arrastran todos.
            if !self.selected[index] {
                self.select_only(index);
            }
            (self.current, self.anchor) = (Some(index), Some(index));
            if second {
                self.select_only(index);
                return vec![path];
            }
            self.last_click = Some(Click { time, at, path });
            self.drag = Some(Drag {
                from: at,
                to: at,
                moving: false,
                index,
            });
        }
        Vec::new()
    }

    /// Clic derecho: lo que hay que tener en cuenta para el menú. `None` si fue sobre el fondo.
    pub fn context(&mut self, target: Option<usize>) -> Option<Vec<PathBuf>> {
        self.last_click = None;
        self.drag = None;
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

    /// Se soltó el botón izquierdo.
    pub fn release(&mut self, grid: Grid) -> Released {
        self.marquee = None;
        let Some(drag) = self.drag.take() else {
            return Released::Nothing;
        };
        if !drag.moving {
            if drag.index < self.files.len() {
                self.select_only(drag.index);
            }
            return Released::Nothing;
        }
        self.last_click = None;
        if let Some(paths) = self.dropped_on_trash(drag.to, grid) {
            return Released::Trash(paths);
        }
        let (columns, rows) = grid.offset(drag.from, drag.to);
        if columns == 0 && rows == 0 {
            return Released::Nothing;
        }
        let mut cells = self.cells(grid);
        let mut taken: HashSet<Cell> = cells
            .iter()
            .zip(&self.selected)
            .filter(|(_, selected)| !**selected)
            .map(|(cell, _)| *cell)
            .collect();
        for (cell, _) in cells
            .iter_mut()
            .zip(&self.selected)
            .filter(|(_, selected)| **selected)
        {
            let column = (i64::from(cell.0) + columns).max(0) as u32;
            let row = (i64::from(cell.1) + rows).clamp(0, i64::from(grid.rows()) - 1) as u32;
            // Si el lugar está ocupado, va al siguiente libre.
            let mut next = u64::from(column) * u64::from(grid.rows()) + u64::from(row);
            *cell = loop {
                let free = (
                    (next / u64::from(grid.rows())) as u32,
                    (next % u64::from(grid.rows())) as u32,
                );
                if taken.insert(free) {
                    break free;
                }
                next += 1;
            };
        }
        let paths = self.files.iter().map(|file| file.path.as_path());
        self.places.set(paths.zip(cells));
        Released::Moved
    }

    /// Los archivos arrastrados, si `at` cae sobre la papelera y ella no iba entre ellos.
    fn dropped_on_trash(&self, at: (f64, f64), grid: Grid) -> Option<Vec<PathBuf>> {
        let trash = System::Trash.path();
        let index = self.files.iter().position(|file| file.path == trash)?;
        let cells = self.cells(grid);
        let scroll = self.scroll.min(Self::max_scroll(&cells, grid));
        let paths = self.selected_files();
        (!self.selected[index] && !paths.is_empty() && grid.at(at, scroll) == cells[index]).then_some(paths)
    }

    /// Movió el puntero; `None` si salió. `scene` es lo que se está mostrando.
    ///
    /// Verdadero si hay que volver a dibujar.
    pub fn motion(&mut self, at: Option<(f64, f64)>, scene: &Scene<usize>) -> bool {
        let old = std::mem::replace(&mut self.pointer, at);
        if let (Some(drag), Some(at)) = (&mut self.drag, at) {
            drag.to = at;
            drag.moving |= (drag.from.0 - at.0).hypot(drag.from.1 - at.1) > CLICK_DISTANCE;
            return drag.moving;
        }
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
        if self.files.is_empty() {
            return;
        }
        let cells = self.cells(grid);
        let index = match self.current {
            Some(index) => grid::step(&cells, index.min(cells.len() - 1), direction),
            None => 0,
        };
        self.reveal(cells[index].0, grid);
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

    /// Lo que hay que dibujar de una superficie de `size`: las columnas con íconos, o todo
    /// mientras se arrastra algo o hay íconos fuera de la vista.
    pub fn extent(&self, size: (u32, u32), skin: &Skin) -> (u32, u32) {
        if self.marquee.is_some() || self.drag.as_ref().is_some_and(|drag| drag.moving) {
            return size;
        }
        let metrics = &skin.desktop;
        let grid = Grid::new(size, (metrics.cell_width, metrics.cell_height));
        let cells = self.cells(grid);
        if Self::max_scroll(&cells, grid) > 0 {
            return size;
        }
        let last = cells.iter().map(|cell| cell.0).max().unwrap_or(0);
        let right = (last + 1) * metrics.cell_width as u32;
        (right.min(size.0), size.1)
    }

    pub fn view(&self, size: (u32, u32), skin: &Skin, fonts: &mut Fonts) -> Scene<usize> {
        let metrics = &skin.desktop;
        let grid = Grid::new(size, (metrics.cell_width, metrics.cell_height));
        let single = self.selected.iter().filter(|selected| **selected).count() == 1;
        let cells = self.cells(grid);
        let max = Self::max_scroll(&cells, grid);
        let scroll = self.scroll.min(max);
        let dragged = self.drag.as_ref().filter(|drag| drag.moving);
        let mut children = Vec::new();
        let mut front = Vec::new();
        for (index, (file, cell)) in self.files.iter().zip(cells).enumerate() {
            let selected = self.selected[index];
            let moving = dragged.filter(|_| selected);
            if moving.is_none() && !(scroll..scroll + grid.columns()).contains(&cell.0) {
                continue;
            }
            let lines = if selected && single {
                FULL_LINES
            } else {
                metrics.label_lines as usize
            };
            let (mut x, mut y) = grid.position(cell, scroll);
            if let Some(drag) = moving {
                x += (drag.to.0 - drag.from.0) as f32;
                y += (drag.to.1 - drag.from.1) as f32;
            }
            let child = ((x, y), self.icon(index, file, selected, lines, skin));
            // El nombre completo puede tapar al ícono de abajo, y lo arrastrado va encima.
            if selected && (single || moving.is_some()) {
                front.push(child);
            } else {
                children.push(child);
            }
        }
        children.extend(front);
        // Flechas que avisan que hay más íconos a un lado.
        for (shown, mark, x) in [(scroll > 0, "«", 4.0), (scroll < max, "»", size.0 as f32 - 24.0)] {
            if shown {
                let label = Label {
                    shadow: Some(skin.colors.desktop_text_shadow),
                    ..Label::new(mark, skin.colors.desktop_text).size(24)
                };
                children.push((
                    (x, size.1 as f32 - 40.0),
                    Node::label(label).width(Length::Fixed(20.0)),
                ));
            }
        }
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
        // Mientras se dibuja el recuadro o se arrastra, nada se resalta bajo el puntero.
        let pointer = self
            .pointer
            .filter(|_| self.marquee.is_none() && dragged.is_none());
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
                shortcut: false,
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
            self.icons.release(Grid::new(SIZE, (100, 100)));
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
        desktop.icons.release(Grid::new(SIZE, (100, 100)));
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
    fn what_does_not_fit_is_scrolled_to() {
        let mut desktop = Desktop::new();
        desktop.set("abcdefghijklmnopqrstuvwxyz");
        let grid = Grid::new(SIZE, (100, 100));
        let shown = |desktop: &mut Desktop| {
            let scene = desktop.scene();
            scene.within(Rect::new(0.0, 0.0, 1e6, 1e6)).count()
        };
        assert_eq!(shown(&mut desktop), 12);
        assert!(!desktop.icons.wheel(-SCROLL_STEP, grid));
        // Nueve columnas y se ven cuatro.
        assert!(desktop.icons.wheel(100.0 * SCROLL_STEP, grid));
        assert_eq!(shown(&mut desktop), 11);
        assert_eq!(desktop.scene().at(A).copied(), Some(15));
        desktop.icons.arrow(Direction::Down, false, grid);
        assert_eq!(desktop.scene().at(A).copied(), Some(0));
    }

    #[test]
    fn dragging_moves_and_keeps_the_place() {
        let mut desktop = Desktop::new();
        let grid = Grid::new(SIZE, (100, 100));
        let scene = desktop.scene();
        desktop.icons.press(Some(0), A, 0, NONE, 500);
        assert!(!desktop.icons.motion(Some((52.0, 21.0)), &scene) || desktop.icons.drag.is_none());
        assert!(desktop.icons.motion(Some((350.0, 220.0)), &scene));
        assert_eq!(desktop.icons.extent(SIZE, &desktop.skin), SIZE);
        assert_eq!(desktop.icons.release(grid), Released::Moved);
        assert_eq!(desktop.scene().at((350.0, 220.0)).copied(), Some(0));
        assert_eq!(desktop.scene().at(A).copied(), None);
        // Uno nuevo ocupa el hueco y el movido no se corre.
        desktop.set("0abcde");
        assert_eq!(desktop.scene().at(A).copied(), Some(0));
        assert_eq!(desktop.scene().at((350.0, 220.0)).copied(), Some(1));
        desktop.icons.sort();
        assert_eq!(desktop.scene().at((350.0, 220.0)).copied(), None);
    }

    #[test]
    fn dragging_a_selection_keeps_it() {
        let mut desktop = Desktop::new();
        let grid = Grid::new(SIZE, (100, 100));
        desktop.press(A, 0, NONE);
        desktop.press(B, 1000, CTRL);
        let scene = desktop.scene();
        desktop.icons.press(Some(1), B, 2000, NONE, 500);
        desktop.icons.motion(Some((250.0, 120.0)), &scene);
        assert_eq!(desktop.icons.release(grid), Released::Moved);
        assert_eq!(desktop.selected(), "ab");
        // Un clic sin arrastrar deja solo ese.
        desktop.press((250.0, 120.0), 9000, NONE);
        assert_eq!(desktop.selected(), "b");
    }

    #[test]
    fn files_dropped_on_the_trash_are_thrown_away() {
        let mut desktop = Desktop::new();
        let grid = Grid::new(SIZE, (100, 100));
        let file = |name: &str| File {
            shortcut: false,
            path: format!("/{name}").into(),
            label: name.into(),
            icon: IconRef {
                names: vec!["x".into()],
                generic: Generic::File,
            },
        };
        // La papelera arriba, y debajo `a` y `b`.
        let trash = System::Trash.file("Papelera".into(), true);
        desktop.icons.set_files(vec![trash, file("a"), file("b")]);
        assert!(desktop.icons.trash_full());

        let scene = desktop.scene();
        desktop.icons.press(Some(1), B, 0, NONE, 500);
        desktop.icons.motion(Some(A), &scene);
        assert_eq!(desktop.icons.release(grid), Released::Trash(vec!["/a".into()]));

        // La papelera no se tira a sí misma: arrastrada con lo demás, se mueve.
        desktop.icons.select_all();
        assert_eq!(
            desktop.icons.selected_files(),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        let scene = desktop.scene();
        desktop.icons.press(Some(1), B, 9000, NONE, 500);
        desktop.icons.motion(Some((250.0, 120.0)), &scene);
        assert_eq!(desktop.icons.release(grid), Released::Moved);
    }
}
