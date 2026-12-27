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
            "semantic test frame was invalidated during scene finalization"
        );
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
