//! Layout projection is a visual channel; measured Taffy sizes remain the final sizes.
use super::{Layout, Transition};
use crate::{
    build::Widget,
    ids::ElementId,
    scene::scene_ctx::SceneCtx,
    var::{StateCell, Subscription},
};
use gfx_motion::{
    AnimationHandle,
    layout::{Axis, Box2, Projection},
};
use peniko::kurbo::Affine;

pub(super) struct LayoutState {
    previous: Option<Box2>,
    pose: Option<Pose>,
    pub(super) presented: Option<Box2>,
    projection: Option<Projection>,
    progress: StateCell<f64>,
    handle: Option<AnimationHandle>,
    subscription: Option<Subscription>,
    viewport: Option<f32>,
}
impl Default for LayoutState {
    fn default() -> Self {
        Self {
            previous: None,
            pose: None,
            presented: None,
            projection: None,
            progress: StateCell::new(1.0),
            handle: None,
            subscription: None,
            viewport: None,
        }
    }
}
impl LayoutState {
    pub(super) fn disable(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.retire();
        }
        self.progress.set_if_changed(1.0);
        self.subscription = None;
        self.previous = None;
        self.pose = None;
        self.presented = None;
        self.projection = None;
    }
    pub(super) fn enable<W: Widget>(&mut self, widget: &W) {
        if self.subscription.is_none() {
            self.subscription = Some(
                widget
                    .get_base()
                    .motion_subscription(widget.id(), &self.progress),
            );
        }
    }
    pub(super) fn progress(&self) -> StateCell<f64> {
        self.progress.clone()
    }

    pub(super) fn sync(
        &mut self,
        ctx: &mut SceneCtx<'_>,
        owner: ElementId,
        mode: Layout,
        transition: Transition,
        shared: Option<&super::shared_layout::State>,
        opacity: f64,
    ) -> anyhow::Result<Affine> {
        if mode == Layout::None {
            return Ok(Affine::IDENTITY);
        }
        let node = ctx.tree.node(owner)?;
        let measured = node.layout();
        let location = node.location_in_parent();
        let rect = peniko::kurbo::Rect::from_origin_size(
            (
                f64::from(ctx.parent_pos.0) + f64::from(location.x),
                f64::from(ctx.parent_pos.1) + f64::from(location.y),
            ),
            (
                f64::from(measured.size.width),
                f64::from(measured.size.height),
            ),
        );
        let Some(measured) = crate::elements::geometry_reader::measure_layout(ctx.tree, owner)?
        else {
            if let Some(handle) = self.handle.take() {
                handle.retire();
            }
            self.previous = None;
            self.pose = None;
            self.presented = None;
            self.projection = None;
            self.progress.set_if_changed(1.0);
            if let Some(state) = shared {
                state.pending.take();
                if state.publish(None, None, opacity) {
                    ctx.request_redraw();
                }
            }
            return Ok(Affine::IDENTITY);
        };
        let placement = (rect.x0 - measured.bounds.x0, rect.y0 - measured.bounds.y0);
        let rect = measured.bounds;
        let raw = box2(rect);
        let baseline = ctx.layout_transform() * Affine::translate(placement);
        let target = box2(baseline.transform_rect_bbox(rect));
        let viewport = ctx.scene.viewport_size.map(|size| size.0);
        let resizing = self
            .viewport
            .zip(viewport)
            .is_some_and(|(old, new)| old != new);
        self.viewport = viewport;
        let resume = shared.and_then(|state| state.pending.take());
        if let Some(state) = shared.filter(|state| !state.is_lead()) {
            if let Some(handle) = self.handle.take() {
                handle.retire();
            }
            let displayed = state.follow_bounds().unwrap_or(target);
            let projection = Projection::between(target, displayed, mode == Layout::Position)?;
            self.previous = Some(raw);
            self.projection = Some(projection);
            self.progress.set_if_changed(0.0);
            let pose = Pose {
                raw: rect,
                baseline,
                reference: baseline,
                projection: Some(projection),
                placement,
            };
            self.presented = (!ctx.ancestor_collapsed).then_some(displayed);
            self.pose = Some(pose);
            let output = resolve(ctx, pose, 0.0)?;
            state.publish((!ctx.ancestor_collapsed).then_some(pose), None, opacity);
            return Ok(output);
        }
        let mut reference = self.pose.map_or(baseline, |pose| pose.reference);
        if self.previous.is_some_and(|old| old != raw) || resume.is_some() {
            let displayed = if let Some(snapshot) = resume {
                Some(snapshot.bounds)
            } else {
                self.pose
                    .filter(|_| self.presented.is_some())
                    .map(|pose| pose.bounds(self.progress.get_val()))
                    .transpose()?
            };
            if let Some(handle) = self.handle.take() {
                handle.retire();
            }
            reference = baseline;
            if resizing
                || ctx.ancestor_collapsed
                || target.x.length() == 0.0
                || target.y.length() == 0.0
            {
                self.projection = None;
                self.progress.set_if_changed(1.0);
            } else if let Some(displayed) = displayed {
                let mut projection =
                    Projection::between(target, displayed, mode == Layout::Position)?;
                if mode == Layout::Size {
                    projection.x.translate = 0.0;
                    projection.y.translate = 0.0;
                }
                self.projection = Some(projection);
                self.progress.set_if_changed(0.0);
                let output = self.progress.clone();
                let shared_output = shared.map(|state| state.lead.borrow().clone());
                let checked = Pose {
                    raw: rect,
                    baseline,
                    reference,
                    projection: self.projection,
                    placement,
                };
                let generator = transition.generator(0.0, 1.0, 0.0)?;
                let mut motion = ctx
                    .motion_manager
                    .motion_context(owner, ctx.redraw_signal.clone());
                self.handle = Some(motion.register(
                    generator,
                    transition,
                    move |sample, _| {
                        checked
                            .bounds(sample.value)
                            .map_err(|_| gfx_motion::Error::OutputRejected)?;
                        // Valid boxes alone do not validate paint: equal-layout shared elements
                        // can still extrapolate a corner beyond native f32. Reject before publishing
                        // progress/completion, and retain only a weak association with its owner.
                        if let Some(state) = shared_output.as_ref().and_then(std::rc::Weak::upgrade)
                        {
                            state.validate_progress(sample.value)?;
                        }
                        output.set_if_changed(sample.value);
                        Ok(())
                    },
                    None,
                )?);
            } else {
                self.projection = None;
                self.progress.set_if_changed(1.0);
            }
        }
        self.previous = Some(raw);
        let pose = Pose {
            raw: rect,
            baseline,
            reference,
            projection: self.projection,
            placement,
        };
        self.pose = Some(pose);
        self.presented = if ctx.ancestor_collapsed {
            None
        } else {
            Some(pose.bounds(self.progress.get_val())?)
        };
        let output = resolve(ctx, pose, self.progress.get_val())?;
        if let Some(state) = shared
            && state.publish(
                (!ctx.ancestor_collapsed).then_some(pose),
                self.handle.clone(),
                opacity,
            )
        {
            // A follow member can precede its lead in traversal. Reconcile measurement
            // before paint, without advancing time or replaying animation commands.
            ctx.request_redraw();
        }
        Ok(output)
    }
}

