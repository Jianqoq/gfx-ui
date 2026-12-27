use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    semantics::{SemanticRole, SemanticText, SemanticsHandle},
    testing::{settled_semantic_snapshot, with_build_context},
    var::State,
};
use std::{cell::Cell, rc::Rc};

#[test]
fn hyperlink_address_is_live_immutable_snapshot_data_separate_from_label_and_value() {
    with_build_context(|ctx| {
        let mut link = Rect::build(ctx).unwrap();
        let address = State::new("https://example.test/docs?q=one#intro".to_owned());
        link.width(px(200.0))
            .height(px(24.0))
            .semantic_role(SemanticRole::Link)
            .semantic_url(&address)
            .accessible_name("Read documentation")
            .automation_id("link");
        let first = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        let node = first.unique_node_by_automation_id("link").unwrap();
        assert_eq!(node.role, SemanticRole::Link);
        assert_eq!(
            node.url.as_deref(),
            Some("https://example.test/docs?q=one#intro")
        );
        assert_eq!(node.name.as_deref(), Some("Read documentation"));
        assert_eq!(node.value, None);
        assert!(!node.focusable && !node.invokable && !node.clickable);
        for target in ["../another", "#section", "", "https://example.test/文档"] {
            address.set(target.to_owned());
            let next = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
            assert_eq!(
                next.unique_node_by_automation_id("link")
                    .unwrap()
                    .url
                    .as_deref(),
                Some(target)
            );
        }
        assert_eq!(
            node.url.as_deref(),
            Some("https://example.test/docs?q=one#intro")
        );
        link.semantics_handle().clear_url();
        let cleared = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        assert_eq!(
            cleared.unique_node_by_automation_id("link").unwrap().url,
            None
        );
        assert_eq!(
            node.id,
            cleared.unique_node_by_automation_id("link").unwrap().id
        );
    });
}

#[test]
fn an_address_alone_exposes_metadata_without_inventing_a_link_role_or_actions() {
    with_build_context(|ctx| {
        let mut plain = Rect::build(ctx).unwrap();
        plain
            .width(px(200.0))
            .height(px(24.0))
            .semantic_url("#plain");
        let snapshot = settled_semantic_snapshot(&mut *plain, ctx, (300.0, 100.0)).unwrap();
        assert_eq!(snapshot.nodes.len(), 1);
        let node = &snapshot.nodes[0];
        assert_eq!(node.role, SemanticRole::Generic);
        assert_eq!(node.url.as_deref(), Some("#plain"));
        assert!(!node.focusable && !node.invokable);
        plain.visible(false);
        assert!(
            settled_semantic_snapshot(&mut *plain, ctx, (300.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
        plain.visible(true);
        plain.semantics_handle().clear_url();
        assert!(
            settled_semantic_snapshot(&mut *plain, ctx, (300.0, 100.0))
                .unwrap()
                .nodes
                .is_empty()
        );
    });
}

#[test]
fn replacing_and_clearing_address_sources_releases_them_outside_the_metadata_borrow() {
    struct Resource {
        metadata: SemanticsHandle,
        releases: Rc<Cell<u32>>,
    }
    impl Drop for Resource {
        fn drop(&mut self) {
            self.releases.set(self.releases.get() + 1);
            self.metadata.set_name("Released old source");
        }
    }
    with_build_context(|ctx| {
        let mut link = Rect::build(ctx).unwrap();
        let releases = Rc::new(Cell::new(0));
        for _ in 0..2 {
            let resource = Resource {
                metadata: link.semantics_handle(),
                releases: releases.clone(),
            };
            link.semantic_url(SemanticText::computed(move || {
                let _ = &resource;
                "#computed".to_owned()
            }));
        }
        assert_eq!(releases.get(), 1);
        link.semantics_handle().clear_url();
        assert_eq!(releases.get(), 2);
    });
}

#[test]
fn link_can_revoke_activation_focus_and_cursor_without_disabling_its_surface() {
    with_build_context(|ctx| {
        let mut link = Rect::build(ctx).unwrap();
        link.width(px(200.0))
            .height(px(24.0))
            .automation_id("link")
            .semantic_role(SemanticRole::Link)
            .semantic_url("#target");
        link.on_activated(ctx, |_| Ok(()));
        link.on_hovered(ctx, |_| Ok(()));
        link.cursor_icon(gfx_ui::input::CursorIcon::Pointer);
        let first = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        let active = first.unique_node_by_automation_id("link").unwrap();
        assert!(active.focusable && active.invokable);
        let policy = link.interaction_handle();
        policy.set_activation_target(false);
        let next = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        let inactive = next.unique_node_by_automation_id("link").unwrap();
        assert!(inactive.focusable && !inactive.invokable && !inactive.disabled);
        policy.set_focus_target(false);
        link.clear_cursor_icon();
        link.semantics_handle().clear_role();
        link.semantics_handle().clear_url();
        let next = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        let placeholder = next.unique_node_by_automation_id("link").unwrap();
        assert_eq!(placeholder.role, SemanticRole::Generic);
        assert!(!placeholder.focusable && !placeholder.invokable && !placeholder.disabled);
        assert_eq!(link.get_base().get_cursor(), None);
        assert!(policy.is_enabled());
        policy.set_activation_target(true);
        policy.set_focus_target(true);
        let restored = settled_semantic_snapshot(&mut *link, ctx, (300.0, 100.0)).unwrap();
        let restored = restored.unique_node_by_automation_id("link").unwrap();
        assert!(restored.focusable && restored.invokable && !restored.disabled);
    });
}
