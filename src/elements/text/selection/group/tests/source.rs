use super::*;
#[test]
fn known_source_edits_reproject_only_changed_members_in_authored_order() {
    with_build_context(|ctx| {
        let (mut scene, group, members) = setup(ctx);
        group
            .set_range(Some(range(scene.a.id(), 1, scene.c.id(), 3)))
            .unwrap();
        scene.a.text("Alpha updated".to_owned());
        scene.b.text("changed middle".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        let observed = Rc::new(RefCell::new(Vec::new()));
        let _watches: Vec<_> = members
            .iter()
            .map(|m| {
                let observed = observed.clone();
                let id = m.id;
                m.selection.watch(move |_| observed.borrow_mut().push(id))
            })
            .collect();
        group.reconcile_members([
            scene.b.id(),
            scene.a.id(),
            scene.b.id(),
            ElementId::new(u64::MAX),
        ]);
        assert_eq!(
            group.selected_text().as_deref(),
            Some("lpha updated\nchanged middle\nOme")
        );
        assert_eq!(*observed.borrow(), [scene.a.id(), scene.b.id()]);
        assert!(members.iter().all(|m| !ctx.tree.is_dirty(m.id).unwrap()));
    });
}
#[test]
fn known_endpoint_edits_still_clear_invalid_utf8_or_retired_ranges() {
    for source in ["🙂", "x"] {
        with_build_context(|ctx| {
            let (mut scene, group, members) = setup(ctx);
            group
                .set_range(Some(range(scene.a.id(), 1, scene.c.id(), 3)))
                .unwrap();
            scene.c.text(source.to_owned());
            settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
            group.reconcile_members([scene.c.id()]);
            assert_eq!(group.range(), None, "Invalid endpoint in {source:?}");
            assert!(members.iter().all(|m| !m.selection.has_selection()));
            assert!(!group.commands().copy.is_enabled());
            assert!(group.commands().select_all.is_enabled());
        });
    }
}
#[test]
fn removing_a_member_handles_nested_retirement_without_reviving_highlights() {
    with_build_context(|ctx| {
        let (scene, group, members) = setup(ctx);
        group.select_all().unwrap();
        let nested = group.clone();
        let retired = scene.c.id();
        let once = Cell::new(false);
        let _watch = members[1].selection.watch(move |range| {
            if !range.has_range() && !once.replace(true) {
                nested.remove_member(retired);
            }
        });
        assert!(!group.remove_member(ElementId::new(u64::MAX)));
        assert!(group.remove_member(scene.b.id()));
        assert!(!group.contains_member(scene.b.id()));
        assert!(!group.contains_member(scene.c.id()));
        assert_eq!(group.range(), None);
        assert!(members.iter().all(|m| !m.selection.has_selection()));
    });
}
