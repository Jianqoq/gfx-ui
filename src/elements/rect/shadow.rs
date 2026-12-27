mod outer;
pub(crate) mod stack;
#[cfg(test)]
mod stack_tests;

use crate::Brush;
use crate::rendering::backend::{
    Brush as TileinkBrush, Canvas, ShadowOptions, kurbo::Rect as KurboRect,
};
use crate::utils::brush::{brush_solid_color, to_tileink_brush};
use crate::utils::color::Color;

use super::{BorderRadius, RectProps, resolved_border_radius, tileink_radius};

/// The silhouette and blur rule applied by a rectangle shadow.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RectShadowKind {
    /// Fast analytic drop shadow, including the caster's interior.
    #[default]
    Drop,
    /// Gaussian outer box shadow with a background-aware knockout.
    Outer,
}

/// Shadow geometry. Color is supplied separately via [`super::Rect::shadow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    /// Gaussian sigma for outer shadows; analytic falloff length for drop shadows.
    pub std_dev: f32,
    pub kind: RectShadowKind,
    pub spread: f32,
    pub radius: Option<f32>,
    /// Overall shadow opacity in `0..1`. Solid brush alpha is multiplied by this.
    pub strength: f32,
}

/// One CSS-style shadow layer. Lists are authored front-to-back, independently colored.
#[derive(Clone, Debug, PartialEq)]
pub struct RectShadowLayer {
    pub shadow: RectShadow,
    pub color: Brush,
}
impl RectShadowLayer {
    pub fn new(shadow: RectShadow, color: impl Into<Brush>) -> Self {
        Self {
            shadow,
            color: color.into(),
        }
    }
}

impl RectShadow {
    pub fn new(offset_x: f32, offset_y: f32, std_dev: f32) -> Self {
        Self {
            offset_x,
            offset_y,
            std_dev,
            kind: RectShadowKind::Drop,
            spread: 0.0,
            radius: None,
            strength: 1.0,
        }
    }

    /// Use CSS outer-shadow semantics with Gaussian blur and an unshifted knockout.
    /// A zero sigma preserves a hard shadow; it does not disable this mode.
    pub fn outer(mut self) -> Self {
        self.kind = RectShadowKind::Outer;
        self
    }

    pub(crate) fn has_paint(self) -> bool {
        (self.kind == RectShadowKind::Outer || self.std_dev > 0.0) && self.strength > 0.0
    }
    pub(crate) fn is_active(self, width: f32, height: f32) -> bool {
        self.has_paint() && width + 2.0 * self.spread > 0.0 && height + 2.0 * self.spread > 0.0
    }

    pub fn spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn strength(mut self, strength: f32) -> Self {
        self.strength = strength;
        self
    }
}