/// An immutable native measurement and its animation-start basis. Transporting the delta
/// with the current basis keeps scroll, authored rotation and translation outside projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    raw: peniko::kurbo::Rect,
    baseline: Affine,
    reference: Affine,
    projection: Option<Projection>,
    placement: (f64, f64),
}
impl Pose {
    fn transform(self, p: f64) -> anyhow::Result<Affine> {
        let Some(projection) = self.projection else {
            return Ok(self.baseline);
        };
        let inverse = crate::utils::transform::try_inverse(self.reference)
            .ok_or_else(|| anyhow::anyhow!("invalid layout projection reference basis"))?;
        Ok(self.baseline * inverse * affine(projection.at(p)) * self.reference)
    }
    pub(super) fn bounds(self, p: f64) -> anyhow::Result<Box2> {
        let transform = self.transform(p)?;
        anyhow::ensure!(
            transform.as_coeffs().iter().all(|v| v.is_finite()),
            "layout projection coefficients exceed finite native geometry"
        );
        let bounds = transform.transform_rect_bbox(self.raw);
        anyhow::ensure!(
            [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
                .into_iter()
                .all(f64::is_finite),
            "layout projection bounds exceed finite native geometry"
        );
        Ok(box2(bounds))
    }
}
fn resolve(ctx: &SceneCtx<'_>, pose: Pose, p: f64) -> anyhow::Result<Affine> {
    // Rank loss has no inverse or visible child area. Preserve the real affine; recovery
    // uses the next representable parent basis, without an epsilon or identity geometry.
    if ctx.ancestor_collapsed {
        return Ok(Affine::IDENTITY);
    }
    let inverse = crate::utils::transform::try_inverse(ctx.ancestor_transform)
        .ok_or_else(|| anyhow::anyhow!("invalid parent layout projection basis"))?;
    Ok(inverse * pose.transform(p)? * Affine::translate((-pose.placement.0, -pose.placement.1)))
}

pub(super) fn box2(rect: peniko::kurbo::Rect) -> Box2 {
    Box2 {
        x: Axis {
            min: rect.x0,
            max: rect.x1,
        },
        y: Axis {
            min: rect.y0,
            max: rect.y1,
        },
    }
}
fn affine(projection: Projection) -> Affine {
    let (x, y) = (projection.x, projection.y);
    Affine::new([
        x.scale,
        0.0,
        0.0,
        y.scale,
        x.translate + x.origin_point * (1.0 - x.scale),
        y.translate + y.origin_point * (1.0 - y.scale),
    ])
}
