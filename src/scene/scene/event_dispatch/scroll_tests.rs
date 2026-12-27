use std::{cell::Cell, rc::Rc};

use super::*;
use crate::{core::event::NO_BUBBLE, layout::visibility::Visibility};

fn visible() -> Visibility {
    Visibility {
        self_visible: Rc::new(Cell::new(true)).into(),
        parent_visible: Rc::new(Cell::new(true)),
    }
}

// Regression: only a non-zero boundary remainder may search for another scrollable ancestor;
// a fully consumed inner wheel event must stop at that viewport.
#[test]
fn fully_consumed_scroll_delta_stops_bubbling() {
    assert!(!has_scroll_delta(0.0, 0.0));
    assert!(has_scroll_delta(1.0, 0.0));
    assert!(has_scroll_delta(0.0, -1.0));
}

// Regression: generic wheel bubbling is opt-in, so boundary chaining must explicitly locate the
// nearest live scroll owner and skip disabled or hidden intermediate owners.
#[test]
fn wheel_chaining_selects_the_nearest_enabled_scrollable_ancestor() {
    let mut tree = LayoutTree::new();
    let outer = tree.new_leaf(Default::default()).unwrap();
    let inner = tree.new_leaf(Default::default()).unwrap();
    let leaf = tree.new_leaf(Default::default()).unwrap();
    tree.set_children(outer, &[inner]).unwrap();
    tree.set_children(inner, &[leaf]).unwrap();

    let mut scene = Scene::default();
    scene.update(
        outer,
        Rc::new(Cell::new(NO_BUBBLE)),
        Rc::new(Cell::new(Interaction::SCROLLABLE)),
        visible(),
    );
    scene.update(
        inner,
        Rc::new(Cell::new(NO_BUBBLE)),
        Rc::new(Cell::new(Interaction::SCROLLABLE)),
        visible(),
    );
    assert_eq!(
        nearest_scrollable_ancestor(&scene, &tree, leaf),
        Some(inner)
    );

    scene.flags[&inner]
        .interaction_flags
        .set(Interaction::SCROLLABLE | Interaction::DISABLED);
    assert_eq!(
        nearest_scrollable_ancestor(&scene, &tree, leaf),
        Some(outer)
    );

    scene.flags[&inner]
        .interaction_flags
        .set(Interaction::SCROLLABLE);
    scene.flags.get_mut(&inner).unwrap().visible.self_visible = Rc::new(Cell::new(false)).into();
    assert_eq!(
        nearest_scrollable_ancestor(&scene, &tree, leaf),
        Some(outer)
    );
}

// Regression: nested scroll chaining must not bypass an explicitly requested generic Wheel bubble
// path. The direct parent gets the remainder first; that parent's dispatch can then continue to the
// nearest scrolling ancestor if it leaves any delta unconsumed.
#[test]
fn wheel_propagation_preserves_the_explicit_immediate_parent() {
    let mut tree = LayoutTree::new();
    let outer = tree.new_leaf(Default::default()).unwrap();
    let observer = tree.new_leaf(Default::default()).unwrap();
    let leaf = tree.new_leaf(Default::default()).unwrap();
    tree.set_children(outer, &[observer]).unwrap();
    tree.set_children(observer, &[leaf]).unwrap();

    let mut scene = Scene::default();
    scene.update(
        outer,
        Rc::new(Cell::new(NO_BUBBLE)),
        Rc::new(Cell::new(Interaction::SCROLLABLE)),
        visible(),
    );
    scene.update(
        leaf,
        Rc::new(Cell::new(BUBBLE_WHEEL)),
        Rc::new(Cell::new(Interaction::SCROLLABLE)),
        visible(),
    );

    assert_eq!(
        wheel_propagation_target(&scene, &tree, leaf),
        Some(observer)
    );
    assert_eq!(
        wheel_propagation_target(&scene, &tree, observer),
        Some(outer)
    );
}
