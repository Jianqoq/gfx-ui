use super::*;
use crate::{core::event::NO_BUBBLE, layout::visibility::Visibility};
use std::{cell::Cell, rc::Rc};
struct Fixture {
    scene: Scene,
    tree: LayoutTree,
    root: ElementId,
    outer: ElementId,
    owner: ElementId,
    surface: ElementId,
    backdrop: ElementId,
    popup: ElementId,
    inner: ElementId,
    leaf: ElementId,
}
impl Fixture {
    fn new() -> Self {
        let mut tree = LayoutTree::new();
        let ids: Vec<_> = (0..8)
            .map(|_| tree.new_leaf(Default::default()).unwrap())
            .collect();
        let [root, outer, owner, surface, backdrop, popup, inner, leaf] = ids.try_into().unwrap();
        tree.set_children(root, &[outer]).unwrap();
        tree.set_children(outer, &[owner]).unwrap();
        tree.set_children(owner, &[surface]).unwrap();
        tree.set_children(surface, &[backdrop, popup]).unwrap();
        tree.set_children(popup, &[inner]).unwrap();
        tree.set_children(inner, &[leaf]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(root);
        for id in [root, outer, owner, surface, backdrop, popup, inner, leaf] {
            let flags = if [root, outer, inner].contains(&id) {
                Interaction::SCROLLABLE | Interaction::SEMANTIC_SCROLLABLE
            } else {
                Interaction::NONE
            };
            scene.update(
                id,
                Rc::new(Cell::new(NO_BUBBLE)),
                Rc::new(Cell::new(flags)),
                Visibility {
                    self_visible: Rc::new(Cell::new(true)).into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
        }
        Self {
            scene,
            tree,
            root,
            outer,
            owner,
            surface,
            backdrop,
            popup,
            inner,
            leaf,
        }
    }
}
#[test]
fn a_portal_backdrop_routes_to_the_window_instead_of_its_logical_scroll_parent() {
    let mut f = Fixture::new();
    f.scene
        .set_scroll_parent(f.surface, ScrollParent::WindowRoot);
    let hits = [f.backdrop, f.surface, f.owner, f.outer, f.root];
    assert_eq!(f.scene.first_scroll_target(&f.tree, &hits), Some(f.root));
    f.scene.set_document_scroll_lock(f.owner, true);
    assert_eq!(f.scene.first_scroll_target(&f.tree, &hits), None);
    assert_eq!(
        f.scene.first_scroll_target(
            &f.tree,
            &[f.leaf, f.inner, f.popup, f.surface, f.outer, f.root]
        ),
        Some(f.inner)
    );
}
#[test]
fn document_locks_compose_by_logical_owner_and_retire_on_actual_owner_removal() {
    let mut f = Fixture::new();
    f.scene.set_document_scroll_lock(f.owner, true);
    f.scene.set_document_scroll_lock(f.popup, true);
    assert!(f.scene.document_scroll_locked(&f.tree));
    f.scene.set_document_scroll_lock(f.popup, false);
    assert!(f.scene.document_scroll_locked(&f.tree));
    f.scene.remove_component(f.owner);
    assert!(!f.scene.document_scroll_locked(&f.tree));
    assert!(f.scene.document_scroll_locks.is_empty());
    f.scene
        .set_scroll_parent(f.surface, ScrollParent::WindowRoot);
    f.scene.remove_component(f.surface);
    assert!(f.scene.scroll_parents.is_empty());
}

#[test]
fn wheel_and_semantic_remainders_follow_the_same_portal_boundary() {
    let mut f = Fixture::new();
    f.scene
        .set_scroll_parent(f.surface, ScrollParent::WindowRoot);
    for capability in [Interaction::SCROLLABLE, Interaction::SEMANTIC_SCROLLABLE] {
        assert_eq!(
            f.scene
                .next_scroll_target(&f.tree, f.leaf, capability, false),
            Some(f.inner)
        );
        assert_eq!(
            f.scene
                .next_scroll_target(&f.tree, f.inner, capability, false),
            Some(f.root)
        );
        f.scene.set_document_scroll_lock(f.owner, true);
        assert_eq!(
            f.scene
                .next_scroll_target(&f.tree, f.inner, capability, false),
            None
        );
        assert_eq!(
            f.scene
                .next_scroll_target(&f.tree, f.leaf, capability, false),
            Some(f.inner)
        );
        f.scene.set_document_scroll_lock(f.owner, false);
    }
}
#[test]
fn explicit_bubbling_keeps_observers_but_cannot_cross_a_locked_document() {
    let mut f = Fixture::new();
    f.scene
        .set_scroll_parent(f.surface, ScrollParent::WindowRoot);
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.inner, Interaction::SCROLLABLE, true),
        Some(f.popup)
    );
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.popup, Interaction::SCROLLABLE, true),
        Some(f.surface)
    );
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.surface, Interaction::SCROLLABLE, true),
        Some(f.root)
    );
    f.scene.set_document_scroll_lock(f.owner, true);
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.surface, Interaction::SCROLLABLE, true),
        None
    );
    assert!(!f.scene.scroll_input_allowed(&f.tree, f.root));
    assert!(f.scene.scroll_input_allowed(&f.tree, f.inner));
}
#[test]
fn containment_and_clearing_the_override_have_distinct_semantics() {
    let mut f = Fixture::new();
    f.scene.set_scroll_parent(f.surface, ScrollParent::None);
    assert_eq!(
        f.scene
            .first_scroll_target(&f.tree, &[f.backdrop, f.surface, f.outer, f.root]),
        None
    );
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.inner, Interaction::SCROLLABLE, false),
        None
    );
    f.scene.set_scroll_parent(f.surface, ScrollParent::Layout);
    assert!(f.scene.scroll_parents.is_empty());
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.inner, Interaction::SCROLLABLE, false),
        Some(f.outer)
    );
}
#[test]
fn unavailable_lock_owners_do_not_lock_the_document_and_window_redirects_cannot_loop() {
    let mut f = Fixture::new();
    f.scene.set_document_scroll_lock(f.owner, true);
    f.scene
        .flags
        .get_mut(&f.owner)
        .unwrap()
        .visible
        .self_visible = Rc::new(Cell::new(false)).into();
    assert!(!f.scene.document_scroll_locked(&f.tree));
    f.scene
        .flags
        .get_mut(&f.owner)
        .unwrap()
        .visible
        .self_visible = Rc::new(Cell::new(true)).into();
    assert!(f.scene.document_scroll_locked(&f.tree));
    f.scene.set_document_scroll_lock(f.owner, false);
    f.scene.set_scroll_parent(f.root, ScrollParent::WindowRoot);
    assert_eq!(
        f.scene
            .next_scroll_target(&f.tree, f.root, Interaction::SCROLLABLE, false),
        None
    );
    f.scene.flags[&f.root]
        .interaction_flags
        .set(Interaction::NONE);
    f.scene
        .set_scroll_parent(f.surface, ScrollParent::WindowRoot);
    assert_eq!(
        f.scene
            .first_scroll_target(&f.tree, &[f.surface, f.outer, f.root]),
        None
    );
}
