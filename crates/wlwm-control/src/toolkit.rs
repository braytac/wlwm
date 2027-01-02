//! Lo que los controles recuerdan entre cuadros, y cómo responden al puntero y al teclado.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay_client_toolkit::seat::keyboard::Keysym;
use wlwm_ui::{
    Fonts, Rect,
    field::{Edit, Field},
};

use crate::{
    art::Look,
    control::{
        BAR, Control, Element, Event, Face, Id, Kind, List, Part, ROW, State, Ui, Value, cut_text,
        field_width, list_heights, popup_row, render, render_popup, render_tip, thumb,
    },
};

/// Filas que se ven como mucho en una lista desplegada.
const DROP_ROWS: usize = 12;
/// Lo que corre la rueda, en píxeles por paso.
const WHEEL: f32 = 3.0 * ROW;

/// Lista desplegada o menú abierto.
#[derive(Debug, Clone, Copy)]
struct Popup {
    id: Id,
    lit: Option<usize>,
    offset: f32,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    id: Id,
    part: Part,
    /// Distancia entre el puntero y el borde de la parte móvil que se arrastra.
    grab: f32,
}

/// Pausa después de la que lo tecleado empieza otra búsqueda.
const TYPING: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Toolkit {
    controls: Vec<Control>,
    /// Tamaño de la ventana, para ubicar lo que se despliega.
    size: (f32, f32),
    pointer: Option<(f32, f32)>,
    focus: Option<Id>,
    /// Se usó el teclado: hay que mostrar dónde está el foco.
    outlined: bool,
    active: bool,
    press: Option<Press>,
    popup: Option<Popup>,
    offsets: HashMap<Id, f32>,
    fields: HashMap<Id, Field>,
    last_click: Option<(Id, usize, Instant)>,
    /// Lo que se viene tecleando para buscar en una lista.
    typed: Option<(String, Instant)>,
    /// Tiempo máximo entre los dos clics de un doble clic.
    pub double_click: Duration,
}

/// Teclas de control apretadas.
#[derive(Debug, Clone, Copy, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

fn contains(rect: Rect, (x, y): (f32, f32)) -> bool {
    rect.contains((x.into(), y.into()))
}

fn visible(control: &Control, at: (f32, f32)) -> bool {
    contains(control.rect, at) && control.clip.is_none_or(|clip| contains(clip, at))
}

impl Toolkit {
    /// Recibe los controles del cuadro nuevo.
    pub fn set(&mut self, controls: Vec<Control>, size: (f32, f32)) {
        self.controls = controls;
        self.size = size;
        for control in &self.controls {
            if let Kind::Field { text, .. } = &control.kind {
                let field = self.fields.entry(control.id).or_default();
                if field.text() != *text {
                    *field = Field::default();
                    field.insert(text);
                }
            }
        }
        // Una lista aparece mostrando lo elegido.
        let fresh: Vec<(Id, usize)> = self
            .controls
            .iter()
            .filter(|control| !self.offsets.contains_key(&control.id))
            .filter_map(|control| match &control.kind {
                Kind::List(list) => Some((control.id, list.selected?)),
                _ => None,
            })
            .collect();
        for (id, row) in fresh {
            self.reveal(id, row);
        }
        let alive = |id: Id| {
            let found = self.controls.iter().find(|control| control.id == id);
            found.is_some_and(|control| control.enabled)
        };
        if self.focus.is_some_and(|id| !alive(id)) {
            self.focus = None;
        }
        if self.popup.is_some_and(|popup| !alive(popup.id)) {
            self.popup = None;
        }
        if self.focus.is_none() {
            self.focus = self.first_focus();
        }
    }

    /// Un diálogo empieza en su primer control que no es una pestaña, o en el botón predeterminado
    /// si solo tiene botones.
    fn first_focus(&self) -> Option<Id> {
        let mut candidates = self.focusable();
        let default = |control: &&Control| matches!(control.kind, Kind::Button { default: true, .. });
        candidates
            .clone()
            .find(|control| !matches!(control.kind, Kind::Tab { .. }))
            .filter(|control| !matches!(control.kind, Kind::Button { .. }))
            .or_else(|| candidates.clone().find(default))
            .or_else(|| candidates.next())
            .map(|control| control.id)
    }

    fn focusable(&self) -> impl Iterator<Item = &Control> + Clone {
        self.controls
            .iter()
            .filter(|control| control.enabled && control.kind.takes_focus())
    }

    fn get(&self, id: Id) -> Option<&Control> {
        self.controls.iter().find(|control| control.id == id)
    }

    #[cfg(test)]
    pub fn control(&self, id: impl Into<Id>) -> &Control {
        let id = id.into();
        let found = self.controls.iter().find(|control| control.id == id);
        found.unwrap_or_else(|| panic!("no está {id:?}"))
    }

    #[cfg(test)]
    pub fn focused(&self) -> Option<Id> {
        self.focus
    }

