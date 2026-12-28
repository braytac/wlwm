//! Arma la lista de lo que se ve en un monitor.

use std::{cell::RefCell, sync::Mutex};

use std::borrow::Cow;

use smithay::{
    backend::renderer::{
        Color32F,
        element::{
            AsRenderElements, Kind,
            memory::MemoryRenderBufferRenderElement,
            render_elements,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::{CropRenderElement, RescaleRenderElement},
        },
        gles::{GlesError, GlesRenderer, element::PixelShaderElement},
    },
    desktop::{LayerSurface, PopupManager, Window, layer_map_for_output},
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Physical, Point, Rectangle, Scale, Size},
    wayland::{compositor::with_states, seat::WaylandFocus, shell::wlr_layer::Layer},
};

use tracing::warn;
use wlwm_theme::{Color, Skin};
use wlwm_ui::{Canvas, Fonts, Label, Rect as Area};

use crate::{
    Wlwm,
    blur::{Backdrop, Blur},
    frame::Look,
    geometry::{FramePart, Layout, Rect, Trim, frame_rect, zone_rect},
    overview::{self, CLOSE, Overview, Target, Title, TitleLook},
    paint::{Picture, solid},
    preview::fit,
    shapes::{Clip, Clipped, Drawn, NO_COLOR, Plate},
    window,
};

/// Lado del ícono en las miniaturas.
const ICON: i32 = 16;

render_elements! {
    pub Element<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Clipped=Clipped,
    Plate=PixelShaderElement,
    Backdrop=Backdrop,
}

render_elements! {
    /// Lo que se ve en un monitor.
    pub Shown<=GlesRenderer>;
    Plain=Element,
    Small=RescaleRenderElement<Element>,
    /// Parte de un escritorio virtual en miniatura.
    Part=RescaleRenderElement<CropRenderElement<Element>>,
}

/// Dibuja un cursor con nombre. Lo implementa el backend que no tiene un escritorio debajo.
pub trait NamedCursor {
    fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        icon: smithay::input::pointer::CursorIcon,
        position: Point<f64, Physical>,
        scale: f64,
    ) -> Result<Vec<Element>, GlesError>;
}

/// Qué puntero se dibuja.
pub enum Cursor<'a> {
    /// Ninguno, en una captura que no lo quiere.
    Hidden,
    /// Solo el que dibuja un programa: los que tienen nombre los pone el escritorio de afuera.
    Client,
    All(&'a mut dyn NamedCursor),
}

struct View<'a> {
    renderer: &'a mut GlesRenderer,
    fonts: &'a mut wlwm_ui::Fonts,
    output: &'a Output,
    /// Rectángulo del monitor en el espacio de todos.
    rect: Rect,
    scale: f64,
    elements: Vec<Shown>,
    /// Superficies que desenfocan lo que tienen detrás, que empieza en ese lugar de `elements`.
    blurred: Vec<(usize, LayerSurface, Rect, i32)>,
}

/// Todo lo visible en `output`, de adelante hacia atrás.
pub fn elements(
    renderer: &mut GlesRenderer,
    state: &mut Wlwm,
    output: &Output,
    cursor: Cursor,
) -> Result<Vec<Shown>, GlesError> {
    let mut fonts = state
        .fonts
        .take()
        .unwrap_or_else(|| wlwm_ui::Fonts::new(&state.skin.fonts));
    let mut view = View {
        renderer,
        fonts: &mut fonts,
        output,
        rect: state.output_rect(output),
        scale: output.current_scale().fractional_scale(),
        elements: Vec::new(),
        blurred: Vec::new(),
    };
    let result = view.collect(state, cursor);
    view.blur(solid(state.skin.colors.desktop_background));
    let elements = view.elements;
    state.fonts = Some(fonts);
    result.map(|()| elements)
}

/// `window` entera, con su marco, en la esquina de un cuadro propio de `size`.
pub fn window_elements(
    renderer: &mut GlesRenderer,
    state: &mut Wlwm,
    window: &Window,
    output: &Output,
    size: Size<i32, Logical>,
) -> Result<Vec<Element>, GlesError> {
    let mut fonts = state
        .fonts
        .take()
        .unwrap_or_else(|| wlwm_ui::Fonts::new(&state.skin.fonts));
    let mut view = View {
        renderer,
        fonts: &mut fonts,
        output,
        rect: Rect::from_size(size),
        scale: output.current_scale().fractional_scale(),
        elements: Vec::new(),
        blurred: Vec::new(),
    };
    let content = state.content(window);
    let frame = frame_rect(content, state.shape(window).trim);
    let result = view.window(state, window, content.loc - frame.loc, content.size);
    state.fonts = Some(fonts);
    result
}

