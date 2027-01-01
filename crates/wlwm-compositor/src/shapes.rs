//! Esquinas redondeadas y sombras, que dibuja la GPU.

use smithay::{
    backend::renderer::{
        Texture,
        element::{
            Element, Id, Kind, RenderElement, UnderlyingStorage,
            surface::{WaylandSurfaceRenderElement, WaylandSurfaceTexture},
        },
        gles::{
            GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, Uniform, UniformName,
            UniformType, element::PixelShaderElement,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform, user_data::UserDataMap},
};
use tracing::{error, warn};
use wlwm_theme::{Color, Shadow};

use crate::{geometry::Rect, render};

#[derive(Clone)]
pub struct Programs {
    plate: GlesPixelProgram,
    pub clip: GlesTexProgram,
    pub blur: GlesTexProgram,
}

/// Se compilan una vez por renderizador. `None` si el controlador no pudo: quedan esquinas rectas,
/// sin sombras ni desenfoque.
pub fn programs(renderer: &mut GlesRenderer) -> Option<Programs> {
    if let Some(programs) = renderer.egl_context().user_data().get::<Option<Programs>>() {
        return programs.clone();
    }
    let programs = compile(renderer)
        .inspect_err(|error| error!(%error, "sin sombras, esquinas redondeadas ni desenfoque"))
        .ok();
    release_compiler(renderer);
    let data = renderer.egl_context().user_data();
    data.insert_if_missing(|| programs.clone());
    programs
}

/// Estos son los últimos sombreadores que se compilan: los de smithay se compilan al crear el renderizador.
/// Mesa guarda unos 8 MB para compilar más. Si hiciera falta, los vuelve a pedir.
fn release_compiler(renderer: &mut GlesRenderer) {
    // SAFETY: con el contexto activo, no cambia nada de lo ya compilado.
    let released = renderer.with_context(|gl| unsafe { gl.ReleaseShaderCompiler() });
    if let Err(error) = released {
        warn!(%error, "no se pudo soltar el compilador de sombreadores");
    }
    wlwm_ui::memory::trim();
}

fn compile(renderer: &mut GlesRenderer) -> Result<Programs, GlesError> {
    use UniformType::{_1f, _2f, _3f, _4f};
    let names = |list: &[(&'static str, UniformType)]| -> Vec<UniformName<'static>> {
        list.iter()
            .map(|(name, kind)| UniformName::new(*name, *kind))
            .collect()
    };
    let plate = names(&[
        ("area", _2f),
        ("outer", _4f),
        ("inner", _4f),
        ("radii", _4f),
        ("outline_width", _1f),
        ("outline_color", _4f),
        ("shadow", _2f),
        ("fill_color", _4f),
        ("border_color", _4f),
        ("shadow_color", _4f),
    ]);
    let clip = names(&[
        ("to_x", _3f),
        ("to_y", _3f),
        ("clip_size", _2f),
        ("clip_radius", _1f),
    ]);
    Ok(Programs {
        plate: renderer.compile_custom_pixel_shader(include_str!("shaders/plate.frag"), &plate)?,
        clip: renderer.compile_custom_texture_shader(include_str!("shaders/clip.frag"), &clip)?,
        blur: renderer.compile_custom_texture_shader(
            include_str!("shaders/blur.frag"),
            &names(&[("blur_step", _2f)]),
        )?,
    })
}

/// Rectángulo con relleno, borde y sombra. `rect` va en coordenadas del monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plate {
    pub rect: Rect,
    pub radius: i32,
    /// Rectas las esquinas de abajo.
    pub square_bottom: bool,
    pub fill: Color,
    pub border: (i32, Color),
    /// Línea de un píxel lógico encima del borde, en el contorno.
    pub outline: Color,
    pub shadow: (Shadow, Color),
    /// Lo que quede afuera no se dibuja.
    pub limit: Option<Rect>,
}

pub const NO_COLOR: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0,
};

impl Plate {
    pub fn new(rect: Rect, radius: i32) -> Self {
        Self {
            rect,
            radius,
            square_bottom: false,
            fill: NO_COLOR,
            border: (0, NO_COLOR),
            outline: NO_COLOR,
            shadow: (Shadow { size: 0, offset: 0 }, NO_COLOR),
            limit: None,
        }
    }

    /// Lo que ocupa con su sombra.
    fn area(&self) -> Rect {
        let Shadow { size, offset } = self.shadow.0;
        let mut area = self.rect;
        area.loc -= (size, (size - offset).max(0)).into();
        area.size += (2 * size, (size - offset).max(0) + size + offset).into();
        match self.limit {
            Some(limit) => area.intersection(limit).unwrap_or_default(),
            None => area,
        }
    }

    fn uniforms(&self, scale: f64) -> Vec<Uniform<'static>> {
        let area: Rectangle<i32, Physical> = self.area().to_physical_precise_round(scale);
        // Los bordes caen en píxeles enteros: con escalas como 1,25 se verían borrosos.
        let part = |rect: Rect| {
            let rect: Rectangle<i32, Physical> = rect.to_physical_precise_round(scale);
            let loc = rect.loc - area.loc;
            [loc.x, loc.y, rect.size.w, rect.size.h].map(|value| value as f32)
        };
        let width = self.border.0;
        let mut inner = self.rect;
        inner.loc += (width, width).into();
        inner.size.w = (inner.size.w - 2 * width).max(0);
        inner.size.h = (inner.size.h - 2 * width).max(0);
        let pixels = |length: i32| (f64::from(length) * scale) as f32;
        let Shadow { size, offset } = self.shadow.0;
        let (outer, inner_radius) = (pixels(self.radius), pixels((self.radius - width).max(0)));
        let radii = if self.square_bottom {
            [outer, 0.0, inner_radius, 0.0]
        } else {
            [outer, outer, inner_radius, inner_radius]
        };
        vec![
            Uniform::new("area", [area.size.w as f32, area.size.h as f32]),
            Uniform::new("outer", part(self.rect)),
            Uniform::new("inner", part(inner)),
            Uniform::new("radii", radii),
            Uniform::new("outline_width", pixels(1).round().max(1.0)),
            Uniform::new("outline_color", self.outline.premultiplied()),
            Uniform::new("shadow", [pixels(size), pixels(offset)]),
            Uniform::new("fill_color", self.fill.premultiplied()),
            Uniform::new("border_color", self.border.1.premultiplied()),
            Uniform::new("shadow_color", self.shadow.1.premultiplied()),
        ]
    }
}

