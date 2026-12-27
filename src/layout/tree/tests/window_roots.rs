//! A physical root leaves the owner's flow/hidden walk, never its logical ancestry.
use super::*;
use taffy::{
    AvailableSpace, Dimension, Display, Size, Style as TaffyStyle, prelude::TaffyMaxContent,
};

fn leaf(tree: &mut LayoutTree, width: f32, height: f32) -> ElementId {
    let id = tree.new_leaf(Style::default()).unwrap();
    tree.set_taffy_style(
        id,
        TaffyStyle {
            size: Size {
                width: Dimension::length(width),
                height: Dimension::length(height),
            },
            ..Default::default()
        },
    )
    .unwrap();
    id
}
fn viewport(width: f32, height: f32) -> Size<AvailableSpace> {
    Size {
        width: AvailableSpace::Definite(width),
        height: AvailableSpace::Definite(height),
    }
}
#[test]
fn physical_root_escapes_css_hidden_owner_but_preserves_logical_ancestry() {
    let mut tree = LayoutTree::new();
    let owner = leaf(&mut tree, 120., 80.);
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, surface).unwrap();
    let generation = tree.structure_generation();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.set_taffy_style(
        owner,
        TaffyStyle {
            display: Display::None,
            ..Default::default()
        },
    )
    .unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (0., 0.));
    assert_eq!(tree.size(surface).unwrap(), (60., 20.));
    assert_eq!(tree.parent(surface).unwrap(), Some(owner));
    assert_eq!(tree.children(owner).unwrap(), [surface]);
    assert_eq!(tree.structure_generation(), generation);
}
#[test]
fn physical_root_percentages_use_viewport_and_resize_independently() {
    let mut tree = LayoutTree::new();
    let owner = leaf(&mut tree, 120., 80.);
    let surface = leaf(&mut tree, 0., 0.);
    tree.add_child(owner, surface).unwrap();
    tree.set_taffy_style(
        surface,
        TaffyStyle {
            size: Size {
                width: Dimension::percent(0.5),
                height: Dimension::percent(0.25),
            },
            ..Default::default()
        },
    )
    .unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.disable_rounding();
    for (width, height) in [(900., 600.), (440., 320.), (901., 603.)] {
        tree.compute_layout(owner, viewport(width, height)).unwrap();
        assert_eq!(tree.size(surface).unwrap(), (width * 0.5, height * 0.25));
    }
}
#[test]
fn physical_root_does_not_contribute_to_owner_intrinsics_or_overflow() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let normal = leaf(&mut tree, 40., 15.);
    let surface = leaf(&mut tree, 600., 400.);
    tree.set_children(owner, &[normal, surface]).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (40., 15.));
    assert_eq!(tree.size(surface).unwrap(), (600., 400.));
    assert_eq!(tree.content_size(owner).unwrap(), (40., 15.));
}
#[test]
fn own_css_hidden_root_stays_hidden_and_can_reopen() {
    let mut tree = LayoutTree::new();
    let owner = leaf(&mut tree, 120., 80.);
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    let style = tree.authored_taffy_style(surface).unwrap();
    let mut hidden = style.clone();
    hidden.display = Display::None;
    tree.set_taffy_style(surface, hidden).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(surface).unwrap(), (0., 0.));
    tree.set_taffy_style(surface, style).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(surface).unwrap(), (60., 20.));
}
#[test]
fn disabling_physical_root_restores_ordinary_flow_without_reparenting() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (0., 0.));
    assert!(!tree.set_window_layout_root(surface, true).unwrap());
    assert!(tree.set_window_layout_root(surface, false).unwrap());
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (60., 20.));
    assert_eq!(tree.parent(surface).unwrap(), Some(owner));
}
#[test]
fn candidate_roots_retire_on_rollback_and_committed_roots_cannot_be_mutated() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let generation = tree.structure_generation();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let surface = leaf(&mut tree, 60., 20.);
    assert!(tree.set_window_layout_root(owner, true).is_err());
    tree.set_window_layout_root(surface, true).unwrap();
    tree.rollback_candidate_transaction(transaction).unwrap();
    assert!(!tree.is_window_layout_root(surface));
    assert!(!tree.is_window_layout_root(owner));
    assert_eq!(tree.structure_generation(), generation);
    assert!(tree.set_window_layout_root(surface, true).is_err());
}

#[test]
fn nested_physical_roots_each_use_the_window_containing_block() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let outer = leaf(&mut tree, 120., 80.);
    let inner = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, outer).unwrap();
    tree.add_child(outer, inner).unwrap();
    tree.set_window_layout_root(outer, true).unwrap();
    tree.set_window_layout_root(inner, true).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (0., 0.));
    assert_eq!(tree.size(outer).unwrap(), (120., 80.));
    assert_eq!(tree.size(inner).unwrap(), (60., 20.));
    assert_eq!(tree.parent(inner).unwrap(), Some(outer));
    tree.set_window_layout_root(outer, false).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (120., 80.));
    assert_eq!(tree.size(inner).unwrap(), (60., 20.));
}

