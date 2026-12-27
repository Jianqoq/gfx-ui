use gfx_ui::{
    build::{BuildContext, Widget},
    elements::{DynChildren, Rect},
    layout::StyleExt,
    macros::component,
    prelude::*,
    semantics::SemanticRole,
    testing::{semantic_snapshot, with_build_context},
    var::StateCell,
};

#[component(hierarchy:root {rows},after_prepare:observe)]
struct PreparedHost {
    #[child]
    root: Rect,
    #[child]
    rows: DynChildren,
    #[default(StateCell::new(usize::MAX))]
    observed: StateCell<usize>,
}
impl PreparedHost {
    fn observe(&mut self, _: &BuildContext) -> gfx_ui::errors::Result<()> {
        self.observed
            .set_if_changed(self.rows.child_order_snapshot().get().len());
        Ok(())
    }
}

#[test]
fn prepared_hook_observes_committed_children_in_the_same_layout_pass_even_when_hidden() {
    with_build_context(|ctx| {
        let mut host = PreparedHost::build(ctx).unwrap();
        host.root.width(px(200.0)).height(px(100.0));
        let (first, _) = host
            .rows
            .handle()
            .push_with::<Rect, _>(|rect, _| {
                rect.width(px(10.0)).height(px(10.0));
                Ok(())
            })
            .unwrap();
        semantic_snapshot(host.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(host.observed.get_val(), 1);
        host.root.visible(false);
        host.rows.handle().remove(first).unwrap();
        semantic_snapshot(host.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(host.observed.get_val(), 0);
    });
}

#[test]
fn radio_group_exposes_its_role_and_live_required_state_without_making_the_group_a_tab_stop() {
    with_build_context(|ctx| {
        let mut group = Rect::build(ctx).unwrap();
        let required = StateCell::new(true);
        group
            .width(px(120.0))
            .height(px(40.0))
            .semantic_role(SemanticRole::RadioGroup)
            .accessible_name("Options")
            .semantic_required(&required);
        let before = semantic_snapshot(group.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(before.nodes[0].role, SemanticRole::RadioGroup);
        assert_eq!(before.nodes[0].required, Some(true));
        assert!(!before.nodes[0].focusable);
        required.set(false);
        let after = semantic_snapshot(group.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(before.nodes[0].id, after.nodes[0].id);
        assert_eq!(after.nodes[0].required, Some(false));
    });
}

#[test]
fn semantic_disabling_preserves_aria_style_focus_capability_while_removing_actions() {
    with_build_context(|ctx| {
        let mut control = Rect::build(ctx).unwrap();
        let disabled = StateCell::new(true);
        control
            .width(px(16.0))
            .height(px(16.0))
            .semantic_role(SemanticRole::RadioButton)
            .semantic_disabled(&disabled);
        control.on_focused(ctx, |_| Ok(()));
        control.on_activated(ctx, |_| Ok(()));
        let before = semantic_snapshot(control.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!(before.nodes[0].disabled);
        assert!(before.nodes[0].focusable);
        assert!(!before.nodes[0].invokable);
        disabled.set(false);
        let after = semantic_snapshot(control.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!(!after.nodes[0].disabled);
        assert!(after.nodes[0].focusable);
        assert!(after.nodes[0].invokable);
    });
}

#[test]
fn layout_scopes_survive_tree_moves_and_never_alias_other_windows() {
    let first = gfx_ui::layout::LayoutTree::new();
    let identity = first.scope().clone();
    let moved = Box::new(first);
    assert_eq!(moved.scope(), &identity);
    let other = gfx_ui::layout::LayoutTree::new();
    assert_ne!(other.scope(), &identity);
    drop(moved);
    assert_ne!(gfx_ui::layout::LayoutTree::new().scope(), &identity);
}

#[test]
fn required_rebinding_and_clearing_retire_the_previous_source() {
    with_build_context(|ctx| {
        let mut group = Rect::build(ctx).unwrap();
        let old = StateCell::new(true);
        let new = StateCell::new(false);
        group
            .width(px(100.0))
            .height(px(40.0))
            .semantic_role(SemanticRole::RadioGroup)
            .semantic_required(&old);
        let before = semantic_snapshot(group.as_mut(), ctx, (200.0, 100.0)).unwrap();
        group.semantic_required(&new);
        old.set(false);
        old.set(true);
        let next = semantic_snapshot(group.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(before.nodes[0].id, next.nodes[0].id);
        assert_eq!(next.nodes[0].required, Some(false));
        group.semantics_handle().clear_required();
        new.set(true);
        assert_eq!(
            semantic_snapshot(group.as_mut(), ctx, (200.0, 100.0))
                .unwrap()
                .nodes[0]
                .required,
            None
        );
    });
}
#[component(hierarchy:root,prepare:prepare)]
struct FalliblePreparedChild {
    #[child]
    root: Rect,
    #[default(StateCell::new(false))]
    fail: StateCell<bool>,
}
impl FalliblePreparedChild {
    fn prepare(&mut self, _: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        if self.fail.get_val() {
            return Err(anyhow::anyhow!("child prepare failed").into());
        }
        Ok(())
    }
}
#[component(hierarchy:root {child},after_prepare:after)]
struct FalliblePreparedOwner {
    #[child]
    root: Rect,
    #[child]
    child: FalliblePreparedChild,
    #[default(StateCell::new(0))]
    calls: StateCell<u32>,
    #[default(StateCell::new(false))]
    fail: StateCell<bool>,
}
impl FalliblePreparedOwner {
    fn after(&mut self, _: &BuildContext) -> gfx_ui::errors::Result<()> {
        self.calls.set(self.calls.get_val() + 1);
        if self.fail.get_val() {
            return Err(anyhow::anyhow!("owner after_prepare failed").into());
        }
        Ok(())
    }
}
#[test]
fn after_prepare_propagates_errors_and_never_observes_a_failed_child_traversal() {
    with_build_context(|ctx| {
        let mut owner = FalliblePreparedOwner::build(ctx).unwrap();
        owner.root.width(px(100.0)).height(px(40.0));
        owner.child.fail.set(true);
        assert!(semantic_snapshot(owner.as_mut(), ctx, (200.0, 100.0)).is_err());
        assert_eq!(owner.calls.get_val(), 0);
        owner.child.fail.set(false);
        owner.fail.set(true);
        assert!(semantic_snapshot(owner.as_mut(), ctx, (200.0, 100.0)).is_err());
        assert_eq!(owner.calls.get_val(), 1);
        owner.fail.set(false);
        semantic_snapshot(owner.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert_eq!(owner.calls.get_val(), 2);
    });
}