/// Recuerda lo último que dibujó, para que solo se vuelva a pintar lo que cambia.
#[derive(Default)]
pub struct Drawn(Option<(Plate, f64, PixelShaderElement)>);

impl Drawn {
    /// `None` si no se puede dibujar o no hay nada que ver.
    pub fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        plate: Plate,
        scale: f64,
    ) -> Option<PixelShaderElement> {
        let program = programs(renderer)?.plate;
        let area = plate.area();
        if area.is_empty() {
            return None;
        }
        match &mut self.0 {
            Some((last, last_scale, element)) => {
                if *last != plate || *last_scale != scale {
                    // Al mover una ventana entera, en general solo cambia el lugar.
                    if last.uniforms(*last_scale) != plate.uniforms(scale) {
                        element.update_uniforms(plate.uniforms(scale));
                    }
                    element.resize(area, None);
                    (*last, *last_scale) = (plate, scale);
                }
                Some(element.clone())
            }
            None => {
                let uniforms = plate.uniforms(scale);
                let element = PixelShaderElement::new(program, area, None, 1.0, uniforms, Kind::Unspecified);
                self.0 = Some((plate, scale, element.clone()));
                Some(element)
            }
        }
    }
}

/// Forma a la que se recorta una ventana, en píxeles del monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    rect: Rectangle<i32, Physical>,
    radius: f64,
}

impl Clip {
    pub fn new(rect: Rect, radius: i32, scale: f64) -> Self {
        Self {
            rect: rect.to_physical_precise_round(scale),
            radius: f64::from(radius) * scale,
        }
    }

    /// Recorta una superficie, o la deja como está si no toca ninguna esquina.
    pub fn apply(self, inner: Inner, renderer: &mut GlesRenderer) -> render::Element {
        let geometry = inner.geometry(1.0.into());
        let textured = matches!(inner.texture(), WaylandSurfaceTexture::Texture(_));
        let touches = self.corners().iter().any(|corner| corner.overlaps(geometry));
        match programs(renderer).filter(|_| self.radius > 0.0 && textured && touches) {
            Some(programs) => render::Element::Clipped(Clipped {
                inner,
                clip: self,
                program: programs.clip,
            }),
            None => render::Element::Surface(inner),
        }
    }

    /// Las cuatro esquinas, que no son opacas.
    fn corners(&self) -> [Rectangle<i32, Physical>; 4] {
        let side = self.radius.ceil() as i32;
        let far = self.rect.loc + self.rect.size.to_point() - Point::from((side, side));
        let near = self.rect.loc;
        [(near.x, near.y), (far.x, near.y), (near.x, far.y), (far.x, far.y)]
            .map(|loc| Rectangle::new(loc.into(), (side, side).into()))
    }
}

type Inner = WaylandSurfaceRenderElement<GlesRenderer>;

/// Superficie de un cliente recortada con esquinas redondeadas.
pub struct Clipped {
    inner: Inner,
    clip: Clip,
    program: GlesTexProgram,
}

