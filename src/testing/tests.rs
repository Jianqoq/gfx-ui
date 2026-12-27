use crate::{
    build::{RenderCtx, SceneInfo, Widget},
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    interaction::spatial_index::ClipRegion,
    layout::layout::StyleExt,
    prelude::px,
    scene::scene_ctx::SceneCtx,
};

use super::*;

#[cfg(all(target_os = "macos", feature = "native-window-tests"))]
#[test]
fn native_window_acceptance_rejects_worker_threads_before_opening_a_window() {
    assert!(
        std::thread::spawn(run_native_window_acceptance)
            .join()
            .is_err()
    );
}

struct FinalizeInvalidatingWidget {
    root: Box<Rect>,
    retries_remaining: usize,
    attempts: usize,
}

impl Widget for FinalizeInvalidatingWidget {
    fn root(&self) -> &impl Widget {
        &*self.root
    }

    fn root_mut(&mut self) -> &mut impl Widget {
        &mut *self.root
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.root.hit_test(result, pos, clip_region)
    }

    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.root.contains_point(pos)
    }

    fn build(context: &mut BuildContext<'_>) -> crate::errors::Result<Box<Self>> {
        Ok(Box::new(Self {
            root: Rect::build(context)?,
            retries_remaining: usize::MAX,
            attempts: 0,
        }))
    }

    fn drop_widget(&mut self, context: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.root.drop_widget(context)
    }

    fn drop_events(&mut self, context: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.root.drop_events(context)
    }

    fn drop_animations(&mut self, context: &mut BuildContext<'_>) -> crate::errors::Result<()> {
        self.root.drop_animations(context)
    }

    fn before_compute_layout(
        &mut self,
        context: &mut BuildContext<'_>,
        parent_visible: bool,
    ) -> crate::errors::Result<bool> {
        self.root.before_compute_layout(context, parent_visible)
    }

    fn after_compute_layout(
        &mut self,
        context: &mut SceneCtx<'_>,
    ) -> crate::errors::Result<SceneInfo> {
        let info = self.root.after_compute_layout(context)?;
        self.attempts += 1;
        if self.retries_remaining > 0 {
            self.retries_remaining -= 1;
            context.request_redraw();
        }
        Ok(info)
    }

    fn render(&mut self, context: &mut RenderCtx<'_>) -> crate::build::Recording {
        self.root.render(context)
    }
}

#[test]
fn semantic_snapshot_rejects_a_finalize_invalidated_frame() {
    with_build_context(|context| {
        let mut widget = FinalizeInvalidatingWidget::build(context).unwrap();
        widget.root.width(px(20.0)).height(px(20.0));

        let error = semantic_snapshot(&mut *widget, context, (20.0, 20.0)).unwrap_err();

        assert_eq!(
            error.to_string(),
            "semantic test frame was invalidated during preparation or scene finalization"
        );
    });
}

#[crate::macros::component(hierarchy:root {slot})]
struct LayoutInputFixture {
    #[child]
    root: Rect,
    #[child]
    slot: crate::elements::DynSlot,
}

#[test]
fn layout_input_observers_see_committed_child_mutations_and_retry_before_layout() {
    use crate::var::StateCell;
    use std::{cell::Cell, rc::Rc};
    use taffy::LengthPercentage;

    with_build_context(|ctx| {
        let mut fixture = LayoutInputFixture::build(ctx).unwrap();
        let id = fixture.id();
        let child_host = fixture.slot.id();
        let padding = StateCell::new(LengthPercentage::length(0.0));
        fixture.root.width(px(100.0)).pad_right(&padding);
        let calls = Rc::new(Cell::new(0));
        let call_count = calls.clone();
        let source = padding.clone();
        ctx.on_layout_inputs_prepared(id, move |ctx| {
            call_count.set(call_count.get() + 1);
            let has_child = ctx.tree.node(child_host)?.child_ids().next().is_some();
            let next = LengthPercentage::length(if has_child { 20.0 } else { 0.0 });
            let changed = source.get_val() != next;
            source.set_if_changed(next);
            Ok(changed)
        })
        .unwrap();

        let slot = fixture.slot.handle();
        slot.set_with::<Rect, _>(|child, _| {
            child.height(px(20.0));
            Ok(())
        })
        .unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (100.0, 40.0)).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(id).unwrap().padding.right,
            LengthPercentage::length(20.0)
        );
        assert_eq!(calls.get(), 2);

        slot.clear().unwrap();
        settled_semantic_snapshot(fixture.as_mut(), ctx, (100.0, 40.0)).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(id).unwrap().padding.right,
            LengthPercentage::length(0.0)
        );
        assert_eq!(calls.get(), 4);

        slot.set_with::<Rect, _>(|_, _| Err(anyhow::anyhow!("candidate rejected").into()))
            .unwrap();
        assert!(settled_semantic_snapshot(fixture.as_mut(), ctx, (100.0, 40.0)).is_err());
        assert_eq!(calls.get(), 4);
        ctx.remove(id).unwrap();
        assert!(!ctx.reconcile_layout_inputs().unwrap());
        assert_eq!(calls.get(), 4);
    });
}

#[test]
fn settled_semantics_retry_only_layout_control_flow_with_the_real_frame_limit() {
    with_build_context(|ctx| {
        let mut widget = FinalizeInvalidatingWidget::build(ctx).unwrap();
        widget.root.width(px(20.0)).height(px(20.0));
        widget.retries_remaining = 2;
        settled_semantic_snapshot(widget.as_mut(), ctx, (20.0, 20.0)).unwrap();
        assert_eq!(widget.attempts, 3);
        widget.attempts = 0;
        widget.retries_remaining = usize::MAX;
        assert!(matches!(
            settled_semantic_snapshot(widget.as_mut(), ctx, (20.0, 20.0)),
            Err(crate::errors::AppError::FrameDidNotStabilize { attempts: 64, .. })
        ));
        assert_eq!(widget.attempts, 64);
        widget.attempts = 0;
        let failure = ctx.error_reporter();
        failure.report(anyhow::anyhow!("source rejected"));
        assert_eq!(
            settled_semantic_snapshot(widget.as_mut(), ctx, (20.0, 20.0))
                .unwrap_err()
                .to_string(),
            "source rejected"
        );
        assert_eq!(
            widget.attempts, 0,
            "ordinary source errors must never be retried"
        );
    });
}

#[test]
fn build_context_keeps_fractional_taffy_layout_like_native_windows() {
    with_build_context(|ctx| {
        let mut root = Rect::build(ctx).unwrap();
        root.width(px(41.25)).height(px(25.75));
        root.before_compute_layout(ctx, true).unwrap();
        ctx.compute_layout(root.id(), (120.0, 80.0)).unwrap();
        let layout = ctx.tree.layout(root.id()).unwrap();
        assert_eq!((layout.size.width, layout.size.height), (41.25, 25.75));
    });
}
