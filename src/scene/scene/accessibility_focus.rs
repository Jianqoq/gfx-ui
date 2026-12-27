//! Native focus capability and activation-owner policy are separate from pointer/Tab focus.
use super::Scene;
use crate::{ids::ElementId, interaction::flags::Interaction};
impl Scene {
    pub(crate) fn clear_accessibility_focus_handler(&mut self, id: ElementId) {
        if let Some(flags) = self.flags.get(&id) {
            let mut interaction = flags.interaction_flags.get();
            interaction.set(Interaction::ACCESSIBILITY_FOCUSABLE, false);
            flags.interaction_flags.set(interaction);
        }
    }
}
#[cfg(test)]
mod tests {
    use crate::{
        build::Widget,
        elements::Rect,
        layout::StyleExt,
        macros::component,
        prelude::*,
        testing::{semantic_snapshot, with_build_context},
    };
    #[component(hierarchy:root {owner option})]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        owner: Rect,
        #[child]
        option: Rect,
    }
    #[test]
    fn composite_native_focus_capability_and_owner_policy_do_not_add_a_pointer_focus_target() {
        with_build_context(|ctx| {
            let mut widget = Fixture::build(ctx).unwrap();
            widget.root.width(px(300.)).height(px(200.));
            widget.owner.width(px(100.)).height(px(24.));
            widget.owner.on_activated(ctx, |_| Ok(()));
            widget.option.width(px(100.)).height(px(24.));
            widget.option.on_activated_preserving_focus(ctx, |_| Ok(()));
            widget
                .option
                .on_accessibility_focus_requested(ctx, |_| Ok(()));
            widget
                .option
                .semantics_handle()
                .set_accessibility_activation_focus(widget.owner.id());
            let first = semantic_snapshot(widget.as_mut(), ctx, (300., 200.)).unwrap();
            ctx.scene.set_focus_root(widget.id());
            let id = widget.option.id();
            let semantic_id = crate::semantics::AutomationNodeId(id.as_u64());
            assert!(first.node(semantic_id).unwrap().focusable);
            assert!(!ctx.scene.focus_target_is_available(ctx.tree, id));
            assert_eq!(
                ctx.scene.accessibility_activation_focus(id).unwrap().read(),
                Some(widget.owner.id())
            );
            widget.option.semantic_disabled(true);
            let live = ctx
                .scene
                .automation_snapshot(ctx.tree, widget.id())
                .unwrap();
            assert!(
                !live.node(semantic_id).unwrap().focusable,
                "a metadata handle must exist before adding disabled state between layouts"
            );
            widget
                .option
                .semantics_handle()
                .clear_accessibility_activation_focus();
            assert!(ctx.scene.accessibility_activation_focus(id).is_none());
            widget.option.semantic_disabled(false);
            widget.option.drop_events(ctx).unwrap();
            let retired = semantic_snapshot(widget.as_mut(), ctx, (300., 200.)).unwrap();
            assert!(!retired.node(semantic_id).unwrap().focusable);
        });
    }
    #[test]
    fn queued_input_focus_observes_visibility_replacement_before_another_layout() {
        with_build_context(|ctx| {
            let mut root = Rect::build(ctx).unwrap();
            root.width(px(100.)).height(px(24.));
            root.on_activated(ctx, |_| Ok(()));
            semantic_snapshot(root.as_mut(), ctx, (200., 100.)).unwrap();
            ctx.scene.set_focus_root(root.id());
            assert!(
                ctx.scene
                    .request_focus_with_visibility(ctx.tree, root.id(), true)
            );
            root.visible(false);
            assert!(ctx.scene.take_pending_focus_event(ctx.tree).is_none());
            assert_eq!(ctx.scene.focused_component, None);
            root.visible(true);
            assert!(
                ctx.scene
                    .request_focus_with_visibility(ctx.tree, root.id(), true)
            );
            assert!(ctx.scene.take_pending_focus_event(ctx.tree).is_some());
            assert_eq!(ctx.scene.focused_component, Some(root.id()));
        });
    }
}
