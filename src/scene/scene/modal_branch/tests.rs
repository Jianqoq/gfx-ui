use super::*;
use crate::{
    interaction::flags::Interaction,
    layout::visibility::Visibility,
    scene::focus_scope::{FocusScopeInitialFocus, FocusScopeOptions},
    semantics::{AutomationBounds, SemanticRole, SemanticsHandle},
};
use std::{cell::Cell, rc::Rc};

struct Fixture {
    scene: Scene,
    tree: LayoutTree,
    root: ElementId,
    modal: ElementId,
    background: ElementId,
    branch: ElementId,
    action: ElementId,
    nested: ElementId,
    branch_visible: Rc<Cell<bool>>,
}
impl Fixture {
    fn new() -> Self {
        let mut tree = LayoutTree::new();
        let ids: Vec<_> = (0..6)
            .map(|_| tree.new_leaf(Default::default()).unwrap())
            .collect();
        let [root, modal, background, branch, action, nested] = ids.try_into().unwrap();
        tree.set_children(root, &[modal, background, branch])
            .unwrap();
        tree.set_children(branch, &[action, nested]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(root);
        let branch_visible = Rc::new(Cell::new(true));
        for id in [root, modal, background, branch, action, nested] {
            let flags = if id == branch {
                Interaction::MODAL_BRANCH
            } else {
                Interaction::FOCUSABLE | Interaction::ACTIVATABLE
            };
            scene.update(
                id,
                Rc::new(Cell::new(0)),
                Rc::new(Cell::new(flags)),
                Visibility {
                    self_visible: if id == branch {
                        branch_visible.clone()
                    } else {
                        Rc::new(Cell::new(true))
                    }
                    .into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
            let metadata = SemanticsHandle::default();
            metadata.set_role(if id == modal {
                SemanticRole::Dialog
            } else {
                SemanticRole::Group
            });
            scene.update_semantics(id, Some(metadata), AutomationBounds::new(0., 0., 20., 20.));
        }
        assert!(scene.activate_focus_scope_with_options(
            &tree,
            modal,
            FocusScopeOptions {
                initial_focus: FocusScopeInitialFocus::Preserve,
                ..Default::default()
            }
        ));
        Self {
            scene,
            tree,
            root,
            modal,
            background,
            branch,
            action,
            nested,
            branch_visible,
        }
    }
    fn present(&self, id: ElementId) -> bool {
        self.scene
            .automation_snapshot(&self.tree, self.root)
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.id.0 == id.as_u64())
    }
    fn boundary_allows(&self, id: ElementId) -> bool {
        self.present(id)
            && self.scene.focus_target_is_available(&self.tree, id)
            && self.scene.is_in_active_pointer_scope(&self.tree, id)
    }
}

#[test]
fn explicit_modal_branch_joins_semantics_pointer_and_focus_without_exposing_background() {
    let f = Fixture::new();
    assert!(f.present(f.modal));
    assert!(f.boundary_allows(f.action));
    assert!(!f.boundary_allows(f.background));
    assert!(!f.present(f.root));
    assert_eq!(f.scene.active_focus_scope_root(&f.tree), Some(f.modal));
    assert_eq!(f.scene.active_semantic_scope_root(&f.tree), Some(f.modal));
    assert_eq!(
        f.scene.focused_component, None,
        "branch registration must not steal focus"
    );
}

#[test]
fn changing_branch_policy_takes_effect_and_retirement_cannot_leave_a_global_exception() {
    let mut f = Fixture::new();
    let flags = f.scene.flags[&f.branch].interaction_flags.clone();
    let original = flags.get();
    let mut disabled = original;
    disabled.set(Interaction::MODAL_BRANCH, false);
    flags.set(disabled);
    assert!(
        !f.boundary_allows(f.action),
        "clear must affect a previously indexed branch"
    );
    flags.set(original);
    assert!(f.boundary_allows(f.action));
    f.scene.remove_component(f.branch);
    assert!(f.scene.modal_branches.is_empty());
    assert!(!f.boundary_allows(f.action));
}

#[test]
fn hidden_disabled_detached_and_presentation_only_branch_ancestors_remain_unavailable() {
    let mut f = Fixture::new();
    let flags = f.scene.flags[&f.branch].interaction_flags.clone();
    let original = flags.get();
    let mut disabled = original;
    disabled.set_enabled(false);
    flags.set(disabled);
    assert!(!f.boundary_allows(f.action));
    flags.set(original);
    let visible = f.branch_visible.clone();
    visible.set(false);
    assert!(!f.boundary_allows(f.action));
    visible.set(true);
    f.scene
        .presentation_only
        .insert(f.branch, super::super::RetainedPresentation::PaintOnly);
    assert!(!f.boundary_allows(f.action));
    f.scene.presentation_only.remove(&f.branch);
    f.tree
        .set_children(f.root, &[f.modal, f.background])
        .unwrap();
    assert!(!f.boundary_allows(f.action));
}

#[test]
fn nested_branch_projection_is_deduplicated_and_does_not_escape_its_own_nested_modal() {
    let mut f = Fixture::new();
    let flags = f.scene.flags[&f.nested].interaction_flags.clone();
    let mut branch = flags.get();
    branch.set(Interaction::MODAL_BRANCH, true);
    flags.set(branch);
    f.scene.modal_branches.insert(f.nested);
    let snapshot = f.scene.automation_snapshot(&f.tree, f.root).unwrap();
    assert_eq!(snapshot.roots.len(), 2);
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .filter(|node| node.id.0 == f.nested.as_u64())
            .count(),
        1
    );
    // A modal opened inside a global surface must still isolate its sibling controls.
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions {
            initial_focus: FocusScopeInitialFocus::Preserve,
            ..Default::default()
        }
    ));
    assert!(!f.boundary_allows(f.action));
    assert!(f.present(f.nested));
    assert_eq!(
        f.scene
            .automation_snapshot(&f.tree, f.root)
            .unwrap()
            .roots
            .len(),
        1
    );
}