/// Strength and tileink brush for [`draw_rect_shadow`].
pub(crate) fn shadow_paint(
    brush: &Brush,
    shadow_strength: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> anyhow::Result<Option<(f32, TileinkBrush)>> {
    let shadow_strength =
        crate::elements::geometry::finite(shadow_strength, "shadow.strength")?.clamp(0.0, 1.0);
    if shadow_strength <= 0.0 {
        return Ok(None);
    }

    if let Some(color) = brush_solid_color(brush) {
        if color.a == 0 {
            return Ok(None);
        }
        let strength = color.a as f32 / 255.0 * shadow_strength;
        let rgb = Brush::Solid(Color::rgb(color.r, color.g, color.b));
        return Ok(Some((strength, to_tileink_brush(&rgb, x, y, w, h)?)));
    }

    Ok(Some((
        shadow_strength,
        to_tileink_brush(brush, x, y, w, h)?,
    )))
}

pub(crate) fn draw_rect_shadow(
    props: &RectProps,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scene: &mut Canvas,
) -> anyhow::Result<()> {
    let Some(shadows) = &props.shadows else {
        return Ok(());
    };
    let opaque_background = !props.liquid_glass_enabled
        && matches!(&*props.paint_color(), Brush::Solid(color) if color.a == u8::MAX);
    shadows.try_for_each_paint(|shadow, color| {
        draw_layer(props, shadow, color, (x, y, w, h), opaque_background, scene)
    })
}
fn draw_layer(
    props: &RectProps,
    mut shadow: RectShadow,
    color: &Brush,
    bounds: (f32, f32, f32, f32),
    opaque_background: bool,
    scene: &mut Canvas,
) -> anyhow::Result<()> {
    let (x, y, w, h) = bounds;
    let scale = props.base.projection_scale();
    // CSS outer shadows use Motion's per-axis offsets and mean-scale blur/spread.
    // The analytic Drop kind is an explicit native effect with its own distance units.
    if shadow.kind == RectShadowKind::Outer && scale != [1.0, 1.0] {
        let corrected = gfx_motion::layout::ShadowGeometry {
            x: f64::from(shadow.offset_x),
            y: f64::from(shadow.offset_y),
            blur: f64::from(shadow.std_dev),
            spread: f64::from(shadow.spread),
        }
        .correct(scale[0], scale[1])?;
        shadow.offset_x =
            crate::elements::geometry::finite(corrected.x as f32, "projected shadow.x")?;
        shadow.offset_y =
            crate::elements::geometry::finite(corrected.y as f32, "projected shadow.y")?;
        shadow.std_dev = crate::elements::geometry::non_negative(
            corrected.blur as f32,
            "projected shadow.blur",
        )?;
        shadow.spread =
            crate::elements::geometry::finite(corrected.spread as f32, "projected shadow.spread")?;
    }
    if !shadow.is_active(w, h) {
        return Ok(());
    }

    let shadow_w = (w + shadow.spread * 2.0).max(0.0);
    let shadow_h = (h + shadow.spread * 2.0).max(0.0);
    if shadow_w <= 0.0 || shadow_h <= 0.0 {
        return Ok(());
    }

    let shadow_x = x - shadow.spread;
    let shadow_y = y - shadow.spread;
    let radius = resolved_shadow_border_radius(props, shadow, w, h, shadow_w, shadow_h)?;
    let Some((strength, tileink_brush)) = shadow_paint(
        color,
        shadow.strength,
        shadow_x,
        shadow_y,
        shadow_w,
        shadow_h,
    )?
    else {
        return Ok(());
    };

    if shadow.kind == RectShadowKind::Outer {
        let (authored_radius, mode) = props.effective_border_radius(w, h);
        let source_radius = resolved_border_radius(authored_radius, mode, w, h)?;
        let source_corners =
            super::corners::Corners::new(source_radius, scale, f64::from(w), f64::from(h))?;
        let caster_corners = if scale == [1.0, 1.0] {
            super::corners::Corners::new(radius, scale, f64::from(shadow_w), f64::from(shadow_h))?
        } else {
            let base = match shadow.radius {
                Some(radius) => BorderRadius::all(radius),
                None => source_radius,
            };
            super::corners::Corners::new(base, scale, f64::from(w), f64::from(h))?
                .spread(f64::from(shadow.spread))
        };
        let source = KurboRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + w),
            f64::from(y + h),
        );
        let uses_inset = opaque_background
            && (shadow.offset_x != 0.0
                || shadow.offset_y != 0.0
                || shadow.spread != 0.0
                || shadow.std_dev > 0.0);
        let knockout = if uses_inset {
            outer::inset_knockout(source, source_corners, scale)
        } else {
            Some((source, source_corners))
        };
        outer::draw(
            knockout,
            KurboRect::new(
                f64::from(shadow_x),
                f64::from(shadow_y),
                f64::from(shadow_x + shadow_w),
                f64::from(shadow_y + shadow_h),
            ),
            caster_corners,
            shadow,
            (strength, tileink_brush),
            scene,
        );
        return Ok(());
    }

    scene.push_rect_shadow(
        KurboRect::new(
            shadow_x as f64,
            shadow_y as f64,
            (shadow_x + shadow_w) as f64,
            (shadow_y + shadow_h) as f64,
        ),
        tileink_radius(radius),
        ShadowOptions::new(shadow.offset_x, shadow.offset_y, shadow.std_dev, strength),
        tileink_brush,
    );
    Ok(())
}

