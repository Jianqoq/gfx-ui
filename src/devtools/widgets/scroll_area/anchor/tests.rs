use super::*;

fn node(id: u64, start: f32, extent: f32, depth: usize) -> LayoutNode {
    LayoutNode {
        id: ElementId::new(id),
        y: start,
        height: extent,
        depth,
    }
}

fn layout(nodes: &[LayoutNode]) -> AnchorLayout {
    AnchorLayout {
        nodes: nodes.to_vec(),
        positions: nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index))
            .collect(),
    }
}

#[test]
fn relayout_preserves_the_first_surviving_visible_node() {
    let mut state = AnchorState::default();
    let before = layout(&[
        node(1, 0.0, 40.0, 1),
        node(2, 40.0, 40.0, 1),
        node(3, 80.0, 40.0, 1),
    ]);
    state.capture(&before, 50.0, 0.0, 80.0);
    let inserted = layout(&[
        node(9, 0.0, 30.0, 1),
        node(1, 30.0, 40.0, 1),
        node(2, 70.0, 40.0, 1),
        node(3, 110.0, 40.0, 1),
    ]);
    assert_eq!(state.desired_offset(&inserted, 50.0, 0.0), Some(80.0));
    let removed = layout(&[node(1, 0.0, 40.0, 1), node(3, 40.0, 40.0, 1)]);
    assert_eq!(state.desired_offset(&removed, 50.0, 0.0), Some(10.0));
    assert_eq!(
        state.desired_offset(&inserted, 60.0, 0.0),
        None,
        "explicit scroll wins"
    );
}

#[test]
fn nested_content_prefers_the_deepest_node_and_respects_viewport_padding() {
    let mut state = AnchorState::default();
    let before = layout(&[node(1, 0.0, 160.0, 1), node(2, 20.0, 40.0, 2)]);
    state.capture(&before, 30.0, 5.0, 80.0);
    let after = layout(&[node(1, 0.0, 160.0, 1), node(2, 45.0, 40.0, 2)]);
    assert_eq!(state.desired_offset(&after, 30.0, 10.0), Some(50.0));
    state.capture(&before, 0.0, 5.0, 80.0);
    assert_eq!(state.desired_offset(&after, 0.0, 10.0), None);
}

#[test]
fn empty_anchor_set_settles_until_the_offset_changes() {
    let mut state = AnchorState::default();
    let empty = layout(&[]);
    state.capture(&empty, 10.0, 0.0, 100.0);
    assert!(!state.needs_capture(10.0));
    assert!(state.needs_capture(20.0));
    assert_eq!(state.desired_offset(&empty, 10.0, 0.0), None);
}