impl Clipped {
    /// Coeficientes que llevan un punto de la textura, de 0 a 1, a su lugar dentro del recorte.
    fn uniforms(&self, texture: Size<i32, Buffer>, inverted: bool) -> Vec<Uniform<'static>> {
        let place = self.inner.geometry(1.0.into());
        let to_clip = |x: f64, y: f64| {
            let y = if inverted { 1.0 - y } else { y };
            let part = across(self.inner.src(), texture, self.inner.transform(), (x, y));
            (
                part.0 * f64::from(place.size.w) + f64::from(place.loc.x - self.clip.rect.loc.x),
                part.1 * f64::from(place.size.h) + f64::from(place.loc.y - self.clip.rect.loc.y),
            )
        };
        let (zero, right, down) = (to_clip(0.0, 0.0), to_clip(1.0, 0.0), to_clip(0.0, 1.0));
        let line = |zero: f64, right: f64, down: f64| [right - zero, down - zero, zero].map(|v| v as f32);
        let size = self.clip.rect.size;
        vec![
            Uniform::new("to_x", line(zero.0, right.0, down.0)),
            Uniform::new("to_y", line(zero.1, right.1, down.1)),
            Uniform::new("clip_size", [size.w as f32, size.h as f32]),
            Uniform::new("clip_radius", self.clip.radius as f32),
        ]
    }
}

/// Dónde cae, dentro de la superficie que muestra `src`, un punto de su textura. Todo de 0 a 1.
fn across(
    src: Rectangle<f64, Buffer>,
    texture: Size<i32, Buffer>,
    transform: Transform,
    (x, y): (f64, f64),
) -> (f64, f64) {
    let part = Point::<f64, Buffer>::from((
        (x * f64::from(texture.w) - src.loc.x) / src.size.w,
        (y * f64::from(texture.h) - src.loc.y) / src.size.h,
    ));
    let unit = Size::<f64, Buffer>::from((1.0, 1.0));
    let point: Point<f64, Logical> = part.to_logical(1.0, transform, &unit);
    (point.x, point.y)
}

impl Element for Clipped {
    fn id(&self) -> &Id {
        self.inner.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }

    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        let loc = self.inner.geometry(scale).loc;
        let corners = self.clip.corners().map(|corner| {
            let mut corner = corner;
            corner.loc -= loc;
            corner
        });
        let opaque = self.inner.opaque_regions(scale);
        Rectangle::subtract_rects_many(opaque.iter().copied(), corners)
            .into_iter()
            .collect()
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl RenderElement<GlesRenderer> for Clipped {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        if let WaylandSurfaceTexture::Texture(texture) = self.inner.texture() {
            let uniforms = self.uniforms(texture.size(), texture.is_y_inverted());
            frame.override_default_tex_program(self.program.clone(), uniforms);
        }
        let result = self.inner.draw(frame, src, dst, damage, opaque_regions, cache);
        frame.clear_tex_program_override();
        result
    }

    /// Mostrarla directo en un plano de la pantalla la dejaría con esquinas rectas.
    fn underlying_storage(&self, _: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_covers_its_shadow() {
        let mut plate = Plate::new(Rect::new((100, 50).into(), (200, 80).into()), 8);
        assert_eq!(plate.area(), plate.rect);
        plate.shadow.0 = Shadow { size: 20, offset: 5 };
        assert_eq!(plate.area(), Rect::new((80, 35).into(), (240, 120).into()));
        plate.limit = Some(Rect::new((0, 0).into(), (1000, 130).into()));
        assert_eq!(plate.area(), Rect::new((80, 35).into(), (240, 95).into()));
        plate.limit = Some(Rect::new((900, 0).into(), (10, 10).into()));
        assert!(plate.area().is_empty());
    }

    #[test]
    fn texture_points_follow_the_crop_and_the_rotation() {
        let src = Rectangle::new((10.0, 0.0).into(), (50.0, 100.0).into());
        let at = |transform, x, y| across(src, (100, 200).into(), transform, (x, y));
        assert_eq!(at(Transform::Normal, 0.1, 0.0), (0.0, 0.0));
        assert_eq!(at(Transform::Normal, 0.6, 0.5), (1.0, 1.0));
        assert_eq!(at(Transform::_180, 0.1, 0.0), (1.0, 1.0));
        assert_eq!(at(Transform::Flipped, 0.1, 0.0), (1.0, 0.0));
        // Girada un cuarto, la esquina de la textura cae en otra esquina de la ventana.
        let turned = at(Transform::_90, 0.1, 0.0);
        assert!([(1.0, 0.0), (0.0, 1.0)].contains(&turned), "{turned:?}");
    }
}
