//! Independent viewport layout is opt-in and does not change logical ownership.
use super::*;

impl BuildContext<'_> {
    /// Lay out this live surface against the viewport instead of its logical containing block.
    ///
    /// Logical parents, authored child order, events, lifetime and native visibility remain intact.
    /// Disabling restores ordinary flow and scene ancestry. Native primitives, Motion, dynamic
    /// hosts and generated composites enter an independent scene domain before own transforms.
    /// Manual scene adapters use SceneCtx::layout_child_ctx for the same boundary.
    /// Window-layer painting still requires a Portal.
    pub fn set_window_layout_root(
        &mut self,
        owner: &impl Widget,
        enabled: bool,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self.tree.set_window_layout_root(owner.id(), enabled)? {
            self.redraw_signal.set(true);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use crate::{
        build::Widget, elements::Rect, layout::StyleExt, macros::component, prelude::*,
        testing::with_build_context,
    };
    #[component(hierarchy:root { surface { content } })]
    struct Host {
        #[child]
        root: Rect,
        #[child]
        surface: Rect,
        #[child]
        content: Rect,
    }
    #[test]
    fn native_visibility_and_local_surface_visibility_still_hide_physical_roots() {
        with_build_context(|ctx| {
            let mut host = Host::build(ctx).unwrap();
            host.root.width(px(120.)).height(px(80.));
            host.surface.width(px(60.)).height(px(20.));
            host.content.width(px(15.)).height(px(10.));
            ctx.set_window_layout_root(host.surface.as_ref(), true)
                .unwrap();
            for (owner_visible, surface_visible, expected) in [
                (true, true, (60., 20.)),
                (false, true, (0., 0.)),
                (true, false, (0., 0.)),
                (true, true, (60., 20.)),
            ] {
                host.root.visible(owner_visible);
                host.surface.visible(surface_visible);
                host.before_compute_layout(ctx, true).unwrap();
                ctx.compute_layout(host.id(), (300., 200.)).unwrap();
                assert_eq!(ctx.tree.size(host.surface.id()).unwrap(), expected);
            }
        });
    }
    #[test]
    fn registration_validates_actual_window_and_stale_owners_before_mutation() {
        with_build_context(|ctx| {
            let local = Rect::build(ctx).unwrap();
            ctx.redraw_signal.set(false);
            with_build_context(|other| {
                let foreign = Rect::build(other).unwrap();
                assert_eq!(foreign.id(), local.id());
                assert!(ctx.set_window_layout_root(foreign.as_ref(), true).is_err());
                assert!(other.set_window_layout_root(local.as_ref(), true).is_err());
            });
            assert!(!ctx.redraw_signal.get());
            assert!(!ctx.tree.is_window_layout_root(local.id()));
            ctx.set_window_layout_root(local.as_ref(), true).unwrap();
            assert!(ctx.redraw_signal.get());
            ctx.redraw_signal.set(false);
            ctx.set_window_layout_root(local.as_ref(), true).unwrap();
            assert!(
                !ctx.redraw_signal.get(),
                "no-op registration requested another frame"
            );
            ctx.remove(local.id()).unwrap();
            assert!(ctx.set_window_layout_root(local.as_ref(), true).is_err());
            assert!(!ctx.tree.is_window_layout_root(local.id()));
        });
    }
    #[test]
    fn dynamic_candidate_can_register_only_its_own_layout_root() {
        with_build_context(|ctx| {
            let committed = Rect::build(ctx).unwrap();
            let transaction = ctx.begin_candidate_transaction().unwrap();
            let candidate = Rect::build(ctx).unwrap();
            assert!(
                ctx.set_window_layout_root(committed.as_ref(), true)
                    .is_err()
            );
            ctx.set_window_layout_root(candidate.as_ref(), true)
                .unwrap();
            let id = candidate.id();
            ctx.rollback_candidate_transaction(transaction).unwrap();
            assert!(!ctx.tree.is_window_layout_root(id));
            assert!(ctx.tree.has_node(committed.id()));
        });
    }
}
