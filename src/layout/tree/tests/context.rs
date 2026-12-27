use super::*;
use crate::layout::measure::TextMeasureContext;

fn install_text_context(
    tree: &mut LayoutTree,
    id: ElementId,
) -> std::rc::Weak<std::cell::RefCell<cosmic_text::Buffer>> {
    let buffer = std::rc::Rc::new(std::cell::RefCell::new(cosmic_text::Buffer::new_empty(
        cosmic_text::Metrics::new(12.0, 16.0),
    )));
    let weak = std::rc::Rc::downgrade(&buffer);
    tree.set_node_context(
        id,
        Some(MeasureContext::Text(TextMeasureContext::new(
            buffer,
            None,
            Default::default(),
            crate::text::TextWrap::Word,
        ))),
    )
    .unwrap();
    weak
}

#[test]
fn node_retirement_releases_its_text_measure_context() {
    let mut tree = LayoutTree::new();
    let id = tree.new_leaf(Style::default()).unwrap();
    let buffer = install_text_context(&mut tree, id);
    assert!(buffer.upgrade().is_some());
    tree.remove(id).unwrap();
    assert!(
        buffer.upgrade().is_none(),
        "retired text is retained by Taffy's secondary context map"
    );
}

#[test]
fn candidate_rollback_releases_its_text_measure_context() {
    let mut tree = LayoutTree::new();
    let transaction = tree.begin_candidate_transaction().unwrap();
    let id = tree.new_leaf(Style::default()).unwrap();
    let buffer = install_text_context(&mut tree, id);
    tree.rollback_candidate_transaction(transaction).unwrap();
    assert!(
        buffer.upgrade().is_none(),
        "rolled-back text is retained by Taffy's secondary context map"
    );
}

#[test]
fn removing_a_parent_preserves_live_detached_children_and_their_contexts() {
    let mut tree = LayoutTree::new();
    let parent = tree.new_leaf(Style::default()).unwrap();
    let child = tree.new_leaf(Style::default()).unwrap();
    tree.add_child(parent, child).unwrap();
    let parent_buffer = install_text_context(&mut tree, parent);
    let child_buffer = install_text_context(&mut tree, child);
    tree.remove(parent).unwrap();
    assert!(parent_buffer.upgrade().is_none());
    assert!(child_buffer.upgrade().is_some());
    assert_eq!(tree.parent(child).unwrap(), None);
    tree.remove(child).unwrap();
    assert!(child_buffer.upgrade().is_none());
}