fn resolved_shadow_border_radius(
    props: &RectProps,
    shadow: RectShadow,
    width: f32,
    height: f32,
    shadow_width: f32,
    shadow_height: f32,
) -> anyhow::Result<BorderRadius> {
    let base = match shadow.radius {
        None => {
            let (authored_radius, radius_mode) = props.effective_border_radius(width, height);
            resolved_border_radius(authored_radius, radius_mode, width, height)?
        }
        Some(radius) => BorderRadius::all(crate::elements::geometry::non_negative(
            radius,
            "Rect.shadow.radius",
        )?),
    };
    let spread_corner = |radius: f32| {
        // CSS Backgrounds 3 §6.1.1 preserves a square corner continuously as radius approaches
        // zero. Adding the entire spread to every corner incorrectly rounds square shadows.
        let spread = if shadow.kind == RectShadowKind::Outer && shadow.spread > radius {
            shadow.spread * (1.0 + (radius / shadow.spread - 1.0).powi(3))
        } else {
            shadow.spread
        };
        (radius + spread).max(0.0)
    };
    resolved_border_radius(
        BorderRadius {
            top_left: spread_corner(base.top_left),
            top_right: spread_corner(base.top_right),
            bottom_left: spread_corner(base.bottom_left),
            bottom_right: spread_corner(base.bottom_right),
        },
        super::BorderRadiusMode::Fixed,
        shadow_width,
        shadow_height,
    )
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    const SHADOW_DIRTY: Flag = Flag::new(6);

    use crate::core::id::ElementId;
    use crate::props::BorderRadius;
    use crate::utils::brush::Brush;
    use crate::utils::color::Color;
    use crate::utils::flags::flag::Flag;
    use crate::utils::gradient::{ColorStop, GradientStops};
    use crate::utils::state::handle_arg;

    #[test]
    fn shadow_strength_rejects_nonfinite_data_before_finite_unit_clipping() {
        let brush = Brush::Solid(Color::BLACK);
        for strength in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let authored = RectShadow::new(0.0, 0.0, 4.0).strength(strength);
            assert!(super::shadow_paint(&brush, authored.strength, 0.0, 0.0, 20.0, 20.0).is_err());
        }
        assert!(
            super::shadow_paint(&brush, -1.0, 0.0, 0.0, 20.0, 20.0)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            super::shadow_paint(&brush, 2.0, 0.0, 0.0, 20.0, 20.0)
                .unwrap()
                .unwrap()
                .0,
            1.0
        );
    }
    use crate::var::{Derived, StateCell, Variable};

    use super::{RectProps, RectShadow};

    #[test]
    fn shadow_color_binding_marks_dirty_on_change() {
        let dirty = Rc::new(Cell::new(Flag::from(0)));
        let redraw = Rc::new(Cell::new(false));
        let mut shadow_color: Variable<Brush> = Brush::Solid(Color::TRANSPARENT).into();
        let theme = StateCell::new(Color::BLACK);
        let brush = Derived::new(Brush::Solid(Color::BLACK));
        brush.bind_cell(&theme, Brush::Solid);

        handle_arg(
            ElementId::new(1),
            &mut shadow_color,
            dirty.clone(),
            redraw.clone(),
            SHADOW_DIRTY,
            &brush,
        );
        dirty.set(Flag::EMPTY);
        redraw.set(false);

        theme.set(Color::rgba(255, 0, 0, 0.5));

        assert!(redraw.get());
        assert!(
            dirty.get().contains(SHADOW_DIRTY),
            "reactive shadow brush must mark SHADOW_DIRTY"
        );
    }

    #[test]
    fn shadow_paint_accepts_linear_gradient_brushes() {
        let brush = Brush::Linear {
            stops: GradientStops {
                stops: vec![
                    ColorStop {
                        position: 0.0,
                        color: Color::rgb(255, 0, 0),
                    },
                    ColorStop {
                        position: 1.0,
                        color: Color::rgb(0, 0, 255),
                    },
                ],
            },
            p0: [0.0, 0.0],
            p1: [1.0, 0.0],
        };

        let (strength, _) = super::shadow_paint(&brush, 0.6, 0.0, 0.0, 100.0, 10.0)
            .unwrap()
            .expect("gradient shadow");
        assert!((strength - 0.6).abs() < f32::EPSILON);
    }

    #[test]
    fn shadow_paint_multiplies_solid_alpha_by_strength() {
        let brush = Brush::Solid(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        });
        let (strength, _) = super::shadow_paint(&brush, 0.5, 0.0, 0.0, 10.0, 10.0)
            .unwrap()
            .expect("solid shadow");
        let expected = 128.0 / 255.0 * 0.5;
        assert!((strength - expected).abs() < f32::EPSILON);
    }

    // Root-cause regression: the default shadow used to collapse asymmetric surface corners to
    // one maximum radius, so its silhouette disagreed with paint, clip, opacity, and hit testing.
    #[test]
    fn default_shadow_preserves_each_resolved_surface_corner() {
        let props = RectProps {
            border_radius: BorderRadius {
                top_left: 2.0,
                top_right: 4.0,
                bottom_left: 8.0,
                bottom_right: 40.0,
            }
            .into(),
            ..RectProps::default()
        };
        let shadow = RectShadow::new(0.0, 2.0, 4.0).spread(2.0);

        let actual =
            super::resolved_shadow_border_radius(&props, shadow, 100.0, 20.0, 104.0, 24.0).unwrap();
        // The right-edge sum 44px constrains every source radius by 20/44, then the
        // default shadow adds its 2px spread. No corner is independently half-clamped.
        for (actual, expected) in [
            (actual.top_left, 32.0 / 11.0),
            (actual.top_right, 42.0 / 11.0),
            (actual.bottom_left, 62.0 / 11.0),
            (actual.bottom_right, 222.0 / 11.0),
        ] {
            assert!((actual - expected).abs() < 0.000_002);
        }
    }
    // CSS outer shadows must remain real shadows at blur zero, and a small corner must
    // expand continuously from a square corner instead of gaining a full spread radius.
    #[test]
    fn outer_shadow_supports_hard_edges_and_css_small_corner_spread() {
        let shadow = RectShadow::new(3.0, 2.0, 0.0).outer();
        assert!(shadow.is_active(40.0, 30.0));
        assert!(!shadow.strength(0.0).is_active(40.0, 30.0));
        assert!(!shadow.spread(-20.0).is_active(40.0, 30.0));
        let props = RectProps {
            border_radius: BorderRadius::all(10.0).into(),
            ..RectProps::default()
        };
        let radius = super::resolved_shadow_border_radius(
            &props,
            shadow.spread(20.0),
            100.0,
            100.0,
            140.0,
            140.0,
        )
        .unwrap();
        assert_eq!(radius, BorderRadius::all(27.5));
        let square = super::resolved_shadow_border_radius(
            &RectProps::default(),
            shadow.spread(20.0),
            100.0,
            100.0,
            140.0,
            140.0,
        )
        .unwrap();
        assert_eq!(square, BorderRadius::all(0.0));
    }
}
