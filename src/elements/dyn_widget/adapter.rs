use super::*;

pub(super) trait ErasedWidget {
    fn id(&self) -> ElementId;
    fn paint_order(&self) -> (i32, bool);
    fn portal_capable(&self) -> bool;
    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>);
    fn before_compute_layout(
        &mut self,
        context: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> Result<bool>;
    fn after_compute_layout(&mut self, context: &mut SceneCtx<'_>) -> Result<SceneInfo>;
    fn render(&mut self, context: &mut RenderCtx<'_>) -> Recording;
    fn render_portals(&mut self, context: &mut RenderCtx<'_>) -> Recording;
    fn render_drag_preview(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording<bool>;
    fn render_drag_preview_companions(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording;
    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> Result<bool>;
    fn hit_test_portals(&self, result: &mut BoxHitTestResult, pos: (f32, f32)) -> Result<bool>;
    fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> Result<()>;
    fn drop_events(&mut self, context: &mut BuildContext<'_>) -> Result<()>;
    fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> Result<()>;

    fn collect_widget_trace(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str);
    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure);
    fn visit_widget_trace_mut(&mut self, visitor: &mut dyn ErasedWidgetTraceMutVisitor);
}

impl<W> ErasedWidget for W
where
    W: FrameWidget + 'static,
{
    fn id(&self) -> ElementId {
        Widget::id(self)
    }

    fn paint_order(&self) -> (i32, bool) {
        Widget::get_base(self).paint_order()
    }

    fn portal_capable(&self) -> bool {
        W::HAS_PORTALS
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        Widget::bind_interaction_transform(self, transform);
    }

    fn before_compute_layout(
        &mut self,
        context: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> Result<bool> {
        Widget::before_compute_layout(self, context, parent_visible)
    }

    fn after_compute_layout(&mut self, context: &mut SceneCtx<'_>) -> Result<SceneInfo> {
        Widget::after_compute_layout(self, context)
    }

    fn render(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        context.render_widget(self)
    }

    fn render_portals(&mut self, context: &mut RenderCtx<'_>) -> Recording {
        context.render_widget_portals(self)
    }

    fn render_drag_preview(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording<bool> {
        Widget::render_drag_preview(self, context, source)
    }

    fn render_drag_preview_companions(
        &mut self,
        context: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording {
        Widget::render_drag_preview_companions(self, context, source)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> Result<bool> {
        Widget::hit_presented(self, result, pos, clip_region)
    }

    fn hit_test_portals(&self, result: &mut BoxHitTestResult, pos: (f32, f32)) -> Result<bool> {
        Widget::hit_test_portals(self, result, pos)
    }

    fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_widget(self, context)
    }

    fn drop_events(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_events(self, context)
    }

    fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> Result<()> {
        Widget::drop_animations(self, context)
    }

    fn collect_widget_trace(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        WidgetTraceCollect::collect_widget_trace_into(self, traces, current_trace);
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        WidgetTraceNode::collect_widget_trace_structure(self, structure);
    }

    fn visit_widget_trace_mut(&mut self, visitor: &mut dyn ErasedWidgetTraceMutVisitor) {
        struct Bridge<'a>(&'a mut dyn ErasedWidgetTraceMutVisitor);

        impl WidgetTraceMutVisitor for Bridge<'_> {
            fn visit<T: Widget>(&mut self, widget: &mut T) -> bool {
                self.0.visit_erased(widget)
            }

            fn visit_erased(&mut self, widget: &mut dyn WidgetTraceTarget) -> bool {
                self.0.visit_erased(widget)
            }

            fn is_complete(&self) -> bool {
                self.0.is_complete()
            }
        }

        WidgetTraceCollect::visit_widget_trace_mut(self, &mut Bridge(visitor));
    }
}