impl View<'_> {
    fn collect(&mut self, state: &mut Wlwm, cursor: Cursor) -> Result<(), GlesError> {
        self.pointer(state, cursor)?;
        if state.is_locked() {
            if let Some(surface) = state.protocols.lock.surface_on(self.output) {
                self.surface(surface, Point::default(), Kind::Unspecified);
            }
            return Ok(());
        }
        self.menu(state)?;
        self.snap_panel(state);
        self.overview(state)?;
        self.layers(state, Layer::Overlay)?;
        let covered = state.is_covered(self.output);
        if !covered {
            self.layers(state, Layer::Top)?;
        }
        self.windows(state)?;
        if covered {
            self.layers(state, Layer::Top)?;
        }
        self.layers(state, Layer::Bottom)?;
        self.layers(state, Layer::Background)
    }

    fn physical(&self, loc: Point<i32, Logical>) -> Point<i32, Physical> {
        (loc - self.rect.loc).to_physical_precise_round(self.scale)
    }

    fn pointer(&mut self, state: &Wlwm, cursor: Cursor) -> Result<(), GlesError> {
        let Some(pointer) = state.seat.get_pointer() else {
            return Ok(());
        };
        let named = match cursor {
            Cursor::Hidden => return Ok(()),
            Cursor::Client => None,
            Cursor::All(named) => Some(named),
        };
        let position = pointer.current_location() - self.rect.loc.to_f64();
        match state.cursor() {
            CursorImageStatus::Surface(surface) if surface.alive() => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<Mutex<CursorImageAttributes>>()
                        .and_then(|attributes| attributes.lock().ok().map(|a| a.hotspot))
                        .unwrap_or_default()
                });
                self.surface(&surface, position - hotspot.to_f64(), Kind::Cursor);
            }
            CursorImageStatus::Named(icon) => {
                if let Some(cursor) = named {
                    let position = position.to_physical(self.scale);
                    let elements = cursor.elements(self.renderer, icon, position, self.scale)?;
                    self.push(elements);
                }
            }
            _ => {}
        }
        if let Some(icon) = state.drag_icon.as_ref().filter(|icon| icon.alive()) {
            self.surface(icon, position, Kind::Unspecified);
        }
        Ok(())
    }

    fn surface(&mut self, surface: &WlSurface, position: Point<f64, Logical>, kind: Kind) {
        let scale = Scale::from(self.scale);
        let loc: Point<i32, Physical> = position.to_physical(scale).to_i32_round();
        let elements = render_elements_from_surface_tree(self.renderer, surface, loc, scale, 1.0, kind);
        self.push(elements.into_iter().map(Element::Surface));
    }

    fn menu(&mut self, state: &mut Wlwm) -> Result<(), GlesError> {
        let Some(menu) = &mut state.menu else {
            return Ok(());
        };
        let rect = menu.rect;
        if !rect.overlaps(self.rect) {
            return Ok(());
        }
        let loc = self.physical(rect.loc);
        let mut plate = Plate::new(self.local(rect), state.skin.radius.menu);
        plate.shadow = (state.skin.shadow.panel, state.skin.colors.shadow);
        let shadow = menu.shadow.element(self.renderer, plate, self.scale);
        if let Some(picture) = menu.picture(self.fonts, &state.skin, self.scale) {
            let element = picture.element(self.renderer, loc, Kind::Unspecified)?;
            self.push([Element::Memory(element)]);
        }
        self.push(shadow.map(Element::Plate));
        Ok(())
    }

    fn snap_panel(&mut self, state: &mut Wlwm) {
        let Some(panel) = &mut state.snap_panel else {
            return;
        };
        if !panel.rect.overlaps(self.rect) {
            return;
        }
        let (radius, colors) = (state.skin.radius, &state.skin.colors);
        let mut whole = Plate::new(self.local(panel.rect), radius.panel);
        whole.fill = colors.menu_background;
        whole.border = (1, colors.menu_border);
        whole.shadow = (state.skin.shadow.panel, colors.shadow);
        let mut plates: Vec<Plate> = panel
            .zones()
            .map(|(rect, selected)| {
                let mut plate = Plate::new(self.local(rect), radius.control);
                if selected {
                    plate.fill = colors.accent;
                } else {
                    plate.fill = colors.snap_zone;
                    plate.border = (1, colors.snap_zone_border);
                }
                plate
            })
            .collect();
        plates.push(whole);
        for (drawn, plate) in panel.plates.iter_mut().zip(plates) {
            let element = drawn.element(self.renderer, plate, self.scale);
            self.push(element.map(Element::Plate));
        }
    }

    /// En coordenadas de este monitor.
    fn local(&self, rect: Rect) -> Rect {
        Rect::new(rect.loc - self.rect.loc, rect.size)
    }

    fn push(&mut self, elements: impl IntoIterator<Item = Element>) {
        self.elements.extend(elements.into_iter().map(Shown::Plain));
    }

    fn layers(&mut self, state: &mut Wlwm, layer: Layer) -> Result<(), GlesError> {
        let map = layer_map_for_output(self.output);
        // Con `map` tomado, `state.usable` no volvería nunca.
        let free = map.non_exclusive_zone();
        for surface in map.layers_on(layer).rev() {
            let Some(rect) = map.layer_geometry(surface) else {
                continue;
            };
            let previews: Vec<_> = state
                .protocols
                .previews
                .on(surface.wl_surface())
                .cloned()
                .collect();
            for (window, slot) in previews {
                let slot = Rect::new(slot.loc + rect.loc + self.rect.loc, slot.size);
                self.miniature(state, &window, slot)?;
            }
            let loc = rect.loc.to_physical_precise_round(self.scale);
            let elements = AsRenderElements::<GlesRenderer>::render_elements::<Element>(
                surface,
                self.renderer,
                loc,
                Scale::from(self.scale),
                1.0,
            );
            let visible = !elements.is_empty();
            self.push(elements);
            self.mark_blurred(state, surface, rect, visible);
            if visible {
                self.layer_shadow(state, surface, rect, free);
            }
        }
        Ok(())
    }

    /// Anota la barra y los paneles, si van con desenfoque.
    fn mark_blurred(&mut self, state: &Wlwm, surface: &LayerSurface, rect: Rect, visible: bool) {
        let radius = match surface.namespace() {
            "wlwm-taskbar" => 0,
            "wlwm-panel" => state.skin.radius.panel,
            _ => return,
        };
        let settings = &state.config().appearance;
        if settings.transparency && settings.blur && visible {
            let mark = (self.elements.len(), surface.clone(), rect, radius);
            self.blurred.push(mark);
        } else if let Some(blur) = surface.user_data().get::<RefCell<Blur>>() {
            blur.borrow_mut().clear();
        }
    }

    /// Pone lo desenfocado en su lugar, de atrás hacia adelante: un panel puede tapar la barra.
    fn blur(&mut self, background: Color32F) {
        for (index, surface, rect, radius) in std::mem::take(&mut self.blurred).into_iter().rev() {
            let blur = surface.user_data().get_or_insert(RefCell::<Blur>::default);
            let backdrop = blur.borrow_mut().element(
                self.renderer,
                &self.elements[index..],
                background,
                rect.to_physical_precise_round(self.scale),
                f64::from(radius) * self.scale,
                self.scale,
            );
            match backdrop {
                Ok(Some(backdrop)) => self
                    .elements
                    .insert(index, Shown::Plain(Element::Backdrop(backdrop))),
                Ok(None) => {}
                // Queda translúcido, sin desenfocar.
                Err(error) => warn!(%error, "no se pudo desenfocar"),
            }
        }
    }

    /// Los paneles de wlwm van con sombra. Los de otros programas traen la suya, si quieren.
    fn layer_shadow(&mut self, state: &Wlwm, surface: &LayerSurface, rect: Rect, free: Rect) {
        let radius = match surface.namespace() {
            "wlwm-panel" => state.skin.radius.panel,
            "wlwm-menu" => state.skin.radius.menu,
            "wlwm-tip" => state.skin.radius.control,
            _ => return,
        };
        let mut plate = Plate::new(rect, radius);
        plate.shadow = (state.skin.shadow.panel, state.skin.colors.shadow);
        // No oscurece la barra en la que se apoya.
        plate.limit = Some(free);
        let drawn = surface.user_data().get_or_insert(RefCell::<Drawn>::default);
        let shadow = drawn.borrow_mut().element(self.renderer, plate, self.scale);
        self.push(shadow.map(Element::Plate));
    }

    /// Una ventana con su marco y el contenido en `loc`, en el espacio de todos los monitores.
    fn window(
        &mut self,
        state: &mut Wlwm,
        window: &Window,
        loc: Point<i32, Logical>,
        size: Size<i32, Logical>,
    ) -> Result<Vec<Element>, GlesError> {
        let origin = self.physical(loc - window.geometry().loc);
        let shape = state.shape(window);
        let floating = window::data(window).layout.get() == Layout::Floating;
        let radius = if floating { state.skin.radius.window } else { 0 };
        let corners = (radius, state.skin.radius.window_square_bottom);
        let frame = frame_rect(Rect::new(loc - self.rect.loc, size), shape.trim);
        let mut elements = self.contents(window, origin, frame, shape.trim, corners);
        let hovered = match &state.hovered {
            Some((w, FramePart::Button(button))) if w == window => Some(*button),
            _ => None,
        };
        let (title, app_id) = window::names(window);
        // Los diálogos no llevan ícono.
        let icon = if shape.minimizable && shape.trim.title > 0 && state.skin.window.icon_size > 0 {
            state.icon(&app_id, state.skin.window.icon_size, self.scale)
        } else {
            None
        };
        let look = Look {
            title,
            icon,
            active: state.focused() == Some(window),
            hovered,
            shape,
            maximized: window::data(window).layout.get() == Layout::Maximized,
            floating,
            radius,
        };
        elements.extend(window::data(window).frame.borrow_mut().elements(
            self.renderer,
            self.fonts,
            &state.skin,
            Rect::new(loc - self.rect.loc, size),
            self.scale,
            look,
        )?);
        Ok(elements)
    }

    /// Lo que dibujó el cliente, con sus menús. Si el marco es del compositor, sigue sus esquinas.
    fn contents(
        &mut self,
        window: &Window,
        origin: Point<i32, Physical>,
        frame: Rect,
        trim: Trim,
        (radius, square_bottom): (i32, bool),
    ) -> Vec<Element> {
        let Some(surface) = window.wl_surface().map(Cow::into_owned) else {
            return Vec::new();
        };
        let scale = Scale::from(self.scale);
        let mut elements = Vec::new();
        for (popup, offset) in PopupManager::popups_for_surface(&surface) {
            let offset = window.geometry().loc + offset - popup.geometry().loc;
            let loc = origin + offset.to_physical_precise_round(scale);
            let kind = Kind::Unspecified;
            let popup =
                render_elements_from_surface_tree(self.renderer, popup.wl_surface(), loc, scale, 1.0, kind);
            elements.extend(popup.into_iter().map(Element::Surface));
        }
        let border = trim.border;
        let inside = Rect::new(
            frame.loc + Point::from((border, border)),
            (frame.size.w - 2 * border, frame.size.h - 2 * border).into(),
        );
        // El título, que va arriba, ya está recortado: con las esquinas de abajo rectas no hay más.
        let radius = if square_bottom {
            0
        } else {
            (radius - border).max(0)
        };
        let clip = Clip::new(inside, radius, self.scale);
        let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
            render_elements_from_surface_tree(self.renderer, &surface, origin, scale, 1.0, Kind::Unspecified);
        for element in tree {
            elements.push(if trim == Trim::NONE {
                Element::Surface(element)
            } else {
                clip.apply(element, self.renderer)
            });
        }
        elements
    }

    fn windows(&mut self, state: &mut Wlwm) -> Result<(), GlesError> {
        let mut snap = state.snap.clone().filter(|(output, _)| output == self.output);
        let windows: Vec<Window> = state.space.elements().rev().cloned().collect();
        for window in windows {
            let Some(content) = state.space.element_geometry(&window) else {
                continue;
            };
            let elements = self.window(state, &window, content.loc, content.size)?;
            self.push(elements);

            // La vista previa va justo detrás de la ventana que se arrastra, la de adelante.
            if let Some((_, layout)) = snap.take() {
                self.snap_preview(state, layout);
            }
        }
        Ok(())
    }

    /// Una ventana entera, achicada para entrar en `slot`.
    fn miniature(&mut self, state: &mut Wlwm, window: &Window, slot: Rect) -> Result<(), GlesError> {
        let content = state.content(window);
        let trim = state.shape(window).trim;
        let frame = frame_rect(content, trim);
        let (scale, place) = fit((frame.size.w, frame.size.h), slot);
        let loc = place.loc + (content.loc - frame.loc);
        let origin = self.physical(place.loc);
        let elements = self.window(state, window, loc, content.size)?;
        self.elements.extend(
            elements
                .into_iter()
                .map(|element| Shown::Small(RescaleRenderElement::from_element(element, origin, scale))),
        );
        Ok(())
    }

    /// Un escritorio virtual entero, con sus ventanas, dentro de `rect`.
    fn desktop(&mut self, state: &mut Wlwm, desktop: usize, rect: Rect) -> Result<(), GlesError> {
        let scale = f64::from(rect.size.h) / f64::from(self.rect.size.h.max(1));
        // El punto que queda quieto al achicar el monitor hasta `rect`.
        let corner = self.physical(rect.loc).to_f64();
        let still = |value: f64| (value / (1.0 - scale)).round() as i32;
        let origin = Point::from((still(corner.x), still(corner.y)));
        let screen = Rectangle::from_size(self.rect.size.to_physical_precise_round(self.scale));
        let windows: Vec<Window> = state
            .recent
            .iter()
            .filter(|w| {
                let saved = window::data(w);
                saved.desktop.get() == desktop
                    && !saved.minimized.get()
                    && state.output_of(w).as_ref() == Some(self.output)
            })
            .cloned()
            .collect();
        for window in windows {
            let content = state.content(&window);
            let elements = self.window(state, &window, content.loc, content.size)?;
            self.elements.extend(
                elements
                    .into_iter()
                    .filter_map(|element| CropRenderElement::from_element(element, self.scale, screen))
                    .map(|element| Shown::Part(RescaleRenderElement::from_element(element, origin, scale))),
            );
        }
        self.block(rect, state.skin.colors.desktop_background);
        Ok(())
    }

    /// Rectángulo de un color, con las esquinas de los controles de la skin.
    fn rounded(&mut self, state: &Wlwm, rect: Rect, fill: Color, border: (i32, Color)) {
        let mut plate = Plate::new(self.local(rect), state.skin.radius.panel);
        (plate.fill, plate.border) = (fill, border);
        if plate.radius > 0
            && let Some(element) = Drawn::default().element(self.renderer, plate, self.scale)
        {
            return self.push([Element::Plate(element)]);
        }
        if border.0 > 0 {
            self.outline(rect, border.0, border.1);
        }
        if fill.a > 0 {
            self.block(rect, fill);
        }
    }

    /// Rectángulo de un color.
    fn block(&mut self, rect: Rect, color: Color) {
        let buffer = SolidColorBuffer::new(rect.size, solid(color));
        let loc = self.physical(rect.loc);
        self.push([Element::Solid(SolidColorRenderElement::from_buffer(
            &buffer,
            loc,
            self.scale,
            1.0,
            Kind::Unspecified,
        ))]);
    }

    fn outline(&mut self, rect: Rect, width: i32, color: Color) {
        let Rect { loc, size } = rect;
        let sides = [
            (loc, (size.w, width)),
            ((loc.x, loc.y + size.h - width).into(), (size.w, width)),
            ((loc.x, loc.y + width).into(), (width, size.h - 2 * width)),
            (
                (loc.x + size.w - width, loc.y + width).into(),
                (width, size.h - 2 * width),
            ),
        ];
        for (loc, size) in sides {
            self.block(Rect::new(loc, size.into()), color);
        }
    }

    /// Alt+Tab o la vista de tareas.
    fn overview(&mut self, state: &mut Wlwm) -> Result<(), GlesError> {
        let Some(mut overview) = state.overview.take_if(|overview| overview.output == *self.output) else {
            return Ok(());
        };
        let result = self.draw_overview(state, &mut overview);
        state.overview = Some(overview);
        result
    }

    fn draw_overview(&mut self, state: &mut Wlwm, overview: &mut Overview) -> Result<(), GlesError> {
        let colors = state.skin.colors;
        let metrics = state.skin.overview;
        let count = overview.windows.len();
        for index in 0..count {
            let (window, card) = (overview.windows[index].clone(), overview.cards[index]);
            let (title, app_id) = window::names(&window);
            let over = match overview.hovered {
                Some(Target::Card(hovered)) if hovered == index => Some(false),
                Some(Target::Close(hovered)) if hovered == index => Some(true),
                _ => None,
            };
            let look = TitleLook {
                text: title,
                icon: state.icon(&app_id, ICON, self.scale),
                width: card.rect.size.w,
                scale: self.scale,
                close: over.filter(|_| overview.kind == overview::Kind::TaskView),
            };
            self.title(state, &mut overview.titles[index], look, card.rect.loc)?;
            if index == overview.selected {
                self.rounded(state, card.rect, NO_COLOR, (2, colors.overview_selected));
            }
            self.miniature(state, &window, card.image)?;
            if over.is_some() {
                self.rounded(state, card.rect, colors.overview_hover, (0, NO_COLOR));
            }
        }
        if overview.kind == overview::Kind::TaskView {
            let scale = self.scale;
            let label = |text: String, width| TitleLook {
                text,
                icon: None,
                width,
                scale,
                close: None,
            };
            let up = Point::from((0, metrics.title_height));
            let new = overview.new_desktop;
            let text = label(state.texts.overview.new_desktop.clone(), new.size.w);
            let last = overview.titles.len() - 1;
            self.title(state, &mut overview.titles[last], text, new.loc - up)?;
            self.plus(new, colors.overview_text);
            let over = overview.hovered == Some(Target::NewDesktop);
            self.block(new, colors.overview_hover);
            if over {
                self.block(new, colors.overview_hover);
            }
            for index in 0..overview.desktops.len() {
                let rect = overview.desktops[index];
                let name = state
                    .texts
                    .overview
                    .desktop
                    .replace("{}", &(index + 1).to_string());
                let text = label(name, rect.size.w);
                self.title(state, &mut overview.titles[count + index], text, rect.loc - up)?;
                if index == state.desktop {
                    self.outline(rect, 2, colors.overview_selected);
                } else if overview.hovered == Some(Target::Desktop(index)) {
                    self.block(rect, colors.overview_hover);
                }
                self.desktop(state, index, rect)?;
            }
        }
        self.block(overview.panel, colors.overview_background);
        Ok(())
    }

    fn plus(&mut self, rect: Rect, color: Color) {
        let middle = rect.loc + Point::from((rect.size.w / 2, rect.size.h / 2));
        self.block(Rect::new(middle - Point::from((10, 0)), (21, 1).into()), color);
        self.block(Rect::new(middle - Point::from((0, 10)), (1, 21).into()), color);
    }

    /// Texto de una miniatura, dibujado una sola vez mientras no cambie.
    fn title(
        &mut self,
        state: &Wlwm,
        title: &mut Option<Title>,
        look: TitleLook,
        loc: Point<i32, Logical>,
    ) -> Result<(), GlesError> {
        if title.as_ref().is_none_or(|title| title.look != look) {
            *title = draw_title(self.fonts, &state.skin, &look).map(|picture| Title { look, picture });
        }
        if let Some(title) = title {
            let loc = self.physical(loc);
            let element = title.picture.element(self.renderer, loc, Kind::Unspecified)?;
            self.push([Element::Memory(element)]);
        }
        Ok(())
    }

    fn snap_preview(&mut self, state: &Wlwm, layout: Layout) {
        let area = state.usable(Some(self.output));
        let rect = match layout {
            Layout::Snapped(zone) => zone_rect(area, zone),
            _ => area,
        };
        self.rounded(state, rect, state.skin.colors.snap_preview, (0, NO_COLOR));
    }
}

