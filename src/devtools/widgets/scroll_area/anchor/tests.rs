use super::*;

fn node(id: u64, start: f32, extent: f32, depth: usize) -> LayoutNode {
    LayoutNode {
        id: ElementId::new(id),
        x: 0.0,
        y: start,
        width: 100.0,
        height: extent,
        depth,
        order: id as usize,
    }
}

fn horizontal_node(id: u64, start: f32, extent: f32) -> LayoutNode {
    LayoutNode {
        id: ElementId::new(id),
        x: start,
        y: 0.0,
        width: extent,
        height: 100.0,
        depth: 1,
        order: id as usize,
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
fn insertion_before_the_anchor_preserves_its_viewport_position() {
    let mut axis = AxisAnchor::default();
    let before = [
        node(1, 0.0, 40.0, 1),
        node(2, 40.0, 40.0, 1),
        node(3, 80.0, 40.0, 1),
    ];
    axis.capture(ScrollAnchor::Automatic, &before, false, 50.0, 0.0, 80.0);
    let after = [
        node(9, 0.0, 30.0, 1),
        node(1, 30.0, 40.0, 1),
        node(2, 70.0, 40.0, 1),
        node(3, 110.0, 40.0, 1),
    ];

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Automatic,
            &layout(&after),
            false,
            50.0,
            0.0,
        ),
        Some(80.0)
    );
}

#[test]
fn removal_of_the_primary_anchor_falls_back_to_a_surviving_visible_node() {
    let mut axis = AxisAnchor::default();
    let before = [
        node(1, 0.0, 40.0, 1),
        node(2, 40.0, 40.0, 1),
        node(3, 80.0, 40.0, 1),
    ];
    axis.capture(ScrollAnchor::Automatic, &before, false, 50.0, 0.0, 80.0);
    let after = [node(1, 0.0, 40.0, 1), node(3, 40.0, 40.0, 1)];

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Automatic,
            &layout(&after),
            false,
            50.0,
            0.0,
        ),
        Some(10.0)
    );
}

#[test]
fn horizontal_anchoring_uses_the_same_axis_neutral_geometry() {
    let mut axis = AxisAnchor::default();
    let before = [
        horizontal_node(1, 0.0, 40.0),
        horizontal_node(2, 40.0, 40.0),
    ];
    axis.capture(ScrollAnchor::Automatic, &before, true, 50.0, 0.0, 60.0);
    let after = [
        horizontal_node(9, 0.0, 25.0),
        horizontal_node(1, 25.0, 40.0),
        horizontal_node(2, 65.0, 40.0),
    ];

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Automatic,
            &layout(&after),
            true,
            50.0,
            0.0,
        ),
        Some(75.0)
    );
}

#[test]
fn an_explicit_scroll_invalidates_the_previous_automatic_anchor() {
    let mut axis = AxisAnchor::default();
    let nodes = [node(1, 0.0, 40.0, 1), node(2, 40.0, 40.0, 1)];
    axis.capture(ScrollAnchor::Automatic, &nodes, false, 20.0, 0.0, 60.0);

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Automatic,
            &layout(&nodes),
            false,
            30.0,
            0.0,
        ),
        None
    );
}

#[test]
fn automatic_anchoring_keeps_the_leading_edge_at_zero() {
    let mut axis = AxisAnchor::default();
    let before = [node(1, 0.0, 40.0, 1)];
    axis.capture(ScrollAnchor::Automatic, &before, false, 0.0, 0.0, 40.0);
    let after = [node(9, 0.0, 30.0, 1), node(1, 30.0, 40.0, 1)];

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Automatic,
            &layout(&after),
            false,
            0.0,
            0.0,
        ),
        None
    );
}

#[test]
fn explicit_element_anchoring_also_operates_at_the_leading_edge() {
    let mut axis = AxisAnchor::default();
    let before = [node(1, 0.0, 40.0, 1)];
    axis.capture(
        ScrollAnchor::Element(ElementId::new(1)),
        &before,
        false,
        0.0,
        0.0,
        40.0,
    );
    let after = [node(1, 30.0, 40.0, 1)];

    assert_eq!(
        desired_axis_offset(
            &axis,
            ScrollAnchor::Element(ElementId::new(1)),
            &layout(&after),
            false,
            0.0,
            0.0,
        ),
        Some(30.0)
    );
}

#[test]
fn disabled_and_empty_anchoring_settle_without_repeated_capture() {
    let mut state = AnchorState::default();
    state.set_mode(ScrollAnchor::Disabled);
    let empty = AnchorLayout {
        nodes: Vec::new(),
        positions: FxHashMap::default(),
    };
    state.capture(
        &empty,
        ScrollAxes::Vertical,
        (0.0, 0.0),
        (0.0, 0.0),
        (100.0, 100.0),
    );

    assert!(!state.needs_capture(ScrollAxes::Vertical, (0.0, 0.0)));
    assert_eq!(
        state.desired_offset(&empty, ScrollAxes::Vertical, (0.0, 0.0), (0.0, 0.0),),
        (None, None)
    );
}

#[test]
fn changing_to_an_explicit_anchor_requests_capture_from_the_committed_layout() {
    let mut state = AnchorState::default();
    state.set_mode(ScrollAnchor::Element(ElementId::new(2)));
    assert!(state.mode_capture_pending());
    assert!(state.tracks_layout(ScrollAxes::Vertical, (0.0, 0.0)));

    let before = layout(&[node(1, 0.0, 40.0, 1), node(2, 40.0, 40.0, 1)]);
    state.capture(
        &before,
        ScrollAxes::Vertical,
        (0.0, 0.0),
        (0.0, 0.0),
        (100.0, 80.0),
    );
    state.finish_mode_capture();
    let after = layout(&[node(9, 0.0, 30.0, 1), node(2, 70.0, 40.0, 1)]);

    assert_eq!(
        state.desired_offset(&after, ScrollAxes::Vertical, (0.0, 0.0), (0.0, 0.0),),
        (None, Some(30.0))
    );
}

#[test]
fn disabled_and_leading_edge_automatic_modes_do_not_track_layout_nodes() {
    let mut state = AnchorState::default();
    assert!(!state.tracks_layout(ScrollAxes::Both, (0.0, 0.0)));
    assert!(state.tracks_layout(ScrollAxes::Vertical, (0.0, 1.0)));

    state.set_mode(ScrollAnchor::Disabled);
    assert!(!state.mode_capture_pending());
    assert!(!state.tracks_layout(ScrollAxes::Both, (100.0, 100.0)));
}
