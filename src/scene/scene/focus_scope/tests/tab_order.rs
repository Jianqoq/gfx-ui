use super::*;

fn anchored(anchor: ElementId) -> FocusScopeOptions {
    FocusScopeOptions {
        tab_anchor: Some(anchor),
        ..nonmodal()
    }
}
#[test]
fn portaled_tab_order_follows_the_anchor_instead_of_the_controller_location() {
    let mut f = Fixture::new();
    f.open(anchored(f.outside));
    f.scene
        .request_focus_with_visibility(&f.tree, f.nested_button, true);
    f.flush();
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.other));
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    f.scene
        .request_focus_with_visibility(&f.tree, f.first, true);
    f.flush();
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.outside));
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
}
#[test]
fn programmatic_only_popup_entry_keeps_its_projected_tab_position() {
    let mut f = Fixture::new();
    f.open(anchored(f.outside));
    f.scene
        .request_focus_with_visibility(&f.tree, f.popup, true);
    f.flush();
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
    f.scene
        .request_focus_with_visibility(&f.tree, f.popup, true);
    f.flush();
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}
#[test]
fn unavailable_former_anchor_keeps_its_scope_in_the_projected_order() {
    let mut f = Fixture::new();
    f.open(anchored(f.outside));
    f.scene
        .request_focus_with_visibility(&f.tree, f.outside, true);
    f.flush();
    f.set_enabled(f.outside, false);
    assert!(f.scene.take_unavailable_focus_event(&f.tree).is_some());

    // An unavailable anchor still represents its place. Only a child gap is synthetic.
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
}

#[test]
fn unavailable_popup_member_keeps_its_projected_tab_position() {
    let mut f = Fixture::new();
    f.open(anchored(f.outside));
    f.scene
        .request_focus_with_visibility(&f.tree, f.nested_button, true);
    f.flush();
    f.set_enabled(f.nested_button, false);
    assert!(f.scene.take_unavailable_focus_event(&f.tree).is_some());

    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.other));
}

#[test]
fn nested_portals_keep_logical_order_inside_an_enclosing_trap() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    f.scene
        .activate_focus_scope_with_options(&f.tree, f.nested, anchored(f.first));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.last));
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
}
#[test]
fn invalid_owning_and_disabled_anchors_preserve_ordinary_tree_order() {
    for anchor_inside in [false, true] {
        let mut f = Fixture::new();
        let anchor = if anchor_inside { f.first } else { f.outside };
        if !anchor_inside {
            f.set_enabled(anchor, false);
        }
        f.open(anchored(anchor));
        f.scene
            .request_focus_with_visibility(&f.tree, f.nested_button, true);
        f.flush();
        f.scene.move_focus(&f.tree, f.root, false).unwrap();
        assert_eq!(
            f.scene.focused_component,
            Some(if anchor_inside { f.outside } else { f.other })
        );
    }
}
