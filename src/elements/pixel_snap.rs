//! Device fitting is a paint policy; semantic and hit-test bounds keep exact layout coordinates.
use super::base::ElementBase;
use crate::rendering::backend::kurbo::Affine;
use crate::{
    ids::ElementId,
    utils::flags::common::CommonFlag,
    var::{VarCellArg, VariableCell},
};
use tileink::{PixelGrid, uniform_axis_scale};

mod reference;
pub(crate) use reference::PixelSnapReference;

/// Fixed policies allocate nothing; only explicit reactive bindings retain subscription state.
#[derive(Clone)]
pub(super) enum PixelSnapPolicy {
    Static(bool),
    Bound(VariableCell<bool>),
}

impl PixelSnapPolicy {
    fn enabled(&self) -> bool {
        match self {
            Self::Static(enabled) => *enabled,
            Self::Bound(value) => value.get(),
        }
    }
    fn bind<'a>(base: &ElementBase, id: ElementId, enabled: VarCellArg<'a, bool>) -> Self {
        match enabled {
            VarCellArg::Value(value) => Self::Static(value),
            VarCellArg::State(state) => {
                let mut value = VariableCell::new(state.get());
                value.bind_state(
                    state,
                    id,
                    base.get_common_dirty(),
                    base.get_redraw_signal(),
                    CommonFlag::POSITION_DIRTY,
                );
                Self::Bound(value)
            }
        }
    }
}

impl ElementBase {
    /// Whether this element's paint currently opts into physical-pixel alignment.
    pub fn pixel_snap_enabled(&self) -> bool {
        self.pixel_snap.enabled()
    }

