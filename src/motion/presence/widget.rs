use super::*;
use crate::{
    build::{SceneInfo, WidgetSource, WidgetTrace, WidgetTraceMutVisitor, WidgetTraceStructure},
    core::RenderCtx,
    hit_test::result::BoxHitTestResult,
    interaction::spatial_index::ClipRegion,
    rendering::recording::Recording,
    scene::scene_ctx::SceneCtx,
    var::StateCell,
};
use peniko::kurbo::Affine;

impl<K: Ord + Clone + 'static> Widget for AnimatePresence<K> {
    const HAS_PORTALS: bool = true;
    fn root(&self) -> &impl Widget {
        self.view.as_ref()
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self.view.as_mut()
    }
    fn build(ctx: &mut BuildContext<'_>) -> crate::errors::Result<Box<Self>> {
        Ok(Box::new(Self {
            view: DynChildren::build(ctx)?,
            scope: ctx.tree.scope().clone(),
            alive: true,
            dirty: false,
            model: gfx_motion::presence::Presence::new(PresenceMode::Sync),
            requested: Vec::new(),
            factories: BTreeMap::new(),
            mounted: BTreeMap::new(),
            pending: None,
        }))
    }
    fn before_compute_layout(
        &mut self,
        ctx: &mut BuildContext<'_>,
        visible: bool,
    ) -> crate::errors::Result<bool> {
        if !self.alive || &self.scope != ctx.tree.scope() {
            return Err(anyhow::anyhow!("presence host belongs to another window").into());
        }
        self.poll()?;
        self.plan(ctx)?;
        let visible = self.view.before_compute_layout(ctx, visible)?;
        if self.poll()? {
            // A structural commit publishes the membership before the frame is exposed.
            // Preparing again uses the same safe-phase snapshot, never a new mutation epoch.
            self.view.before_compute_layout(ctx, visible)?;
        }
        Ok(visible)
    }
    fn after_compute_layout(&mut self, ctx: &mut SceneCtx<'_>) -> crate::errors::Result<SceneInfo> {
        self.view.after_compute_layout(ctx)
    }
    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        self.view.render(ctx)
    }
    fn render_portals(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        self.view.render_portals(ctx)
    }
    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: crate::ids::ElementId,
    ) -> Recording<bool> {
        self.view.render_drag_preview(ctx, source)
    }
    fn render_drag_preview_companions(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: crate::ids::ElementId,
    ) -> Recording {
        self.view.render_drag_preview_companions(ctx, source)
    }
    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.view.bind_interaction_transform(transform);
    }
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.view.contains_point(pos)
    }
    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.view.hit_test(result, pos, clip)
    }
    fn hit_test_portals(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> crate::errors::Result<bool> {
        self.view.hit_test_portals(result, pos)
    }
    fn drop_widget(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        if !self.alive {
            return Ok(());
        }
        let result = self.view.drop_widget(ctx);
        // Actual removal retires unmounted Wait factories as well as live child widgets.
        // Keeping this host value/control alive must not retain application resources.
        self.alive = false;
        self.factories.clear();
        self.mounted.clear();
        self.pending = None;
        self.requested.clear();
        self.model = gfx_motion::presence::Presence::new(PresenceMode::Sync);
        result
    }
    fn drop_events(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.view.drop_events(ctx)
    }
    fn drop_animations(&mut self, ctx: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.view.drop_animations(ctx)
    }
}
impl<K: Ord + Clone + 'static> StyleExt for AnimatePresence<K> {
    fn style(&self) -> &crate::layout::Style {
        self.view.style()
    }
    fn style_mut(&mut self) -> &mut crate::layout::Style {
        self.view.style_mut()
    }
}
impl<K: Ord + Clone + 'static> WidgetTraceNode for AnimatePresence<K> {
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