#[test]
fn reparenting_a_physical_root_moves_its_computation_to_the_new_scope() {
    let mut tree = LayoutTree::new();
    let first = tree.new_leaf(Style::default()).unwrap();
    let second = tree.new_leaf(Style::default()).unwrap();
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(first, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(first, viewport(900., 600.)).unwrap();
    tree.add_child(second, surface).unwrap();
    let mut style = tree.authored_taffy_style(surface).unwrap();
    style.size.width = Dimension::length(75.);
    tree.set_taffy_style(surface, style).unwrap();
    tree.compute_layout(first, viewport(900., 600.)).unwrap();
    assert!(
        tree.is_dirty(surface).unwrap(),
        "the old scope computed an unrelated root"
    );
    tree.compute_layout(second, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(surface).unwrap(), (75., 20.));
    assert_eq!(tree.children(first).unwrap(), []);
    assert_eq!(tree.parent(surface).unwrap(), Some(second));
}

#[test]
fn changing_visual_sibling_order_refreshes_the_physical_projection() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let a = leaf(&mut tree, 20., 15.);
    let b = leaf(&mut tree, 30., 15.);
    let surface = leaf(&mut tree, 600., 400.);
    tree.set_children(owner, &[a, surface, b]).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.layout(b).unwrap().location.x, 20.);
    let generation = tree.structure_generation();
    tree.set_layout_order(b, -1).unwrap();
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.layout(b).unwrap().location.x, 0.);
    assert_eq!(tree.layout(a).unwrap().location.x, 30.);
    assert_eq!(tree.children(owner).unwrap(), [a, surface, b]);
    assert_eq!(tree.structure_generation(), generation);
    tree.set_children(owner, &[b, surface, a]).unwrap();
    tree.set_layout_order(b, 0).unwrap();
    tree.compute_layout(owner, Size::MAX_CONTENT).unwrap();
    assert_eq!(tree.layout(a).unwrap().location.x, 30.);
}

#[test]
fn candidate_commit_mounts_the_logical_owner_and_its_independent_surface() {
    let mut tree = LayoutTree::new();
    let host = tree.new_leaf(Style::default()).unwrap();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.commit_candidate_children(transaction, host, &[], &[owner])
        .unwrap();
    tree.compute_layout(host, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(host).unwrap(), (0., 0.));
    assert_eq!(tree.size(surface).unwrap(), (60., 20.));
    assert_eq!(tree.parent(surface).unwrap(), Some(owner));
    tree.remove(surface).unwrap();
    tree.compute_layout(host, viewport(900., 600.)).unwrap();
    assert!(!tree.is_window_layout_root(surface));
    assert_eq!(tree.children(owner).unwrap(), []);
}

#[test]
fn removing_a_logical_owner_preserves_native_orphan_and_reattachment_semantics() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let surface = leaf(&mut tree, 60., 20.);
    tree.add_child(owner, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    tree.remove(owner).unwrap();
    assert_eq!(tree.parent(surface).unwrap(), None);
    tree.compute_layout(surface, viewport(300., 200.)).unwrap();
    assert_eq!(tree.size(surface).unwrap(), (60., 20.));
    let new_owner = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(new_owner, surface).unwrap();
    tree.compute_layout(new_owner, viewport(300., 200.))
        .unwrap();
    assert_eq!(tree.size(new_owner).unwrap(), (0., 0.));
    tree.set_window_layout_root(surface, false).unwrap();
    tree.compute_layout(new_owner, viewport(300., 200.))
        .unwrap();
    assert_eq!(tree.size(new_owner).unwrap(), (60., 20.));
}

#[test]
fn stable_frames_reuse_measured_layout_and_noop_registration_keeps_caches() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let surface = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(owner, surface).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    let mut measured = 0;
    let mut run = |tree: &mut LayoutTree| {
        tree.compute_layout_with_measure(owner, viewport(900., 600.), |inputs, _, _, style| {
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.,
                |_, _| {
                    measured += 1;
                    Size {
                        width: 60.,
                        height: 20.,
                    }
                },
            )
        })
        .unwrap();
        measured
    };
    let initial = run(&mut tree);
    assert!(initial > 0);
    for _ in 0..50 {
        assert!(!tree.set_window_layout_root(surface, true).unwrap());
        assert_eq!(
            run(&mut tree),
            initial,
            "stable roots reshaped/re-measured content"
        );
    }
}

#[test]
fn detached_root_and_inline_containment_share_the_official_layout_adapter() {
    let mut tree = LayoutTree::new();
    let owner = tree.new_leaf(Style::default()).unwrap();
    let surface = tree
        .new_leaf(Style {
            contain_inline_size: true.into(),
            ..Default::default()
        })
        .unwrap();
    let child = leaf(&mut tree, 60., 20.);
    // Preserve authored overflow: default flex-shrink would correctly compress this child.
    let mut style = tree.authored_taffy_style(child).unwrap();
    style.flex_shrink = 0.;
    tree.set_taffy_style(child, style).unwrap();
    tree.add_child(owner, surface).unwrap();
    tree.add_child(surface, child).unwrap();
    tree.set_window_layout_root(surface, true).unwrap();
    tree.compute_layout(owner, viewport(900., 600.)).unwrap();
    assert_eq!(tree.size(owner).unwrap(), (0., 0.));
    assert_eq!(tree.size(surface).unwrap(), (0., 20.));
    assert_eq!(tree.size(child).unwrap(), (60., 20.));
}