    pub(crate) fn set_pixel_snap<'a>(
        &mut self,
        id: ElementId,
        enabled: impl Into<VarCellArg<'a, bool>>,
    ) {
        let previous = self.pixel_snap_enabled();
        // Replacing an equal static policy must still unsubscribe the former reactive owner.
        self.pixel_snap = PixelSnapPolicy::bind(self, id, enabled.into());
        if previous != self.pixel_snap_enabled() {
            self.add_common_dirty(CommonFlag::POSITION_DIRTY);
            self.request_redraw();
        }
    }

    /// Whether this presentation scope permits descendant pixel fitting.
    pub fn pixel_snap_scope_enabled(&self) -> bool {
        self.pixel_snap_scope.enabled()
    }

    pub(crate) fn set_pixel_snap_scope<'a>(
        &mut self,
        id: ElementId,
        allowed: impl Into<VarCellArg<'a, bool>>,
    ) {
        let previous = self.pixel_snap_scope_enabled();
        self.pixel_snap_scope = PixelSnapPolicy::bind(self, id, allowed.into());
        if previous != self.pixel_snap_scope_enabled() {
            self.add_common_dirty(CommonFlag::POSITION_DIRTY);
            self.request_redraw();
        }
    }

    /// Paint transform for custom primitives. This never changes layout or hit-test geometry.
    pub fn paint_transform(&self, id: ElementId, dpi: f32) -> crate::errors::Result<Affine> {
        Ok(self.paint_plan(id, dpi)?.transform)
    }

    pub(super) fn paint_plan(
        &self,
        id: ElementId,
        dpi: f32,
    ) -> crate::errors::Result<PixelSnapPlan> {
        self.paint_plan_in_scope(id, dpi, true)
    }

    /// Paint transform under the recording context's inherited presentation gate.
    pub fn paint_transform_in_scope(
        &self,
        id: ElementId,
        ctx: &crate::core::RenderCtx<'_>,
    ) -> crate::errors::Result<Affine> {
        Ok(self.paint_plan_for_context(id, ctx)?.transform)
    }

    /// Fit the resolved content origin, as for an independently positioned child.
    pub(super) fn content_paint_plan(
        &self,
        id: ElementId,
        origin: crate::rendering::backend::kurbo::Point,
        ctx: &crate::core::RenderCtx<'_>,
    ) -> crate::errors::Result<PixelSnapPlan> {
        self.paint_plan_from_origin(
            id,
            origin,
            ctx.target_canvas.scale_factor(),
            ctx.pixel_snap_allowed(),
            ctx.pixel_snap_reference.as_ref(),
        )
    }

    pub(super) fn paint_plan_in_scope(
        &self,
        id: ElementId,
        dpi: f32,
        allowed: bool,
    ) -> crate::errors::Result<PixelSnapPlan> {
        self.paint_plan_from_origin(
            id,
            crate::rendering::backend::kurbo::Point::ORIGIN,
            dpi,
            allowed,
            None,
        )
    }

    pub(super) fn paint_plan_for_context(
        &self,
        id: ElementId,
        ctx: &crate::core::RenderCtx<'_>,
    ) -> crate::errors::Result<PixelSnapPlan> {
        self.paint_plan_from_origin(
            id,
            crate::rendering::backend::kurbo::Point::ORIGIN,
            ctx.target_canvas.scale_factor(),
            ctx.pixel_snap_allowed(),
            ctx.pixel_snap_reference.as_ref(),
        )
    }

    /// Fit in layout space before projecting the box through presentation and the device scale.
    pub(super) fn layout_pixel_plan(
        &self,
        id: ElementId,
        allowed: bool,
    ) -> crate::errors::Result<PixelSnapPlan> {
        let exact = self.validated_world_transform(id)?;
        if !allowed || !self.pixel_snap_scope_enabled() || !self.pixel_snap_enabled() {
            return Ok(plan(exact, 1., false));
        }
        let (x, y) = (f64::from(self.global_x), f64::from(self.global_y));
        let (left, top) = self.snapped_layout_origin();
        let transform =
            self.inherited_transform() * Affine::translate((left, top)) * self.local_transform();
        if !transform.as_coeffs().iter().all(|value| value.is_finite()) {
            return Err(crate::errors::AppError::InvalidTransform { id });
        }
        Ok(PixelSnapPlan {
            transform,
            grid: PixelGrid::new(1.),
            unit: Some(1.),
            origin_correction: (x - left, y - top),
            layout_device_grid: None,
            resting_origin: (x, y),
        })
    }

    pub(super) fn layout_then_device_pixel_plan(
        &self,
        id: ElementId,
        dpi: f32,
        allowed: bool,
        reference: Option<&PixelSnapReference>,
    ) -> crate::errors::Result<PixelSnapPlan> {
        let layout = self.layout_pixel_plan(id, allowed)?;
        if layout.grid.is_none() {
            return Ok(layout);
        }
        let mut device = reference.map_or_else(
            || plan(layout.transform, dpi, true),
            |reference| {
                reference.plan(
                    layout.transform,
                    self.inherited_transform(),
                    dpi,
                    true,
                    |ancestor| {
                        ancestor
                            * Affine::translate(self.snapped_layout_origin())
                            * self.local_transform()
                    },
                )
            },
        );
        if device.grid.is_none() {
            return Ok(layout);
        }
        device.layout_device_grid = Some(LayoutDeviceGrid {
            correction: layout.origin_correction,
            dpi: f64::from(dpi),
        });
        Ok(device)
    }

    fn snapped_layout_origin(&self) -> (f64, f64) {
        (
            (f64::from(self.global_x) + 0.5).floor(),
            (f64::from(self.global_y) + 0.5).floor(),
        )
    }

    fn paint_plan_from_origin(
        &self,
        id: ElementId,
        origin: crate::rendering::backend::kurbo::Point,
        dpi: f32,
        allowed: bool,
        reference: Option<&PixelSnapReference>,
    ) -> crate::errors::Result<PixelSnapPlan> {
        let transform = self.validated_world_transform(id)? * Affine::translate(origin.to_vec2());
        let enabled = allowed && self.pixel_snap_scope_enabled() && self.pixel_snap_enabled();
        Ok(reference.filter(|_| enabled).map_or_else(
            || plan(transform, dpi, enabled),
            |reference| {
                reference.plan(
                    transform,
                    self.inherited_transform(),
                    dpi,
                    enabled,
                    |ancestor| {
                        ancestor
                            * Affine::translate((
                                f64::from(self.global_x),
                                f64::from(self.global_y),
                            ))
                            * self.local_transform()
                            * Affine::translate(origin.to_vec2())
                    },
                )
            },
        ))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PixelSnapPlan {
    pub transform: Affine,
    pub grid: Option<PixelGrid>,
    unit: Option<f64>,
    origin_correction: (f64, f64),
    layout_device_grid: Option<LayoutDeviceGrid>,
    resting_origin: (f64, f64),
}

#[derive(Clone, Copy, Debug)]
struct LayoutDeviceGrid {
    correction: (f64, f64),
    dpi: f64,
}

/// The phases of both grids, relative to the already fitted scene origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LayoutBaselineGrid {
    dpi: f64,
    layout_phase: f64,
    device_phase: f64,
    device_anchor: f64,
}

