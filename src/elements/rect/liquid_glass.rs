use crate::lib::tileink::{BlurSampling, RectLiquidGlass};
use crate::rendering::backend::{Canvas, Filter, PaintColor};
use crate::utils::brush::{to_tileink_brush, transparent_tileink_brush};
use crate::utils::color::Color;

use super::{RectGeometry, RectProps, border_has_paint, build_background_brush};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LiquidGlassExtraData {
    pub bounds: [f32; 4],
    pub border_radius: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiquidGlass {
    pub blur_radius: u32,
    pub blur_sampling: BlurSampling,
    pub blur_edge: bool,
    pub tint: Color,
    pub refraction_thickness: f32,
    pub refraction_factor: f32,
    pub refraction_dispersion: f32,
    pub fresnel_range: f32,
    pub fresnel_hardness: f32,
    pub fresnel_factor: f32,
    pub glare_range: f32,
    pub glare_hardness: f32,
    pub glare_convergence: f32,
    pub glare_opposite_factor: f32,
    pub glare_factor: f32,
    pub glare_angle: f32,
}

impl Default for LiquidGlass {
    fn default() -> Self {
        Self {
            blur_radius: 1,
            blur_sampling: BlurSampling::default(),
            blur_edge: true,
            tint: Color::rgba(255, 255, 255, 0.0),
            refraction_thickness: 20.0,
            refraction_factor: 1.4,
            refraction_dispersion: 7.0,
            fresnel_range: 30.0,
            fresnel_hardness: 20.0,
            fresnel_factor: 20.0,
            glare_range: 30.0,
            glare_hardness: 20.0,
            glare_convergence: 50.0,
            glare_opposite_factor: 80.0,
            glare_factor: 90.0,
            glare_angle: -45.0_f32.to_radians(),
        }
    }
}

impl LiquidGlass {
    pub(crate) fn to_filter(self) -> RectLiquidGlass {
        RectLiquidGlass {
            blur_radius: self.blur_radius,
            blur_sampling: self.blur_sampling,
            blur_edge: self.blur_edge,
            tint: PaintColor::from_rgba8(self.tint.r, self.tint.g, self.tint.b, self.tint.a),
            refraction_thickness: self.refraction_thickness,
            refraction_factor: self.refraction_factor,
            refraction_dispersion: self.refraction_dispersion,
            fresnel_range: self.fresnel_range,
            fresnel_hardness: self.fresnel_hardness,
            fresnel_factor: self.fresnel_factor,
            glare_range: self.glare_range,
            glare_hardness: self.glare_hardness,
            glare_convergence: self.glare_convergence,
            glare_opposite_factor: self.glare_opposite_factor,
            glare_factor: self.glare_factor,
            glare_angle: self.glare_angle,
        }
    }
}

pub(crate) fn draw_liquid_glass(
    props: &RectProps,
    scene: &mut Canvas,
    geometry: &RectGeometry,
    pattern: Option<&super::border::Pattern>,
) -> crate::errors::Result<()> {
    if !props.liquid_glass_enabled {
        return Ok(());
    }
    let liquid_glass = props.liquid_glass.get();

    let bg_brush = build_background_brush(
        props,
        geometry.x,
        geometry.y,
        geometry.width,
        geometry.height,
    )?
    .unwrap_or_else(transparent_tileink_brush);
    let border_brush = if geometry.has_border() && border_has_paint(props) {
        Some(to_tileink_brush(
            &props.border_color.get(),
            geometry.x,
            geometry.y,
            geometry.width,
            geometry.height,
        )?)
    } else {
        None
    };
    scene.push_backdrop_layer(
        Filter::RectLiquidGlass(liquid_glass.to_filter()),
        geometry.corners.region(geometry.rect),
    );
    if let Some(radius) = geometry.corners.circular() {
        scene.push_rect(geometry.rect, super::tileink_radius(radius), bg_brush);
    } else {
        scene.push_path(
            geometry.corners.path(geometry.rect),
            bg_brush,
            crate::rendering::backend::kurbo::Affine::IDENTITY,
            crate::rendering::backend::FillRule::NonZero,
            crate::rendering::backend::RENDER_TOLERANCE,
        );
    }
    if let Some(brush) = border_brush {
        super::draw_projected_border(
            scene,
            geometry.rect,
            geometry.corners,
            geometry.border_widths,
            pattern,
            brush,
        );
    }
    scene.pop_layer();
    Ok(())
}
