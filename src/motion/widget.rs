use super::{
    AnimationType, Layout, MotionController, MotionProps, Property, controller::PropsBinding,
};
use crate::{
    build::{
        BuildContext, Widget, WidgetSource, WidgetTrace, WidgetTraceMutVisitor, WidgetTraceNode,
        WidgetTraceStructure,
    },
    core::RenderCtx,
    elements::build::SceneInfo,
    hit_test::result::BoxHitTestResult,
    ids::ElementId,
    interaction::spatial_index::ClipRegion,
    layout::StyleExt,
    rendering::recording::{Recording, RecordingResultExt, RecordingScopeExt},
    scene::scene_ctx::SceneCtx,
    var::{State, StateCell},
};
use peniko::kurbo::Affine;
use std::collections::BTreeSet;
/// An explicit wrapper with exactly the wrapped widget's Taffy identity.
pub struct Motion<W: Widget + StyleExt> {
    pub view: Box<W>,
    controller: MotionController,
    layer_revision: crate::elements::retained_layer_revision::RetainedLayerRevision<1>,
    scope_depth: usize,
    scoped_layer: u8,
    blur_revision: crate::elements::retained_layer_revision::RetainedLayerRevision<1>,
    hooks: super::feedback::Feedback,
    tap: Option<super::tap::TapState>,
    drag: Option<super::drag::DragState>,
    layout: super::projection::LayoutState,
    has_projection_transform: bool,
    pub(super) membership: Option<super::membership::Membership>,
}
impl<W: Widget + StyleExt> Motion<W> {
    fn ensure_gestures(
        &mut self,
        ctx: &mut BuildContext<'_>,
    ) -> anyhow::Result<&mut super::drag::DragState> {
        self.controller.0.borrow().validate(ctx)?;
        if self.drag.is_none() {
            self.drag = Some(super::drag::DragState::new(self.view.as_ref(), ctx)?);
        }
        Ok(self.drag.as_mut().expect("registered gesture state"))
    }
    pub fn drag_controls(
        &mut self,
        ctx: &mut BuildContext<'_>,
    ) -> anyhow::Result<super::DragControls> {
        let options = self.controller.0.borrow().props.drag.clone();
        let state = self.ensure_gestures(ctx)?;
        state.configure(options);
        Ok(state.controls())
    }
    pub fn on_pan(
        &mut self,
        ctx: &mut BuildContext<'_>,
        callback: impl Fn(&mut BuildContext<'_>, super::PanEvent) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<&mut Self> {
        self.ensure_gestures(ctx)?
            .handler(false, std::rc::Rc::new(callback));
        self.install_events(ctx)?;
        Ok(self)
    }
    pub fn on_drag(
        &mut self,
        ctx: &mut BuildContext<'_>,
        callback: impl Fn(&mut BuildContext<'_>, super::PanEvent) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<&mut Self> {
        self.ensure_gestures(ctx)?
            .handler(true, std::rc::Rc::new(callback));
        Ok(self)
    }
    pub fn controller(&self) -> MotionController {
        self.controller.clone()
    }
    pub fn presence(&self) -> Option<super::presence::PresenceHandle> {
        self.membership
            .as_ref()
            .map(|member| super::presence::PresenceHandle::new(&member.signal))
    }
    /// Set the motion recipe and release a previously bound recipe source.
    pub fn configure_motion(
        &mut self,
        ctx: &mut BuildContext<'_>,
        props: MotionProps,
    ) -> anyhow::Result<&mut Self> {
        self.apply_motion_props(ctx, props)?;
        let retired = self.controller.0.borrow_mut().props_binding.take();
        drop(retired);
        Ok(self)
    }

    /// Read a live motion recipe at native preparation on the same retained widget.
    /// Replacing the source, configuring directly, or removing the owner releases observation.
    pub fn bind_motion(
        &mut self,
        ctx: &mut BuildContext<'_>,
        source: &State<MotionProps>,
    ) -> anyhow::Result<&mut Self> {
        let revision = source.revision();
        let props = source.get_ref().clone();
        self.apply_motion_props(ctx, props)?;
        let redraw = std::rc::Rc::downgrade(ctx.redraw_signal);
        let watch = source.watch(move || {
            if let Some(redraw) = redraw.upgrade() {
                redraw.set(true);
            }
        });
        let retired = self
            .controller
            .0
            .borrow_mut()
            .props_binding
            .replace(Box::new(PropsBinding {
                source: source.clone(),
                revision,
                _watch: watch,
            }));
        drop(retired);
        Ok(self)
    }

    fn prepare_bound_motion(&mut self, ctx: &mut BuildContext<'_>) -> anyhow::Result<()> {
        let update = self
            .controller
            .0
            .borrow()
            .props_binding
            .as_ref()
            .and_then(|binding| {
                let revision = binding.source.revision();
                (revision != binding.revision).then(|| (revision, binding.source.get_ref().clone()))
            });
        if let Some((revision, props)) = update {
            self.apply_motion_props(ctx, props)?;
            if let Some(binding) = self.controller.0.borrow_mut().props_binding.as_mut() {
                binding.revision = revision;
            }
        }
        Ok(())
    }

    fn apply_motion_props(
        &mut self,
        ctx: &mut BuildContext<'_>,
        props: MotionProps,
    ) -> anyhow::Result<&mut Self> {
        // Numeric IDs can coincide across windows. Validate the retained tree scope
        // before even the idempotent-config path can install handlers or issue commands.
        self.controller.0.borrow().validate(ctx)?;
        self.controller.sync_environment(self.view.style());
        self.controller
            .sync_base(super::native_style::base(self.view.as_ref(), ctx)?);
        if self.controller.matches(&props) {
            self.install_events(ctx)?;
            return Ok(self);
        }
        if let Some(transition) = props.transition {
            transition.prepare(0.0, 1.0, 0.0)?;
        }
        props.drag.validate()?;
        if let Some(stagger) = &props.child_stagger {
            stagger.validate()?;
        }
        if let Some(options) = props.orchestration {
            options.timing.validate()?;
        }
        if let Some(reference) = &props.drag_reference {
            reference.validate(ctx, &self.controller)?;
        }
        for transition in props.property_transitions.values() {
            transition.prepare(0.0, 1.0, 0.0)?;
        }
        for visual in props
            .initial
            .iter()
            .chain(std::iter::once(&props.animate))
            .chain(props.layers.values())
            .chain(props.variants.values())
        {
            self.controller.validate_target(visual)?;
        }
        super::shared_layout::Membership::validate(&props, ctx)?;
        let layout = props.layout_mode();
        self.controller.configure(ctx, props)?;
        super::shared_layout::Membership::configure(
            self.view.as_ref(),
            ctx,
            &self.controller,
            self.layout.progress(),
        )?;
        if layout != Layout::None {
            self.layout.enable(self.view.as_ref());
        } else {
            self.layout.disable();
        }
        self.install_events(ctx)?;
        self.view.get_base().request_redraw();
        Ok(self)
    }
    fn install_events(&mut self, ctx: &mut BuildContext<'_>) -> anyhow::Result<()> {
        let kinds: BTreeSet<_> = self
            .controller
            .0
            .borrow()
            .props
            .layers
            .keys()
            .chain(self.controller.0.borrow().props.labels.keys())
            .copied()
            .collect();
        let tap_enabled = kinds.contains(&AnimationType::Tap);
        let drag_options = self.controller.0.borrow().props.drag.clone();
        let drag_enabled = drag_options.axes != super::Drag::None;
        if drag_enabled && self.drag.is_none() {
            self.drag = Some(super::drag::DragState::new(self.view.as_ref(), ctx)?);
        }
        if let Some(drag) = &mut self.drag {
            drag.configure(drag_options.clone());
        }
        let reference = self.controller.0.borrow().props.drag_reference.clone();
        if let Some(drag) = &mut self.drag {
            drag.reference(self.view.as_ref(), reference);
        }
        let press_surface = tap_enabled
            || drag_enabled && drag_options.listener
            || self.drag.as_ref().is_some_and(|drag| drag.has_pan());
        if press_surface && self.tap.is_none() {
            self.tap = Some(super::tap::TapState::new(self.view.as_ref(), ctx)?);
        }
        if let Some(tap) = &mut self.tap {
            tap.configure(self.view.as_mut(), ctx, tap_enabled, press_surface)?;
            if !tap_enabled {
                tap.apply(self.view.as_mut(), ctx, &self.controller)?;
            }
        }
        self.hooks
            .configure(self.view.as_mut(), ctx, &self.controller, &kinds);
        Ok(())
    }
}
impl<W: Widget + StyleExt> Widget for Motion<W> {
    const HAS_PORTALS: bool = W::HAS_PORTALS;
    fn root(&self) -> &impl Widget {
        self.view.as_ref()
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self.view.as_mut()
    }
    fn motion_base_values(&self) -> crate::build::MotionValues {
        self.view.motion_base_values()
    }
    fn build(ctx: &mut BuildContext) -> crate::errors::Result<Box<Self>> {
        let view = W::build(ctx)?;
        let controller = MotionController::new(view.as_ref(), ctx)?;
        Ok(Box::new(Self {
            view,
            controller,
            layer_revision: crate::elements::retained_layer_revision::RetainedLayerRevision::new(),
            scope_depth: 0,
            scoped_layer: 0,
            blur_revision: crate::elements::retained_layer_revision::RetainedLayerRevision::new(),
            hooks: Default::default(),
            tap: None,
            drag: None,
            layout: Default::default(),
            has_projection_transform: false,
            membership: None,
        }))
    }
    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext,
        visible: bool,
    ) -> crate::errors::Result<bool> {
        self.prepare_bound_motion(ctx)?;
        if std::mem::take(&mut self.controller.0.borrow_mut().setup_dirty) {
            super::shared_layout::Membership::configure(
                self.view.as_ref(),
                ctx,
                &self.controller,
                self.layout.progress(),
            )?;
            if self.controller.0.borrow().props.layout_mode() != Layout::None {
                self.layout.enable(self.view.as_ref());
            } else {
                self.layout.disable();
            }
            self.install_events(ctx)?;
        }
        self.controller.sync_environment(self.view.style());
        // Clear the previous transient measurement layer before reading authored bases.
        let mut changed = if self.controller.is_measuring() {
            false
        } else {
            self.sync_native_properties()?.0
        };
        self.controller
            .sync_base(super::native_style::base(self.view.as_ref(), ctx)?);
        self.hooks
            .apply_hover(self.view.as_mut(), ctx, &self.controller)?;
        super::registry::Registry::get(ctx).sync_variants(ctx, &self.controller)?;
        if let Some((visual, auto)) = self.controller.measurement_style() {
            let slot = self.controller.0.borrow().presentation_slot;
            changed |= self.view.style_mut().set_motion(slot, visual);
            changed |= self.view.style_mut().set_motion_auto(slot, auto);
        } else {
            changed |= self.sync_native_properties()?.0;
        }
        if changed {
            self.view
                .get_base_mut()
                .add_common_dirty(Self::LAYOUT_DIRTY);
        }
        if let Some(member) = &mut self.membership {
            member.prepare(self.view.as_mut(), ctx, &self.controller)?;
        }
        if let Some(tap) = &mut self.tap {
            tap.apply(self.view.as_mut(), ctx, &self.controller)?;
        }
        if let Some(drag) = &mut self.drag {
            drag.apply(self.view.as_ref(), ctx, &self.controller, visible)?;
        }
        self.view.before_compute_layout(ctx, visible)
    }
    fn after_compute_layout(&mut self, ctx: &mut SceneCtx) -> crate::errors::Result<SceneInfo> {
        // Reset inherited layout/presentation before applying this root's own Motion values.
        ctx.enter_layout_root(self.id());
        let (mode, transition, shared, opacity) = {
            let node = self.controller.0.borrow();
            (
                node.props.layout_mode(),
                node.props
                    .transition
                    .unwrap_or_else(gfx_motion::transition::default_layout_transition),
                node.shared.as_ref().map(|m| m.state.clone()),
                node.values.get_val().get(Property::Opacity),
            )
        };
        let projection =
            self.layout
                .sync(ctx, self.id(), mode, transition, shared.as_deref(), opacity)?;
        self.has_projection_transform = projection != Affine::IDENTITY;
        self.controller.sync_base(super::native_style::base(
            self.view.as_ref(),
            &ctx.build_context(),
        )?);
        self.controller.accept_layout_size(ctx)?;
        let node = ctx.tree.node(self.id())?;
        let layout = node.layout();
        let location = node.location_in_parent();
        let min = (
            f64::from(ctx.parent_pos.0 + location.x),
            f64::from(ctx.parent_pos.1 + location.y),
        );
        let origin = (
            min.0 + f64::from(layout.size.width) / 2.0,
            min.1 + f64::from(layout.size.height) / 2.0,
        );
        if let Some(drag) = &mut self.drag {
            drag.size(f64::from(layout.size.width), f64::from(layout.size.height));
            let basis = ctx.ancestor_transform * projection * Affine::translate(min);
            if drag.geometry(basis, ctx.ancestor_collapsed)? {
                drag.configure_reference_bounds(
                    basis,
                    f64::from(layout.size.width),
                    f64::from(layout.size.height),
                )?;
            }
            if drag.has_pending() {
                ctx.request_redraw();
            }
        }
        let (layout_changed, rotate) = self.sync_native_properties()?;
        if layout_changed {
            self.view
                .get_base_mut()
                .add_common_dirty(Self::LAYOUT_DIRTY);
            ctx.request_redraw();
        }
        let mut values = self.controller.0.borrow().values.get_val();
        values.set(Property::Rotate, rotate);
        let transform = values.transform(origin);
        let correction = if mode != Layout::None && !ctx.ancestor_collapsed {
            crate::utils::transform::try_inverse(ctx.layout_transform()).map(|inverse| {
                let [a, b, c, d, _, _] =
                    (inverse * ctx.ancestor_transform * projection).as_coeffs();
                [
                    a.hypot(b) * if a < 0.0 { -1.0 } else { 1.0 },
                    c.hypot(d) * if d < 0.0 { -1.0 } else { 1.0 },
                ]
            })
        } else {
            None
        };
        let owner = self.id();
        let mut child = ctx.motion_child_ctx(projection, transform, mode != Layout::None);
        child.motion_root = Some(owner);
        if mode != Layout::None {
            child.projection_scale = correction.map(|scale| (owner, scale));
        }
        let info = self.view.after_compute_layout(&mut child)?;
        let bounds = self.view.get_base().world_bounds();
        let measured_bounds = self
            .view
            .get_base()
            .inverse_world_transform()
            .map(|_| bounds);
        let geometry = {
            let mut node = self.controller.0.borrow_mut();
            node.last_bounds = measured_bounds;
            node.mount_blocked = false;
            node.geometry.clone()
        };
        if let Some(geometry) = geometry
            && geometry.bounds.get_val() != measured_bounds
        {
            geometry.bounds.set(measured_bounds);
            // A referenced parent can finish after its draggable child. Retry the
            // native transaction so new constraints are applied before exposing paint.
            if geometry.followers.get() != 0 {
                ctx.request_redraw();
            }
        }
        let observes_view = self
            .controller
            .0
            .borrow()
            .props
            .layers
            .contains_key(&AnimationType::InView)
            || self
                .controller
                .0
                .borrow()
                .props
                .labels
                .contains_key(&AnimationType::InView);
        if observes_view {
            let in_view = measured_bounds.is_some_and(|bounds| ctx.intersects_viewport(bounds));
            if self
                .controller
                .0
                .borrow()
                .active
                .contains(&AnimationType::InView)
                != in_view
            {
                self.controller.set_active(
                    &mut ctx.build_context(),
                    AnimationType::InView,
                    in_view,
                )?;
            }
        }
        Ok(info)
    }
    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        if !self
            .view
            .get_base()
            .has_subtree_presentation_area(self.id())
            .recording()?
        {
            return Recording::Continue(());
        }
        if self.scope_depth != 0 {
            return self.view.render(ctx);
        }
        let layer = self.begin_motion_effects(ctx).recording()?;
        let result = ctx.with_isolated_foreground(self.id(), self.isolates_foreground(), |ctx| {
            self.view.render(ctx)
        });
        result.finish_scope(|| self.end_motion_effects(ctx, layer))
    }
    fn begin_subtree_presentation(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<bool> {
        self.begin_presentation(ctx)
    }
    fn end_subtree_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.end_presentation(ctx)
    }
    fn isolates_foreground(&self) -> bool {
        self.has_projection_transform
            || self.controller.0.borrow().isolates_foreground()
            || self.view.isolates_foreground()
    }
    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        self.view.render_portals(ctx)
    }
    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording<bool> {
        if self.id() == source {
            // A root preview must replay this wrapper, otherwise forwarding directly
            // to the view drops its group opacity while keeping the moved geometry.
            ctx.render_widget(self)?;
            if Self::HAS_PORTALS {
                self.render_portals(ctx)?;
            }
            return Recording::Continue(true);
        }
        self.view.render_drag_preview(ctx, source)
    }
    fn render_drag_preview_companions(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording {
        self.view.render_drag_preview_companions(ctx, source)
    }
    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.view.bind_interaction_transform(transform);
    }
    fn devtools_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot {
        self.view.devtools_style_snapshot()
    }
    fn set_devtools_style_override(
        &mut self,
        property: crate::devtools::DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError> {
        self.view.set_devtools_style_override(property, value)
    }
    fn clear_devtools_style_overrides(&mut self) {
        self.view.clear_devtools_style_overrides();
    }
    fn drop_widget(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.view.drop_widget(ctx)
    }
    fn drop_events(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.view.drop_events(ctx)
    }
    fn drop_animations(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        self.view.drop_animations(ctx)
    }
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        if self
            .controller
            .0
            .borrow()
            .shared
            .as_ref()
            .is_some_and(|m| !m.state.is_lead())
        {
            return Ok(false);
        }
        self.view.contains_point(pos)
    }
    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        if self
            .controller
            .0
            .borrow()
            .shared
            .as_ref()
            .is_some_and(|m| !m.state.is_lead())
            || self
                .membership
                .as_ref()
                .is_some_and(|member| member.exiting())
        {
            return Ok(false);
        }
        self.view.hit_test(result, pos, clip)
    }
    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> crate::errors::Result<bool> {
        if self
            .controller
            .0
            .borrow()
            .shared
            .as_ref()
            .is_some_and(|m| !m.state.is_lead())
            || self
                .membership
                .as_ref()
                .is_some_and(|member| member.exiting())
        {
            return Ok(false);
        }
        self.view.hit_test_portals(result, pos)
    }
}
impl<W: Widget + StyleExt> StyleExt for Motion<W> {
    fn style_mut(&mut self) -> &mut crate::layout::Style {
        self.view.style_mut()
    }
    fn style(&self) -> &crate::layout::Style {
        self.view.style()
    }
}
// Forward native capabilities independently of Motion's own visual opacity layer.
// Root cause: component #[clip]/#[opacity] annotations must keep compiling on a wrapper.
impl<W: Widget + StyleExt + crate::build::Clippable> crate::build::Clippable for Motion<W> {
    fn get_clip_region(&self) -> crate::errors::Result<ClipRegion> {
        self.view.get_clip_region()
    }
    fn begin_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
        self.view.begin_clip(ctx)
    }
    fn end_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.view.end_clip(ctx)
    }
}
impl<W: Widget + StyleExt + crate::build::Opacitable> crate::build::Opacitable for Motion<W> {
    fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool> {
        self.view.begin_opacity(ctx)
    }
    fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.view.end_opacity(ctx)
    }
}
impl<W: Widget + StyleExt + WidgetTraceNode> WidgetTraceNode for Motion<W> {
    fn collect_widget_trace_children(&self, traces: &mut Vec<WidgetTrace>, trace: &str) {
        self.view.collect_widget_trace_children(traces, trace);
    }
    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        self.view.collect_widget_trace_structure(structure);
    }
    fn widget_trace_source(&self) -> WidgetSource {
        self.view.widget_trace_source()
    }
    fn visit_widget_trace_children_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V) {
        self.view.visit_widget_trace_children_mut(visitor);
    }
}
#[cfg(test)]
mod collapse_tests;
#[cfg(all(test, target_os = "windows"))]
mod drag_tests;
#[cfg(all(test, target_os = "windows"))]
mod hover_tests;
#[cfg(all(test, target_os = "windows"))]
mod keyboard_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod reentrancy_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(all(test, target_os = "windows"))]
mod tap_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod variant_tests;

mod presentation;

#[cfg(test)]
mod orchestration_tests;

#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod props_binding_tests;

mod properties;

#[cfg(test)]
mod initial_tests;

#[cfg(test)]
mod auto_tests;

#[cfg(test)]
mod portal_tests;