impl LayoutBaselineGrid {
    pub(super) fn line_y(self, baseline: f32) -> f64 {
        let layout_line = (self.layout_phase + f64::from(baseline) + 0.5).floor();
        let device_line = (layout_line * self.dpi + self.device_phase + 0.5).floor();
        (self.device_anchor + device_line) / self.dpi
    }
}

pub(super) fn plan(transform: Affine, dpi: f32, enabled: bool) -> PixelSnapPlan {
    let grid = enabled
        .then(|| uniform_axis_scale(transform))
        .flatten()
        .and_then(|scale| PixelGrid::new(f64::from(dpi) * scale));
    let original = transform;
    let transform = if grid.is_some() {
        let mut values = transform.as_coeffs();
        let dpi = f64::from(dpi);
        values[4] = (values[4] * dpi).round() / dpi;
        values[5] = (values[5] * dpi).round() / dpi;
        if !values.iter().all(|v| v.is_finite()) {
            return plan(original, dpi as f32, false);
        }
        Affine::new(values)
    } else {
        transform
    };
    let unit = grid
        .and_then(|_| uniform_axis_scale(transform))
        .map(|scale| 1.0 / (f64::from(dpi) * scale));
    let original_coeffs = original.as_coeffs();
    let snapped_coeffs = transform.as_coeffs();
    let origin_correction = if grid.is_some() {
        (
            (original_coeffs[4] - snapped_coeffs[4]) / original_coeffs[0],
            (original_coeffs[5] - snapped_coeffs[5]) / original_coeffs[3],
        )
    } else {
        (0.0, 0.0)
    };
    PixelSnapPlan {
        transform,
        grid,
        unit,
        origin_correction,
        layout_device_grid: None,
        resting_origin: (original_coeffs[4], original_coeffs[5]),
    }
}

#[cfg(test)]
mod reference_tests;

impl PixelSnapPlan {
    /// Fit each complete resting line baseline through the logical and device grids.
    pub(super) fn layout_baseline_grid(self, dpi: f32) -> Option<LayoutBaselineGrid> {
        let dpi = f64::from(dpi);
        if self.unit != Some(dpi.recip()) {
            return None;
        }
        let y = self.resting_origin.1;
        let logical = y.floor();
        let device = logical * dpi;
        let integer_device = device.floor();
        Some(LayoutBaselineGrid {
            dpi,
            layout_phase: y - logical,
            device_phase: device - integer_device,
            device_anchor: integer_device - (y * dpi).round(),
        })
    }

    /// Preserve the horizontal glyph phase inside an integer-translated bitmap scene.
    /// At non-unit resting scale the atlas is transformed anyway, so retain its local phase.
    pub(super) fn glyph_x_phase(self, dpi: f32) -> f64 {
        let dpi = f64::from(dpi);
        if self.unit != Some(dpi.recip()) {
            return 0.0;
        }
        // Resolve ties in device space before subtracting the fitted origin. This keeps
        // equal phases stable across integer translations and continuous presentation.
        let x = self.resting_origin.0 * dpi;
        let phase = (x.fract() * 4.0 + 0.5).floor() * 0.25;
        (phase + (x.trunc() - x.round())) / dpi
    }