#[crate::macros::component(hierarchy:root {modal branch {action}})]
struct NativeBranchTree {
    #[child]
    root: crate::elements::Rect,
    #[child]
    modal: crate::elements::Rect,
    #[child]
    branch: crate::elements::Rect,
    #[child]
    action: crate::elements::Rect,
}

#[test]
fn runtime_branch_declaration_updates_the_real_scene_without_changing_layout_topology() {
    use crate::{
        build::Widget,
        layout::StyleExt,
        prelude::*,
        testing::{settled_semantic_snapshot, with_build_context},
    };
    with_build_context(|ctx| {
        let mut root = NativeBranchTree::build(ctx).unwrap();
        root.width(px(200.)).height(px(100.));
        root.modal
            .width(px(20.))
            .height(px(20.))
            .automation_id("modal");
        root.branch.width(px(20.)).height(px(20.));
        root.action
            .width(px(20.))
            .height(px(20.))
            .automation_id("action");
        ctx.scene.set_focus_root(root.id());
        settled_semantic_snapshot(root.as_mut(), ctx, (200., 100.)).unwrap();
        assert!(ctx.activate_focus_scope_with_options(
            root.modal.id(),
            FocusScopeOptions {
                initial_focus: FocusScopeInitialFocus::Preserve,
                ..Default::default()
            }
        ));
        let generation = ctx.tree.structure_generation();
        let before = settled_semantic_snapshot(root.as_mut(), ctx, (200., 100.)).unwrap();
        assert!(before.unique_node_by_automation_id("action").is_none());
        root.branch.interaction_handle().set_modal_branch(true);
        let after = settled_semantic_snapshot(root.as_mut(), ctx, (200., 100.)).unwrap();
        assert!(after.unique_node_by_automation_id("action").is_some());
        assert_eq!(ctx.tree.structure_generation(), generation);
        root.branch.interaction_handle().set_modal_branch(false);
        let cleared = settled_semantic_snapshot(root.as_mut(), ctx, (200., 100.)).unwrap();
        assert!(cleared.unique_node_by_automation_id("action").is_none());
        assert!(ctx.scene.modal_branches.is_empty());
    });
}
