use super::*;
use taffy::{AvailableSpace, Dimension, LengthPercentageAuto, Position, Size};

#[test]
fn widgets_default_to_relative_positioning_and_honor_insets() {
    let mut tree = LayoutTree::new();
    let mut root_style = Style::default();
    root_style.width.set_value(Dimension::length(300.0));
    root_style.height.set_value(Dimension::length(200.0));
    let root = tree.new_leaf(root_style).unwrap();
    let mut child_style = Style::default();
    assert_eq!(child_style.position.get(), Position::Relative);
    child_style.width.set_value(Dimension::length(40.0));
    child_style.height.set_value(Dimension::length(20.0));
    child_style
        .inset_left
        .set_value(LengthPercentageAuto::length(17.0));
    child_style
        .inset_top
        .set_value(LengthPercentageAuto::length(13.0));
    let child = tree.new_leaf(child_style).unwrap();
    tree.add_child(root, child).unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(300.0),
            height: AvailableSpace::Definite(200.0),
        },
    )
    .unwrap();
    let layout = tree.layout(child).unwrap();
    assert_eq!((layout.location.x, layout.location.y), (17.0, 13.0));
}

#[test]
fn absolute_children_resolve_percentages_against_their_widget_parent() {
    let mut tree = LayoutTree::new();
    let mut root_style = Style::default();
    root_style.width.set_value(Dimension::length(300.0));
    root_style.height.set_value(Dimension::length(200.0));
    let root = tree.new_leaf(root_style).unwrap();
    let mut parent_style = Style::default();
    parent_style.width.set_value(Dimension::length(100.0));
    parent_style.height.set_value(Dimension::length(80.0));
    let parent = tree.new_leaf(parent_style).unwrap();
    let mut popup_style = Style::default();
    popup_style.position.set_value(Position::Absolute);
    popup_style.width.set_value(Dimension::percent(1.0));
    popup_style.height.set_value(Dimension::percent(1.0));
    popup_style
        .inset_left
        .set_value(LengthPercentageAuto::length(0.0));
    popup_style
        .inset_top
        .set_value(LengthPercentageAuto::length(0.0));
    let popup = tree.new_leaf(popup_style).unwrap();
    tree.add_child(root, parent).unwrap();
    tree.add_child(parent, popup).unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(300.0),
            height: AvailableSpace::Definite(200.0),
        },
    )
    .unwrap();
    assert_eq!(tree.size(popup).unwrap(), (100.0, 80.0));
}