    /// Fits positive extents without turning a zero/invalid surface into a visible one.
    pub fn extent(self, value: f32) -> f32 {
        self.unit
            .filter(|_| value.is_finite() && value > 0.0)
            .map_or(value, |unit| {
                let fitted = ((f64::from(value) / unit).round().max(1.0) * unit) as f32;
                if fitted.is_finite() { fitted } else { value }
            })
    }
    pub fn size(self, (width, height): (f32, f32)) -> (f32, f32) {
        if let (Some(layout), Some(unit)) = (self.layout_device_grid, self.unit) {
            // Fit the absolute backing edge before subtracting its origin. Dividing a
            // local extent by a rounded pixel unit can miss an exact half-pixel tie.
            let edge = |value: f32, correction: f64, origin: f64| {
                if !value.is_finite() || value <= 0.0 {
                    return value;
                }
                let extent = (f64::from(value) + correction).round().max(0.0);
                let left = origin * layout.dpi;
                let right = extent.mul_add(unit.recip(), left).round();
                let fitted = ((right - left.round()).max(0.0) * unit) as f32;
                if fitted.is_finite() { fitted } else { value }
            };
            return (
                edge(width, layout.correction.0, self.resting_origin.0),
                edge(height, layout.correction.1, self.resting_origin.1),
            );
        }
        let edge = |value: f32, correction: f64| {
            self.unit
                .filter(|_| value.is_finite() && value > 0.0)
                .map_or(value, |unit| {
                    let fitted =
                        (((f64::from(value) + correction) / unit).round().max(0.0) * unit) as f32;
                    if fitted.is_finite() { fitted } else { value }
                })
        };
        // Snap both absolute edges, not origin and width independently: adjacent surfaces must
        // meet at one physical edge after fractional layout, scrolling, or uniform zoom.
        (
            edge(width, self.origin_correction.0),
            edge(height, self.origin_correction.1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_then_device_grid_fits_both_edges_in_order() {
        use crate::{build::Widget, elements::Rect, testing::with_build_context};

        with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.pixel_snap(true);
            let id = rect.id();
            let base = rect.get_base_mut();
            base.global_x = 25.375;
            base.global_y = 159.5;
            let size = (236.75, 46.375);
            for (dpi, origin, extent) in [
                (1.25, (31., 200.), (297., 58.)),
                (1.5, (38., 240.), (355., 69.)),
                (2., (50., 320.), (474., 92.)),
            ] {
                let fitted = base
                    .layout_then_device_pixel_plan(id, dpi, true, None)
                    .unwrap();
                let translation = fitted.transform.translation();
                let (width, height) = fitted.size(size);
                for (value, expected) in [
                    (translation.x * f64::from(dpi), origin.0),
                    (translation.y * f64::from(dpi), origin.1),
                    (f64::from(width) * f64::from(dpi), extent.0),
                    (f64::from(height) * f64::from(dpi), extent.1),
                ] {
                    assert!(
                        (value - expected).abs() < 0.0001,
                        "{dpi}x: {value} vs {expected}"
                    );
                }
            }
            let gated = base
                .layout_then_device_pixel_plan(id, 1.25, false, None)
                .unwrap();
            assert_eq!(gated.transform, Affine::translate((25.375, 159.5)));
            assert_eq!(gated.size(size), size);
        });
    }

    #[test]
    fn rectangle_layout_grid_fits_absolute_edges_before_fractional_motion() {
        use crate::{build::Widget, elements::Rect, testing::with_build_context};

        with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.pixel_snap(true);
            rect.get_base_mut().global_x = -2.5;
            rect.get_base_mut().global_y = 145.25;
            let id = rect.id();
            for motion in [0., 0.25, 0.5, 0.75] {
                rect.translate(Affine::translate((motion, 0.)));
                let base = rect.get_base();
                let fitted = base.layout_pixel_plan(id, true).unwrap();
                assert_eq!(fitted.transform, Affine::translate((-2. + motion, 145.)));
                assert_eq!(fitted.size((32.4, 18.4)), (32., 19.));
                assert_eq!(fitted.extent(1.), 1.);

                let gated = base.layout_pixel_plan(id, false).unwrap();
                assert_eq!(gated.transform, Affine::translate((-2.5 + motion, 145.25)));
                assert_eq!(gated.size((32.4, 18.4)), (32.4, 18.4));
            }
            let device = rect.get_base().paint_plan(id, 1.5).unwrap();
            assert_ne!(device.extent(1.), 1.);
        });
    }

    #[test]
    fn ui_defaults_cover_later_widgets_and_leave_data_canvases_exact() {
        use crate::{build::Widget, elements::*, testing::with_build_context};
        with_build_context(|ctx| {
            let existing = Rect::build(ctx).unwrap();
            assert!(!existing.get_base().pixel_snap_enabled());
            ctx.set_pixel_align(true);
            for base in [
                Rect::build(ctx).unwrap().get_base(),
                Text::build(ctx).unwrap().get_base(),
                Circle::build(ctx).unwrap().get_base(),
                Triangle::build(ctx).unwrap().get_base(),
                Callout::build(ctx).unwrap().get_base(),
                Checkerboard::build(ctx).unwrap().get_base(),
                Svg::build(ctx).unwrap().get_base(),
            ] {
                assert!(base.pixel_snap_enabled());
            }
            assert!(
                !CanvasView::build(ctx)
                    .unwrap()
                    .get_base()
                    .pixel_snap_enabled()
            );
            assert!(
                !CanvasLayersView::build(ctx)
                    .unwrap()
                    .get_base()
                    .pixel_snap_enabled()
            );
            ctx.set_pixel_align(false);
            assert!(!Rect::build(ctx).unwrap().get_base().pixel_snap_enabled());
            assert!(Icon::build(ctx).unwrap().get_base().pixel_snap_enabled());
            assert!(!existing.get_base().pixel_snap_enabled());
        });
    }

    #[test]
    fn local_scope_is_reactive_and_never_enables_opted_out_geometry() {
        use crate::{build::Widget, elements::Rect};
        crate::testing::with_build_context(|ctx| {
            let mut rect = Rect::build(ctx).unwrap();
            rect.get_base_mut().global_x = 0.3;
            let scope = crate::var::StateCell::new(true);
            rect.pixel_snap(true).pixel_snap_scope(&scope);
            let base = rect.get_base();
            let id = crate::ids::ElementId::new(1);
            assert!(
                base.paint_plan_in_scope(id, 2.0, true)
                    .unwrap()
                    .grid
                    .is_some()
            );
            assert!(
                base.paint_plan_in_scope(id, 2.0, false)
                    .unwrap()
                    .grid
                    .is_none()
            );
            scope.set(false);
            assert_eq!(
                base.paint_transform(id, 2.0).unwrap(),
                base.world_transform()
            );
            scope.set(true);
            assert!(
                base.paint_plan_in_scope(id, 2.0, true)
                    .unwrap()
                    .grid
                    .is_some()
            );
            rect.pixel_snap_scope(true);
            scope.set(false);
            assert!(
                rect.get_base().pixel_snap_scope_enabled(),
                "static replacement detaches its old binding"
            );
            rect.pixel_snap(false);
            assert!(
                rect.get_base()
                    .paint_plan_in_scope(id, 2.0, true)
                    .unwrap()
                    .grid
                    .is_none()
            );
        });
    }

    #[test]
    fn every_primitive_accepts_a_live_policy_without_changing_authored_geometry() {
        use crate::{build::Widget, elements::*, var::StateCell};
        fn check(widget: &mut impl Widget, default: bool) {
            assert_eq!(widget.get_base().pixel_snap_enabled(), default);
            let state = StateCell::new(true);
            widget.pixel_snap(&state);
            let base = widget.get_base_mut();
            base.global_x = 10.3;
            base.global_y = -2.7;
            base.set_size(24.3, 24.7);
            let exact = base.world_transform();
            let bounds = base.world_bounds();
            for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
                state.set(true);
                let fitted = base.paint_transform(ElementId::new(1), dpi).unwrap();
                assert_ne!(fitted, exact);
                assert_eq!(base.world_transform(), exact);
                assert_eq!(base.world_bounds(), bounds);
                assert_eq!(base.get_size(), (24.3, 24.7));
                state.set(false); // Binding samples must retain arbitrary fractions.
                assert_eq!(base.paint_transform(ElementId::new(1), dpi).unwrap(), exact);
            }
            // Replacing an equal reactive value still unsubscribes from the former owner.
            widget.pixel_snap(false);
            widget.get_base().get_redraw_signal().set(false);
            state.set(true);
            assert!(!widget.get_base().pixel_snap_enabled());
            assert!(!widget.get_base().get_redraw_signal().get());
        }
        crate::testing::with_build_context(|ctx| {
            check(Rect::build(ctx).unwrap().as_mut(), false);
            check(Text::build(ctx).unwrap().as_mut(), false);
            check(Circle::build(ctx).unwrap().as_mut(), false);
            check(Triangle::build(ctx).unwrap().as_mut(), false);
            check(Callout::build(ctx).unwrap().as_mut(), false);
            check(Checkerboard::build(ctx).unwrap().as_mut(), false);
            check(CanvasView::build(ctx).unwrap().as_mut(), false);
            check(CanvasLayersView::build(ctx).unwrap().as_mut(), false);
            check(Empty::build(ctx).unwrap().as_mut(), false);
            check(Svg::build(ctx).unwrap().as_mut(), false);
            check(Icon::build(ctx).unwrap().as_mut(), true);
        });
    }

    #[test]
    fn adjacent_surfaces_share_the_same_device_edge_after_fractional_motion() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for scale in [0.8, 1.0, 1.25, -1.0, -2.0] {
                for x in [0.17, 10.3, -10.7] {
                    let width = 24.3_f32;
                    let left = plan(Affine::translate((x, x)) * Affine::scale(scale), dpi, true);
                    let right = plan(
                        Affine::translate((x + f64::from(width) * scale, x)) * Affine::scale(scale),
                        dpi,
                        true,
                    );
                    let end = left.transform
                        * peniko::kurbo::Point::new(f64::from(left.size((width, width)).0), 0.0);
                    assert!((end.x - right.transform.as_coeffs()[4]).abs() < 1e-5);
                }
            }
        }
        let extreme = Affine::translate((f64::MAX, 0.0));
        let fallback = plan(extreme, 3.0, true);
        assert_eq!(fallback.transform, extreme);
        assert!(fallback.grid.is_none());
    }

    #[test]
    fn surface_extents_and_strokes_fit_the_same_grid_without_revealing_empty_surfaces() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for zoom in [0.8, 1.0, 1.25, 2.0] {
                let plan = plan(Affine::scale(zoom), dpi, true);
                for value in [0.01, 0.75, 1.3, 24.3, 24.7] {
                    let pixels = f64::from(plan.extent(value)) * f64::from(dpi) * zoom;
                    assert!((pixels - pixels.round()).abs() < 1e-4);
                    assert!(pixels >= 1.0 - 1e-4);
                }
                for value in [0.0, -1.0, f32::INFINITY] {
                    assert_eq!(plan.extent(value), value);
                }
                assert!(plan.extent(f32::NAN).is_nan());
            }
        }
        let exact = plan(Affine::IDENTITY, 2.0, false);
        assert_eq!(exact.size((24.3, 24.7)), (24.3, 24.7));
    }

    #[test]
    fn final_origin_tracks_dpi_scroll_and_zoom_without_rebuilding_for_translation() {
        for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for zoom in [0.8, 1.0, 1.25, 2.0] {
                let initial = plan(
                    Affine::translate((12.3, 17.7)) * Affine::scale(zoom),
                    dpi,
                    true,
                );
                let scrolled = plan(
                    Affine::translate((12.3, 8.17)) * Affine::scale(zoom),
                    dpi,
                    true,
                );
                assert_eq!(
                    initial.grid, scrolled.grid,
                    "scroll must reuse fitted local geometry"
                );
                assert_ne!(initial.transform, scrolled.transform);
                for value in [
                    initial.transform.as_coeffs()[4],
                    initial.transform.as_coeffs()[5],
                ] {
                    let pixel = value * f64::from(dpi);
                    assert!((pixel - pixel.round()).abs() < 1e-8);
                }
                assert_ne!(
                    initial.grid,
                    plan(Affine::scale(zoom * 2.0), dpi, true).grid
                );
            }
        }
    }
    #[test]
    fn disabled_and_nonuniform_or_rotated_geometry_keep_exact_transforms() {
        for transform in [
            Affine::translate((1.3, 2.7)),
            Affine::rotate(0.4),
            Affine::scale_non_uniform(1.0, 2.0),
        ] {
            let disabled = plan(transform, 2.0, false);
            assert_eq!(disabled.transform, transform);
            assert!(disabled.grid.is_none());
        }
        for transform in [
            Affine::rotate(0.4),
            Affine::skew(0.2, 0.0),
            Affine::scale_non_uniform(1.0, 2.0),
        ] {
            let actual = plan(transform, 2.0, true);
            assert_eq!(actual.transform, transform);
            assert!(actual.grid.is_none());
        }
        for dpi in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(plan(Affine::IDENTITY, dpi, true).grid.is_none());
        }
    }
}
