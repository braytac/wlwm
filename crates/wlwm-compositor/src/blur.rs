//! Desenfoque de lo que hay detrás de la barra y los paneles.
//!
//! Lo que queda detrás se dibuja achicado en una textura propia, se desenfoca ahí y se muestra
//! agrandado. Solo se rehace cuando algo de eso cambió.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, Frame, Offscreen, Renderer, Texture,
            damage::OutputDamageTracker,
            element::{
                Element, Id, Kind, RenderElement,
                utils::{Relocate, RelocateRenderElement, RescaleRenderElement},
            },
            gles::{GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform},
            utils::CommitCounter,
        },
    },
    utils::{Buffer, Physical, Rectangle, Scale, Size, Transform, user_data::UserDataMap},
};

use crate::{render::Shown, shapes::programs};

/// Cuántos píxeles lógicos de la pantalla entran en uno de la textura.
const REDUCTION: f64 = 4.0;

/// Desenfoque detrás de una superficie. Vacío mientras no se usa, para no ocupar memoria.
#[derive(Default)]
pub struct Blur(Option<Behind>);

struct Behind {
    size: Size<i32, Physical>,
    scale: f64,
    tracker: OutputDamageTracker,
    /// La primera es la que se muestra.
    textures: [GlesTexture; 2],
    id: Id,
    commit: CommitCounter,
}

impl Behind {
    fn new(renderer: &mut GlesRenderer, size: Size<i32, Physical>, scale: f64) -> Result<Self, GlesError> {
        let whole = Size::<i32, Buffer>::from((size.w, size.h));
        let mut texture = || renderer.create_buffer(Fourcc::Abgr8888, whole);
        Ok(Self {
            size,
            scale,
            tracker: OutputDamageTracker::new(size, scale, Transform::Normal),
            textures: [texture()?, texture()?],
            id: Id::new(),
            commit: CommitCounter::default(),
        })
    }
}

impl Blur {
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// `elements`, que están detrás de `place`, desenfocados. `None` si la GPU no puede.
    pub fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        elements: &[Shown],
        background: Color32F,
        place: Rectangle<i32, Physical>,
        radius: f64,
        scale: f64,
    ) -> anyhow::Result<Option<Backdrop>> {
        let Some(programs) = programs(renderer) else {
            return Ok(None);
        };
        if place.is_empty() {
            return Ok(None);
        }
        let reduction = (REDUCTION * scale).round();
        let size = small(place.size, reduction);
        let mut behind = match self.0.take() {
            Some(behind) if behind.size == size && behind.scale == scale => behind,
            _ => Behind::new(renderer, size, scale)?,
        };
        let factor = Scale::from((
            f64::from(size.w) / f64::from(place.size.w),
            f64::from(size.h) / f64::from(place.size.h),
        ));
        let elements: Vec<_> = elements
            .iter()
            .map(|element| {
                let offset = place.loc.upscale(-1);
                let moved = RelocateRenderElement::from_element(element, offset, Relocate::Relative);
                RescaleRenderElement::from_element(moved, (0, 0).into(), factor)
            })
            .collect();
        if behind.tracker.damage_output(1, &elements)?.0.is_some() {
            let [first, second] = &mut behind.textures;
            let mut target = renderer.bind(first)?;
            let drawn = behind
                .tracker
                .render_output(renderer, &mut target, 0, &elements, background)?;
            drop(drawn);
            drop(target);
            let step = |x: i32, y: i32| [2.0 * x as f32 / size.w as f32, 2.0 * y as f32 / size.h as f32];
            pass(renderer, first, second, &programs.blur, size, step(1, 0))?;
            pass(renderer, second, first, &programs.blur, size, step(0, 1))?;
            behind.commit.increment();
        }
        let backdrop = Backdrop {
            id: behind.id.clone(),
            commit: behind.commit,
            texture: behind.textures[0].clone(),
            place,
            radius,
            program: programs.clip,
        };
        self.0 = Some(behind);
        Ok(Some(backdrop))
    }
}

fn small(size: Size<i32, Physical>, reduction: f64) -> Size<i32, Physical> {
    let side = |length: i32| (f64::from(length) / reduction).ceil().max(1.0) as i32;
    (side(size.w), side(size.h)).into()
}

fn pass(
    renderer: &mut GlesRenderer,
    from: &GlesTexture,
    to: &mut GlesTexture,
    program: &GlesTexProgram,
    size: Size<i32, Physical>,
    step: [f32; 2],
) -> Result<(), GlesError> {
    let whole = Rectangle::from_size(size);
    let mut target = renderer.bind(to)?;
    let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
    frame.render_texture_from_to(
        from,
        Rectangle::from_size(from.size()).to_f64(),
        whole,
        &[whole],
        &[],
        Transform::Normal,
        1.0,
        Some(program),
        &[Uniform::new("blur_step", step)],
    )?;
    // Los pasos que siguen usan el mismo contexto: la GPU ya los hace en orden.
    let _ = frame.finish()?;
    Ok(())
}

/// Lo desenfocado, en su lugar del monitor.
pub struct Backdrop {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    place: Rectangle<i32, Physical>,
    radius: f64,
    program: GlesTexProgram,
}

impl Element for Backdrop {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(self.texture.size()).to_f64()
    }

    fn geometry(&self, _: Scale<f64>) -> Rectangle<i32, Physical> {
        self.place
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl RenderElement<GlesRenderer> for Backdrop {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        _: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let (width, height) = (self.place.size.w as f32, self.place.size.h as f32);
        let uniforms = [
            Uniform::new("to_x", [width, 0.0, 0.0]),
            Uniform::new("to_y", [0.0, height, 0.0]),
            Uniform::new("clip_size", [width, height]),
            Uniform::new("clip_radius", self.radius as f32),
        ];
        frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            opaque_regions,
            Transform::Normal,
            1.0,
            Some(&self.program),
            &uniforms,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texture_is_small_but_never_empty() {
        assert_eq!(small((1920, 48).into(), 4.0), (480, 12).into());
        assert_eq!(small((1921, 2).into(), 4.0), (481, 1).into());
        assert_eq!(small((2400, 60).into(), 5.0), (480, 12).into());
    }
}