    #[cfg(test)]
    pub fn usable(&self) -> impl Iterator<Item = &Control> {
        self.focusable()
    }

    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            self.popup = None;
        }
    }

    pub fn focus_on(&mut self, id: Id) {
        self.focus = Some(id);
    }

    /// Corre una lista para que se vea la fila `index`.
    pub fn reveal(&mut self, id: Id, index: usize) {
        let Some((list, rect)) = self.get(id).and_then(|control| match &control.kind {
            Kind::List(list) => Some((list, control.rect)),
            _ => None,
        }) else {
            return;
        };
        let (content, view) = list_heights(list, rect);
        let most = (content - view).max(0.0);
        let row = list.row();
        let top = index as f32 * row;
        let offset = self.offsets.get(&id).copied().unwrap_or_default();
        let offset = offset.min(top).max(top + row - view).clamp(0.0, most);
        self.offsets.insert(id, offset);
    }

    pub fn draw(&self, ui: &mut Ui) -> Vec<((f32, f32), Element)> {
        let over = self.pointer.and_then(|at| self.hit(at));
        let button = self.active
            && self
                .focus
                .and_then(|id| self.get(id))
                .is_some_and(|control| matches!(control.kind, Kind::Button { .. }));
        let mut drawn: Vec<_> = self
            .controls
            .iter()
            .map(|control| {
                let focused = self.active && self.focus == Some(control.id) && control.kind.takes_focus();
                let pressed = self.press.filter(|press| press.id == control.id);
                let hover = over.filter(|(id, _)| *id == control.id && self.popup.is_none());
                let look = match (pressed, hover) {
                    (Some(press), Some((_, part))) if press.part == part => Look::Pressed,
                    (Some(press), _) if press.part == Part::Thumb => Look::Pressed,
                    (None, Some(_)) if self.press.is_none() => Look::Hover,
                    _ => Look::Normal,
                };
                let open = self.popup.filter(|popup| popup.id == control.id);
                let state = State {
                    look,
                    focused,
                    other: !focused && button,
                    outlined: focused && self.outlined,
                    offset: self.offsets.get(&control.id).copied().unwrap_or_default(),
                    field: self.fields.get(&control.id).cloned().unwrap_or_default(),
                    part: pressed
                        .map(|press| press.part)
                        .or(hover.map(|(_, part)| part))
                        .filter(|_| !matches!(control.kind, Kind::Menu { .. }))
                        .or(open.map(|_| Part::Body)),
                };
                render(control, &state, ui)
            })
            .collect();
        if let Some(popup) = self.popup
            && let Some(control) = self.get(popup.id)
        {
            let rect = self.popup_rect(control);
            drawn.push(render_popup(&control.kind, rect, popup.offset, popup.lit, ui));
        }
        if let (Some(at), Some(text)) = (self.pointer, self.tip_text(ui)) {
            drawn.push(render_tip(ui, &text, at, self.size));
        }
        drawn
    }

    /// El texto entero de lo que está bajo el puntero, si se ve cortado.
    pub fn tip_text(&self, ui: &mut Ui) -> Option<String> {
        if self.popup.is_some() || self.press.is_some() {
            return None;
        }
        let at = self.pointer?;
        // Los fondos y adornos no tapan al texto que va sobre ellos.
        let control = self
            .controls
            .iter()
            .rev()
            .find(|control| visible(control, at) && !matches!(control.kind, Kind::Element(_)))?;
        let offset = match &control.kind {
            Kind::List(list) => {
                let (content, view) = list_heights(list, control.rect);
                self.offset(control.id, content - view)
            }
            _ => 0.0,
        };
        cut_text(ui, control, offset, at)
    }

    /// Lugar de lo que se despliega: debajo, o encima si no entra.
    fn popup_rect(&self, control: &Control) -> Rect {
        let (row, count, margin) = popup_row(&control.kind);
        let rect = control.rect;
        let below = self.size.1 - rect.y - rect.height - 4.0;
        let above = rect.y - 4.0;
        let wanted = count.min(DROP_ROWS) as f32 * row + 2.0 * margin;
        let (y, height) = if wanted <= below || below >= above {
            (rect.y + rect.height, wanted.min(below))
        } else {
            (rect.y - wanted.min(above), wanted.min(above))
        };
        let width = match &control.kind {
            Kind::Menu { width, .. } => *width,
            _ => rect.width,
        };
        let x = rect.x.min(self.size.0 - width - 4.0).max(0.0);
        Rect::new(x, y, width, height)
    }

    /// Control bajo un punto, de adelante hacia atrás, y en qué parte.
    fn hit(&self, at: (f32, f32)) -> Option<(Id, Part)> {
        let control = self
            .controls
            .iter()
            .rev()
            .filter(|control| !matches!(control.kind, Kind::Text(_) | Kind::Element(_)))
            .find(|control| visible(control, at))?;
        control.enabled.then(|| (control.id, self.part(control, at)))
    }

    fn part(&self, control: &Control, (x, y): (f32, f32)) -> Part {
        let rect = control.rect;
        let (x, y) = (x - rect.x, y - rect.y);
        match &control.kind {
            Kind::Spin { .. } if x >= rect.width - 17.0 => {
                if y < rect.height / 2.0 {
                    Part::Up
                } else {
                    Part::Down
                }
            }
            Kind::Slider { value, most } => {
                let center = 5.5 + (rect.width - 11.0) * *value as f32 / (*most).max(1) as f32;
                if (x - center).abs() <= 6.0 {
                    Part::Thumb
                } else {
                    Part::Body
                }
            }
            Kind::Scroll { offset, content } => bar_part(y, rect.height, *offset, (*content, rect.height)),
            Kind::List(list) => {
                let (content, view) = list_heights(list, rect);
                let y = y - (rect.height - 1.0 - view);
                if y < 0.0 && list.sortable {
                    let mut end = 1.0;
                    let column = list.columns.iter().position(|(_, width)| {
                        end += width;
                        x < end
                    });
                    // El último llega hasta el borde.
                    return Part::Head(column.unwrap_or(list.columns.len().saturating_sub(1)));
                }
                let offset = self.offset(control.id, content - view);
                if content > view && x >= rect.width - 1.0 - BAR {
                    return bar_part(y, view, offset, (content, view));
                }
                let row = ((y + offset) / list.row()) as usize;
                match list.rows.get(row) {
                    Some(row_data) if y >= 0.0 => {
                        if row_data.check.is_some() && x < 20.0 {
                            Part::Check(row)
                        } else {
                            Part::Row(row)
                        }
                    }
                    _ => Part::Body,
                }
            }
            _ => Part::Body,
        }
    }

    fn offset(&self, id: Id, most: f32) -> f32 {
        let offset = self.offsets.get(&id).copied().unwrap_or_default();
        offset.clamp(0.0, most.max(0.0))
    }

    /// Fila de lo desplegado bajo un punto. `None` si está afuera.
    fn popup_hit(&self, popup: Popup, at: (f32, f32)) -> Option<Option<usize>> {
        let control = self.get(popup.id)?;
        let rect = self.popup_rect(control);
        if !contains(rect, at) {
            return None;
        }
        let (row, count, margin) = popup_row(&control.kind);
        let content = count as f32 * row;
        let view = rect.height - 2.0 * margin;
        if content > view + 0.5 && at.0 >= rect.x + rect.width - margin - BAR {
            return Some(None);
        }
        let index = ((at.1 - rect.y - margin + popup.offset) / row) as usize;
        Some((index < count).then_some(index))
    }

    pub fn motion(&mut self, at: Option<(f32, f32)>) -> Vec<Event> {
        self.pointer = at;
        let Some(at) = at else {
            return Vec::new();
        };
        if let Some(mut popup) = self.popup {
            if let Some(Some(row)) = self.popup_hit(popup, at) {
                popup.lit = Some(row);
                self.popup = Some(popup);
            } else if let Some((id, _)) = self.hit(at)
                && id != popup.id
                && self.is_title(id)
                && self.is_title(popup.id)
            {
                // Con un menú abierto, pasar por otro título lo abre.
                self.open(id);
            }
            return Vec::new();
        }
        self.drag(at)
    }

    fn is_title(&self, id: Id) -> bool {
        let kind = self.get(id).map(|control| &control.kind);
        matches!(
            kind,
            Some(Kind::Menu {
                face: Face::Title(_),
                ..
            })
        )
    }

    fn drag(&mut self, (x, y): (f32, f32)) -> Vec<Event> {
        let Some(press) = self.press else {
            return Vec::new();
        };
        let Some(control) = self.get(press.id) else {
            return Vec::new();
        };
        let rect = control.rect;
        let event = match &control.kind {
            Kind::Slider { value, most } if press.part == Part::Thumb => {
                let new = slider_value(rect, *most, x);
                (new != *value).then_some(Value::Number(new))
            }
            Kind::Canvas(_) => Some(Value::Drag(x - rect.x, y - rect.y)),
            Kind::Scroll { content, .. } if press.part == Part::Thumb => {
                let new = bar_offset(y - rect.y - press.grab, rect.height, (*content, rect.height));
                Some(Value::Number(new as i32))
            }
            Kind::List(list) if press.part == Part::Thumb => {
                let (content, view) = list_heights(list, rect);
                let top = rect.y + rect.height - 1.0 - view;
                let new = bar_offset(y - top - press.grab, view, (content, view));
                self.offsets.insert(press.id, new);
                None
            }
            _ => None,
        };
        event.map(|value| (press.id, value)).into_iter().collect()
    }

    pub fn pressed(&mut self, fonts: &mut Fonts) -> Vec<Event> {
        let Some(at) = self.pointer else {
            return Vec::new();
        };
        self.outlined = false;
        if let Some(popup) = self.popup {
            match self.popup_hit(popup, at) {
                Some(Some(row)) => return self.pick(row),
                Some(None) => return Vec::new(),
                None => {
                    self.popup = None;
                    // Otro clic en lo mismo solo lo cierra.
                    if self.hit(at).is_some_and(|(id, _)| id == popup.id) {
                        return Vec::new();
                    }
                }
            }
        }
        let Some((id, part)) = self.hit(at) else {
            return Vec::new();
        };
        let Some(control) = self.get(id).cloned() else {
            return Vec::new();
        };
        if control.kind.takes_focus() {
            self.focus = Some(id);
        }
        let rect = control.rect;
        let (x, y) = (at.0 - rect.x, at.1 - rect.y);
        let mut press = Press { id, part, grab: 0.0 };
        let mut events = Vec::new();
        match &control.kind {
            Kind::Combo { .. } | Kind::Menu { .. } => {
                self.open(id);
                return events;
            }
            Kind::Slider { value, most } => {
                if part == Part::Body {
                    let step = (most / 5).max(1);
                    let new = if slider_value(rect, *most, at.0) > *value {
                        value + step
                    } else {
                        value - step
                    };
                    events.push((id, Value::Number(new.clamp(0, *most))));
                }
            }
            Kind::Canvas(_) => events.push((id, Value::Down(x, y))),
            Kind::Field { password, .. } => {
                if let Some(field) = self.fields.get_mut(&id) {
                    let now = Instant::now();
                    let twice = self
                        .last_click
                        .take()
                        .is_some_and(|(last, _, when)| last == id && now - when <= self.double_click);
                    if twice {
                        field.select_all();
                    } else {
                        place_caret(field, *password, x - 4.0, rect.width - 8.0, fonts);
                        self.last_click = Some((id, 0, now));
                    }
                }
            }
            Kind::Spin {
                value, least, most, ..
            } => {
                let step = match part {
                    Part::Up => 1,
                    Part::Down => -1,
                    _ => return events,
                };
                events.push((id, Value::Number((value + step).clamp(*least, *most))));
            }
            Kind::Scroll { offset, content } => {
                press.grab = y - thumb(rect.height, *offset, *content, rect.height).0;
                if let Some(new) = bar_step(part, *offset, (*content, rect.height)) {
                    events.push((id, Value::Number(new as i32)));
                }
            }
            Kind::List(list) => {
                let (content, view) = list_heights(list, rect);
                let offset = self.offset(id, content - view);
                press.grab = y - (rect.height - 1.0 - view) - thumb(view, offset, content, view).0;
                if let Some(new) = bar_step(part, offset, (content, view)) {
                    self.offsets.insert(id, new);
                }
                match part {
                    Part::Check(row) => {
                        events.push((id, Value::Pick(row)));
                        events.push((id, Value::Toggle(row)));
                    }
                    Part::Head(column) => events.push((id, Value::Sort(column))),
                    Part::Row(row) => {
                        let now = Instant::now();
                        let twice = self.last_click.take().is_some_and(|(last, index, when)| {
                            last == id && index == row && now - when <= self.double_click
                        });
                        events.push((id, Value::Pick(row)));
                        if twice {
                            events.push((id, Value::Open(row)));
                        } else {
                            self.last_click = Some((id, row, now));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.press = Some(press);
        events
    }

    /// `None` si el puntero no estaba apretando nada.
    pub fn released(&mut self) -> Vec<Event> {
        let Some(press) = self.press.take() else {
            return Vec::new();
        };
        let Some(control) = self.get(press.id) else {
            return Vec::new();
        };
        if matches!(control.kind, Kind::Canvas(_)) {
            return vec![(press.id, Value::Up)];
        }
        let inside = self.pointer.is_some_and(|at| visible(control, at));
        if inside {
            self.activate(press.id)
        } else {
            Vec::new()
        }
    }

    /// Lo que hace un clic, o Intro y Espacio.
    fn activate(&self, id: Id) -> Vec<Event> {
        let value = match self.get(id).map(|control| &control.kind) {
            Some(Kind::Check { on, .. }) => Value::On(!on),
            Some(
                Kind::Button { .. }
                | Kind::Radio { .. }
                | Kind::Tab { .. }
                | Kind::Link { .. }
                | Kind::Tool { .. }
                | Kind::Category { .. }
                | Kind::Icon { .. }
                | Kind::Fold { .. },
            ) => Value::Press,
            _ => return Vec::new(),
        };
        vec![(id, value)]
    }

    /// `steps` de la rueda, positivos hacia abajo.
    pub fn wheel(&mut self, steps: f32) -> Vec<Event> {
        let Some(at) = self.pointer else {
            return Vec::new();
        };
        if let Some(popup) = &mut self.popup {
            let id = popup.id;
            let Some(control) = self.controls.iter().find(|control| control.id == id).cloned() else {
                return Vec::new();
            };
            let (row, count, margin) = popup_row(&control.kind);
            let view = self.popup_rect(&control).height - 2.0 * margin;
            if let Some(popup) = &mut self.popup {
                let most = (count as f32 * row - view).max(0.0);
                popup.offset = (popup.offset + steps * WHEEL).clamp(0.0, most);
            }
            return Vec::new();
        }
        let under = self
            .controls
            .iter()
            .rev()
            .filter(|control| visible(control, at))
            .find_map(|control| match &control.kind {
                Kind::List(list) => Some((control.id, list_heights(list, control.rect), true)),
                _ => None,
            });
        if let Some((id, (content, view), _)) = under
            && content > view
        {
            let offset = self.offset(id, content - view) + steps * WHEEL;
            self.offsets.insert(id, offset.clamp(0.0, content - view));
            return Vec::new();
        }
        // Si no hay una lista abajo, corre la barra suelta de la ventana.
        let loose = self.controls.iter().find_map(|control| match control.kind {
            Kind::Scroll { offset, content } => {
                let most = (content - control.rect.height).max(0.0);
                Some((control.id, (offset + steps * WHEEL).clamp(0.0, most)))
            }
            _ => None,
        });
        loose
            .map(|(id, offset)| (id, Value::Number(offset as i32)))
            .into_iter()
            .collect()
    }

    fn open(&mut self, id: Id) {
        let Some(control) = self.get(id).cloned() else {
            return;
        };
        let (row, count, margin) = popup_row(&control.kind);
        if count == 0 {
            return;
        }
        let lit = match &control.kind {
            Kind::Combo { selected, .. } => *selected,
            _ => None,
        };
        let view = self.popup_rect(&control).height - 2.0 * margin;
        let most = (count as f32 * row - view).max(0.0);
        let offset = lit.map_or(0.0, |lit| (lit as f32 * row - view / 2.0).clamp(0.0, most));
        self.popup = Some(Popup { id, lit, offset });
    }

    fn pick(&mut self, row: usize) -> Vec<Event> {
        let Some(popup) = self.popup.take() else {
            return Vec::new();
        };
        let disabled = match self.get(popup.id).map(|control| &control.kind) {
            Some(Kind::Menu { items, .. }) => items.get(row).is_none_or(|item| item.disabled),
            _ => false,
        };
        if disabled {
            return Vec::new();
        }
        vec![(popup.id, Value::Pick(row))]
    }

    fn step_focus(&mut self, back: bool) {
        let ids: Vec<Id> = self.focusable().map(|control| control.id).collect();
        let Some(last) = ids.len().checked_sub(1) else {
            return;
        };
        let at = ids.iter().position(|id| Some(*id) == self.focus);
        let next = match (at, back) {
            (None, _) => 0,
            (Some(0), true) => last,
            (Some(at), true) => at - 1,
            (Some(at), false) if at == last => 0,
            (Some(at), false) => at + 1,
        };
        self.focus = Some(ids[next]);
        if let Some(field) = self.fields.get_mut(&ids[next]) {
            field.select_all();
        }
    }

    /// Corre la barra suelta de la ventana para que se vea lo que tiene el foco.
    fn follow(&self) -> Vec<Event> {
        let Some((rect, clip)) = self
            .focus
            .and_then(|id| self.get(id))
            .and_then(|control| Some((control.rect, control.clip?)))
        else {
            return Vec::new();
        };
        let above = clip.y + 4.0 - rect.y;
        let below = rect.y + rect.height + 4.0 - clip.y - clip.height;
        let step = if above > 0.0 { -above } else { below.max(0.0) };
        let bar = self.controls.iter().find_map(|control| match control.kind {
            Kind::Scroll { offset, content } => {
                let most = (content - control.rect.height).max(0.0);
                Some((control.id, offset, (offset + step).clamp(0.0, most)))
            }
            _ => None,
        });
        bar.filter(|(_, old, new)| old != new)
            .map(|(id, _, new)| (id, Value::Number(new.round() as i32)))
            .into_iter()
            .collect()
    }

    /// Lleva el foco al control parecido más cercano en una dirección.
    fn walk(&mut self, (dx, dy): (f32, f32)) {
        let Some(from) = self.focus.and_then(|id| self.get(id)) else {
            return;
        };
        let kind = std::mem::discriminant(&from.kind);
        let center = |rect: Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let (x, y) = center(from.rect);
        let near = self
            .focusable()
            .filter(|control| std::mem::discriminant(&control.kind) == kind)
            .filter_map(|control| {
                let to = center(control.rect);
                let (along, aside) = if dx == 0.0 {
                    ((to.1 - y) * dy, (to.0 - x).abs())
                } else {
                    ((to.0 - x) * dx, (to.1 - y).abs())
                };
                (along > 1.0).then_some((along + 3.0 * aside, control.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = near {
            self.focus = Some(id);
        }
    }

    pub fn key(&mut self, key: Keysym, text: Option<&str>, modifiers: Modifiers) -> Vec<Event> {
        self.outlined = true;
        let writes = text.is_some_and(|text| !text.contains(char::is_control));
        if !writes && !key.is_modifier_key() {
            self.typed = None;
        }
        if self.popup.is_some() {
            return self.popup_key(key, text);
        }
        match key {
            Keysym::Tab if modifiers.ctrl => return self.step_tab(1),
            Keysym::Page_Down if modifiers.ctrl => return self.step_tab(1),
            Keysym::Page_Up if modifiers.ctrl => return self.step_tab(-1),
            Keysym::ISO_Left_Tab if modifiers.ctrl => return self.step_tab(-1),
            Keysym::Tab if modifiers.shift => {
                self.step_focus(true);
                return self.follow();
            }
            Keysym::ISO_Left_Tab => {
                self.step_focus(true);
                return self.follow();
            }
            Keysym::Tab => {
                self.step_focus(false);
                return self.follow();
            }
            Keysym::F10 => {
                let title = self.controls.iter().map(|control| control.id);
                if let Some(id) = title.clone().find(|id| self.is_title(*id)) {
                    self.open(id);
                    self.popup_key(Keysym::Down, None);
                }
                return Vec::new();
            }
            Keysym::Escape => return self.press_if_there("cancel"),
            _ => {}
        }
        let Some(control) = self.focus.and_then(|id| self.get(id)).cloned() else {
            return Vec::new();
        };
        let id = control.id;
        let one = |value| vec![(id, value)];
        let enter = matches!(key, Keysym::Return | Keysym::KP_Enter);
        let step = match key {
            Keysym::Left => Some((-1, 0)),
            Keysym::Right => Some((1, 0)),
            Keysym::Up => Some((0, -1)),
            Keysym::Down => Some((0, 1)),
            _ => None,
        };
        match &control.kind {
            Kind::Field { .. } if !enter => return self.edit(id, key, text, modifiers),
            Kind::List(list) => {
                if let Some(events) = self.list_key(id, list, control.rect, key, text) {
                    return events;
                }
            }
            Kind::Combo { items, selected } => {
                let last = items.len().saturating_sub(1);
                match key {
                    Keysym::Down | Keysym::Up if modifiers.alt => self.open(id),
                    Keysym::F4 | Keysym::space => self.open(id),
                    Keysym::Down => {
                        let next = selected.map_or(0, |at| (at + 1).min(last));
                        return one(Value::Pick(next));
                    }
                    Keysym::Up => return one(Value::Pick(selected.unwrap_or(0).saturating_sub(1))),
                    Keysym::Home => return one(Value::Pick(0)),
                    Keysym::End => return one(Value::Pick(last)),
                    _ => {
                        let found = self
                            .typing(text)
                            .and_then(|text| next_with(items.iter().map(String::as_str), *selected, &text));
                        if let Some(index) = found {
                            return one(Value::Pick(index));
                        }
                    }
                }
            }
            Kind::Slider { value, most } => {
                let page = (most / 5).max(1);
                let new = match key {
                    Keysym::Left | Keysym::Down => value - 1,
                    Keysym::Right | Keysym::Up => value + 1,
                    Keysym::Page_Up => value + page,
                    Keysym::Page_Down => value - page,
                    Keysym::Home => 0,
                    Keysym::End => *most,
                    _ => *value,
                };
                let new = new.clamp(0, *most);
                if new != *value {
                    return one(Value::Number(new));
                }
            }
            Kind::Spin {
                value, least, most, ..
            } => {
                let digit = text
                    .and_then(|text| text.parse::<u8>().ok())
                    .filter(|digit| *digit < 10);
                let new = match (key, digit) {
                    (Keysym::Up, _) => value + 1,
                    (Keysym::Down, _) => value - 1,
                    (Keysym::BackSpace, _) => value / 10,
                    (_, Some(digit)) => {
                        let digit = i32::from(digit);
                        let joined = value.saturating_mul(10).saturating_add(digit);
                        // Cuando no entra otra cifra, empieza un número nuevo.
                        if joined > *most { digit } else { joined }
                    }
                    _ => *value,
                };
                if new != *value {
                    return one(Value::Number(new.clamp(*least, *most)));
                }
            }
            Kind::Radio { .. } => {
                if let Some((x, y)) = step {
                    return self.step_radio(id, x + y);
                }
            }
            Kind::Tab { .. } => {
                if let Some((x @ (-1 | 1), _)) = step {
                    return self.step_tab(x);
                }
            }
            Kind::Canvas(_) => {
                if let Some((x, y)) = step {
                    return one(Value::Step(x, y));
                }
                if enter || key == Keysym::space {
                    return one(Value::Press);
                }
            }
            Kind::Menu { .. } if enter || matches!(key, Keysym::space | Keysym::Down) => {
                self.open(id);
                self.popup_key(Keysym::Down, None);
                return Vec::new();
            }
            Kind::Category { .. }
            | Kind::Icon { .. }
            | Kind::Link { .. }
            | Kind::Tool { .. }
            | Kind::Fold { .. } => {
                if let Some((x, y)) = step {
                    self.walk((x as f32, y as f32));
                    return Vec::new();
                }
            }
            _ => {}
        }
        if key == Keysym::space {
            return self.activate(id);
        }
        if enter {
            let own = matches!(
                control.kind,
                Kind::Button { .. }
                    | Kind::Link { .. }
                    | Kind::Tool { .. }
                    | Kind::Category { .. }
                    | Kind::Icon { .. }
                    | Kind::Fold { .. }
            );
            if own {
                return self.activate(id);
            }
            if matches!(control.kind, Kind::Field { .. })
                && self
                    .controls
                    .iter()
                    .all(|other| !matches!(other.kind, Kind::Button { default: true, .. }))
            {
                return one(Value::Press);
            }
            let default = self.controls.iter().find(|control| {
                control.enabled && matches!(control.kind, Kind::Button { default: true, .. })
            });
            if let Some(control) = default {
                return vec![(control.id, Value::Press)];
            }
        }
        Vec::new()
    }

    fn press_if_there(&self, name: &'static str) -> Vec<Event> {
        self.controls
            .iter()
            .find(|control| control.id.0 == name && control.enabled)
            .map(|control| (control.id, Value::Press))
            .into_iter()
            .collect()
    }

    fn step_tab(&mut self, step: i32) -> Vec<Event> {
        let mut tabs: Vec<(Id, bool)> = self
            .controls
            .iter()
            .filter_map(|control| match control.kind {
                Kind::Tab { selected, .. } => Some((control.id, selected)),
                _ => None,
            })
            .collect();
        // La elegida se agrega al final, para que tape a las demás.
        tabs.sort_by_key(|(id, _)| id.1);
        let Some(at) = tabs.iter().position(|(_, selected)| *selected) else {
            return Vec::new();
        };
        let next = (at as i32 + step).rem_euclid(tabs.len() as i32) as usize;
        self.focus = Some(tabs[next].0);
        vec![(tabs[next].0, Value::Press)]
    }

    /// Pasa a la opción de al lado del mismo grupo: las que comparten el nombre.
    fn step_radio(&mut self, id: Id, step: i32) -> Vec<Event> {
        let group: Vec<Id> = self
            .controls
            .iter()
            .filter(|control| {
                control.enabled && control.id.0 == id.0 && matches!(control.kind, Kind::Radio { .. })
            })
            .map(|control| control.id)
            .collect();
        let at = group.iter().position(|other| *other == id).unwrap_or_default();
        let next = (at as i32 + step).rem_euclid(group.len().max(1) as i32) as usize;
        let Some(next) = group.get(next) else {
            return Vec::new();
        };
        self.focus = Some(*next);
        vec![(*next, Value::Press)]
    }

    fn edit(&mut self, id: Id, key: Keysym, text: Option<&str>, modifiers: Modifiers) -> Vec<Event> {
        let Some(field) = self.fields.get_mut(&id) else {
            return Vec::new();
        };
        if modifiers.ctrl && matches!(key, Keysym::a | Keysym::A) {
            field.select_all();
            return Vec::new();
        }
        let before = field.text();
        let edit = match key {
            Keysym::BackSpace => Some(Edit::Backspace),
            Keysym::Delete => Some(Edit::Delete),
            Keysym::Left => Some(Edit::Left),
            Keysym::Right => Some(Edit::Right),
            Keysym::Home => Some(Edit::Home),
            Keysym::End => Some(Edit::End),
            _ => None,
        };
        match (edit, text) {
            (Some(edit), _) => field.edit(edit),
            (None, Some(text)) if !modifiers.ctrl && !modifiers.alt => field.insert(text),
            _ => {}
        }
        let after = field.text();
        if before == after {
            return Vec::new();
        }
        vec![(id, Value::Text(after))]
    }

    /// `None` si la lista no usa esa tecla.
    fn list_key(
        &mut self,
        id: Id,
        list: &List,
        rect: Rect,
        key: Keysym,
        text: Option<&str>,
    ) -> Option<Vec<Event>> {
        let last = list.rows.len().checked_sub(1)?;
        let at = list.selected;
        let page = (list_heights(list, rect).1 / list.row()) as usize;
        let next = match key {
            Keysym::Down => at.map_or(0, |at| (at + 1).min(last)),
            Keysym::Up => at.unwrap_or(0).saturating_sub(1),
            Keysym::Page_Down => (at.unwrap_or(0) + page).min(last),
            Keysym::Page_Up => at.unwrap_or(0).saturating_sub(page),
            Keysym::Home => 0,
            Keysym::End => last,
            Keysym::Return | Keysym::KP_Enter => return at.map(|at| vec![(id, Value::Open(at))]),
            Keysym::space => {
                let at = at?;
                list.rows.get(at)?.check?;
                return Some(vec![(id, Value::Toggle(at))]);
            }
            _ => {
                let names = list
                    .rows
                    .iter()
                    .map(|row| row.cells.first().map_or("", String::as_str));
                next_with(names, at, &self.typing(text)?)?
            }
        };
        self.reveal(id, next);
        Some(vec![(id, Value::Pick(next))])
    }

    /// Suma `text` a lo que se tecleó recién. Repetir una letra pasa por todo lo que empieza así.
    fn typing(&mut self, text: Option<&str>) -> Option<String> {
        let text = text?.to_lowercase();
        let now = Instant::now();
        let recent = self.typed.take().filter(|(_, when)| now - *when < TYPING);
        let mut all = recent.map(|(typed, _)| typed).unwrap_or_default();
        if all != text {
            all.push_str(&text);
        }
        self.typed = Some((all.clone(), now));
        Some(all)
    }

    fn popup_key(&mut self, key: Keysym, text: Option<&str>) -> Vec<Event> {
        let Some(mut popup) = self.popup else {
            return Vec::new();
        };
        let Some(control) = self.get(popup.id).cloned() else {
            return Vec::new();
        };
        let (row, count, margin) = popup_row(&control.kind);
        let last = count.saturating_sub(1);
        let lit = match key {
            Keysym::Down => popup.lit.map_or(0, |lit| (lit + 1).min(last)),
            Keysym::Up => popup.lit.map_or(last, |lit| lit.saturating_sub(1)),
            Keysym::Home => 0,
            Keysym::End => last,
            Keysym::Page_Down => (popup.lit.unwrap_or(0) + DROP_ROWS).min(last),
            Keysym::Page_Up => popup.lit.unwrap_or(0).saturating_sub(DROP_ROWS),
            Keysym::Escape | Keysym::F10 | Keysym::Tab => {
                self.popup = None;
                return Vec::new();
            }
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                return popup.lit.map_or_else(Vec::new, |lit| self.pick(lit));
            }
            Keysym::Left | Keysym::Right if self.is_title(popup.id) => {
                let ids = self.controls.iter().map(|control| control.id);
                let titles: Vec<Id> = ids.filter(|id| self.is_title(*id)).collect();
                let at = titles.iter().position(|id| *id == popup.id).unwrap_or_default();
                let step = if key == Keysym::Left { titles.len() - 1 } else { 1 };
                self.open(titles[(at + step) % titles.len()]);
                self.popup_key(Keysym::Down, None);
                return Vec::new();
            }
            _ => {
                let typed = self.typing(text);
                let found = match (&control.kind, typed) {
                    (Kind::Combo { items, .. }, Some(typed)) => {
                        next_with(items.iter().map(String::as_str), popup.lit, &typed)
                    }
                    _ => None,
                };
                match found {
                    Some(found) => found,
                    None => return Vec::new(),
                }
            }
        };
        let view = self.popup_rect(&control).height - 2.0 * margin;
        let top = lit as f32 * row;
        popup.lit = Some(lit);
        popup.offset = popup.offset.min(top).max(top + row - view).max(0.0);
        self.popup = Some(popup);
        Vec::new()
    }
}

/// Próximo elemento que empieza con lo que se tecleó, o que lo hace después de un paréntesis o una
/// barra, como las zonas horarias. Con una sola letra se busca después del elegido.
fn next_with<'a>(
    names: impl Iterator<Item = &'a str> + Clone,
    at: Option<usize>,
    wanted: &str,
) -> Option<usize> {
    if wanted.trim().is_empty() {
        return None;
    }
    let matching = |(_, name): &(usize, &str)| {
        let name = name.to_lowercase();
        let mut starts = std::iter::once(0).chain(name.match_indices([')', '/']).map(|(at, _)| at + 1));
        starts.any(|at| name[at..].trim_start().starts_with(wanted))
    };
    let single = usize::from(wanted.chars().count() == 1);
    let after = at.map_or(0, |at| at + single);
    let mut all = names.enumerate();
    let first = all.clone().find(matching);
    all.find(|item| item.0 >= after && matching(item))
        .or(first)
        .map(|(index, _)| index)
}

fn slider_value(rect: Rect, most: i32, x: f32) -> i32 {
    let part = (x - rect.x - 5.5) / (rect.width - 11.0).max(1.0);
    (part.clamp(0.0, 1.0) * most as f32).round() as i32
}

fn bar_part(y: f32, height: f32, offset: f32, (content, view): (f32, f32)) -> Part {
    let (from, size) = thumb(height, offset, content, view);
    if y < BAR {
        Part::Up
    } else if y >= height - BAR {
        Part::Down
    } else if y < from {
        Part::PageUp
    } else if y < from + size {
        Part::Thumb
    } else {
        Part::PageDown
    }
}

/// Corrimiento que deja la parte móvil en `y`.
fn bar_offset(y: f32, height: f32, (content, view): (f32, f32)) -> f32 {
    let (_, size) = thumb(height, 0.0, content, view);
    let room = (height - 2.0 * BAR - size).max(1.0);
    ((y - BAR) / room).clamp(0.0, 1.0) * (content - view).max(0.0)
}

fn bar_step(part: Part, offset: f32, (content, view): (f32, f32)) -> Option<f32> {
    let step = match part {
        Part::Up => -ROW,
        Part::Down => ROW,
        Part::PageUp => -view,
        Part::PageDown => view,
        _ => return None,
    };
    Some((offset + step).clamp(0.0, (content - view).max(0.0)))
}

/// Pone el cursor donde se hizo clic.
fn place_caret(field: &mut Field, password: bool, x: f32, view: f32, fonts: &mut Fonts) {
    let shown = if password { field.masked() } else { field.clone() };
    let shift = (field_width(fonts, shown.parts().0) + 1.0 - view).max(0.0);
    let x = x + shift;
    let letters: Vec<char> = shown.text().chars().collect();
    let mut at = 0;
    let mut last = 0.0;
    while at < letters.len() {
        let text: String = letters[..=at].iter().collect();
        let width = field_width(fonts, &text);
        if (last + width) / 2.0 > x {
            break;
        }
        last = width;
        at += 1;
    }
    field.edit(Edit::Home);
    for _ in 0..at {
        field.edit(Edit::Right);
    }
}
