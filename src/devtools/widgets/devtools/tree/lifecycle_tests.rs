use super::*;
use crate::devtools::widgets::scroll_area::{ScrollArea, ScrollAreaStyle};
use gfx_ui::{
    elements::Rect,
    ids::ElementId,
    testing::{devtools_selection, settled_semantic_snapshot, with_build_context},
};

fn snapshot(id: u64) -> DevtoolsTreeSnapshot {
    let selection = devtools_selection(ElementId::new(id), "Rect", &[]);
    DevtoolsTreeSnapshot {
        window_id: selection.window_id,
        elements: vec![DevtoolsTreeElement {
            depth: 0,
            hidden: false,
            selection,
        }],
    }
}

fn content(
    ctx: &mut BuildContext,
    session: &DevtoolsSession,
) -> Box<ScrollArea<DevtoolsElementsContent>> {
    let mut area = ScrollArea::<DevtoolsElementsContent>::build(ctx).unwrap();
    area.setup_styles(ScrollAreaStyle::default()).unwrap();
    area.content.setup_styles(()).unwrap();
    let scroll = area.controller();
    area.content
        .setup_model(DevtoolsElementsModel { session, scroll })
        .unwrap();
    area
}

#[test]
fn removing_retained_content_retires_errors_and_both_session_observers() {
    with_build_context(|ctx| {
        let session = DevtoolsSession::new();
        let initial = snapshot(1);
        session.select_element(initial.elements[0].selection.clone());
        session.tree_state().set(Some(initial));
        let mut area = content(ctx, &session);
        let selected = area.content.selected_key.get_val();
        let node = area.content.items.get_ref()[0].id.clone();
        area.content
            .reveal_errors
            .report(anyhow::anyhow!("reveal failed"));
        area.drop_events(ctx).unwrap();
        assert!(area.content.reveal_errors.check().is_err());
        area.drop_widget(ctx).unwrap();
        area.content.reveal_errors.check().unwrap();
        let next = snapshot(2);
        session.select_element(next.elements[0].selection.clone());
        session.tree_state().set(Some(next));
        assert_eq!(area.content.selected_key.get_val(), selected);
        assert_eq!(area.content.items.get_ref()[0].id, node);
        let scroll = area.controller();
        assert!(
            area.content
                .setup_model(DevtoolsElementsModel {
                    session: &session,
                    scroll
                })
                .is_err()
        );
        let mut remaining = Rect::build(ctx).unwrap();
        settled_semantic_snapshot(remaining.as_mut(), ctx, (40.0, 40.0)).unwrap();
    });
}

#[test]
fn replacing_the_session_detaches_old_selection_and_tree_sources() {
    with_build_context(|ctx| {
        let previous = DevtoolsSession::new();
        let mut area = content(ctx, &previous);
        let current = DevtoolsSession::new();
        let accepted = snapshot(2);
        current.select_element(accepted.elements[0].selection.clone());
        current.tree_state().set(Some(accepted));
        let scroll = area.controller();
        area.content
            .setup_model(DevtoolsElementsModel {
                session: &current,
                scroll,
            })
            .unwrap();
        let selected = area.content.selected_key.get_val();
        let node = area.content.items.get_ref()[0].id.clone();
        let stale = snapshot(3);
        previous.select_element(stale.elements[0].selection.clone());
        previous
            .hovered_state()
            .set(Some(stale.elements[0].selection.clone()));
        previous.tree_state().set(Some(stale));
        assert_eq!(area.content.selected_key.get_val(), selected);
        assert!(area.content.hovered_key.get_val().is_none());
        assert_eq!(area.content.items.get_ref()[0].id, node);
    });
}

#[test]
fn retired_model_does_not_run_a_tree_observer_from_the_current_dispatch() {
    with_build_context(|ctx| {
        let session = DevtoolsSession::new();
        session.tree_state().set(Some(snapshot(1)));
        let mut area = ScrollArea::<DevtoolsElementsContent>::build(ctx).unwrap();
        let watches = area.content.model_watches.clone();
        let _retire = session.tree_state().watch(move || drop(watches.take()));
        let scroll = area.controller();
        area.content
            .setup_model(DevtoolsElementsModel {
                session: &session,
                scroll,
            })
            .unwrap();
        let node = area.content.items.get_ref()[0].id.clone();
        session.tree_state().set(Some(snapshot(2)));
        assert_eq!(area.content.items.get_ref()[0].id, node);
    });
}

#[test]
fn activation_uses_the_current_model_session_after_rebinding() {
    with_build_context(|ctx| {
        let previous = DevtoolsSession::new();
        let first = snapshot(1);
        previous.select_element(first.elements[0].selection.clone());
        previous.tree_state().set(Some(first));
        let mut area = content(ctx, &previous);
        area.content.setup_events(ctx, ()).unwrap();
        let current = DevtoolsSession::new();
        current.tree_state().set(Some(snapshot(2)));
        let scroll = area.controller();
        area.content
            .setup_model(DevtoolsElementsModel {
                session: &current,
                scroll,
            })
            .unwrap();
        let node = area.content.items.get_ref()[0].id.clone();
        activate_selection(
            &area.content.items,
            &area.content.model_watches,
            &area.content.suppress_selection_reveal,
            &node,
        );
        assert_eq!(
            previous
                .selection_state()
                .get_ref()
                .as_ref()
                .unwrap()
                .element_id,
            ElementId::new(1)
        );
        assert_eq!(
            current
                .selection_state()
                .get_ref()
                .as_ref()
                .unwrap()
                .element_id,
            ElementId::new(2)
        );
    });
}

#[test]
fn retiring_the_model_during_reveal_cannot_publish_its_late_error() {
    with_build_context(|ctx| {
        let session = DevtoolsSession::new();
        let mut hierarchy = snapshot(1);
        let mut child = snapshot(2).elements.remove(0);
        child.depth = 1;
        let selection = child.selection.clone();
        hierarchy.elements.push(child);
        session.tree_state().set(Some(hierarchy));
        let mut area = content(ctx, &session);
        area.width(gfx_ui::prelude::px(100.0))
            .height(gfx_ui::prelude::px(50.0));
        area.setup_events(ctx, ()).unwrap();
        area.content.setup_events(ctx, ()).unwrap();
        let expanded = area.content.items.get_ref()[0].expanded.clone();
        expanded.set(false);
        settled_semantic_snapshot(area.as_mut(), ctx, (100.0, 50.0)).unwrap();
        let watches = area.content.model_watches.clone();
        let errors = area.content.reveal_errors.clone();
        let source = area.content.items.clone();
        let item = source.get_ref()[0].item.clone();
        let _retire = expanded.watch(move |_| {
            drop(watches.take());
            errors.clear();
            source.set(vec![
                TreeNode::leaf("duplicate", item.clone()),
                TreeNode::leaf("duplicate", item.clone()),
            ]);
        });
        session.select_element(selection);
        assert!(area.content.model_watches.borrow().is_none());
        area.content.reveal_errors.check().unwrap();
    });
}