fn draw_title(fonts: &mut Fonts, skin: &Skin, look: &TitleLook) -> Option<Picture> {
    let height = skin.overview.title_height;
    let mut canvas = Canvas::new(look.width, height, look.scale)?;
    let (tall, mut left) = (height as f32, skin.overview.padding as f32);
    let mut right = look.width as f32 - left;
    if let Some(icon) = &look.icon {
        let size = ICON as f32;
        canvas.image(Area::new(left, (tall - size) / 2.0, size, size), icon);
        left += size + 8.0;
    }
    if let Some(over) = look.close {
        let side = CLOSE as f32;
        right = look.width as f32 - side;
        let color = if over {
            canvas.fill(Area::new(right, 0.0, side, side), skin.colors.close_button_hover);
            skin.colors.close_button_glyph_hover
        } else {
            skin.colors.overview_text
        };
        let (l, t, r, b) = (right + 11.0, 11.0, right + 20.0, 20.0);
        canvas.lines(&[[l, t, r, b], [r, t, l, b]], 1.0, color);
    }
    let label = Label::new(look.text.as_str(), skin.colors.overview_text);
    canvas.text(fonts, Area::new(left, 0.0, (right - left).max(0.0), tall), &label);
    Some(Picture::from_canvas(&canvas, (look.width, height).into()))
}
