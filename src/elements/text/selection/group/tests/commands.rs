use super::*;

#[test]
fn grouped_commands_are_lazy_stable_and_reflect_the_logical_range() {
    with_build_context(|ctx| {
        let (scene, group, _) = setup(ctx);
        assert!(group.0.commands.get().is_none());
        let commands = group.commands();
        assert!(!commands.copy.is_enabled());
        assert!(commands.select_all.is_enabled());
        assert!(commands.copy.shares_definition_with(&group.commands().copy));
        group
            .set_range(Some(range(scene.a.id(), 1, scene.b.id(), 3)))
            .unwrap();
        assert!(group.has_selection() && commands.copy.is_enabled());
        group
            .set_range(Some(range(scene.a.id(), 5, scene.b.id(), 0)))
            .unwrap();
        assert!(
            group.has_selection() && commands.copy.is_enabled(),
            "A literal boundary is copied even between empty fragments"
        );
        group
            .set_range(Some(range(scene.a.id(), 1, scene.a.id(), 1)))
            .unwrap();
        assert!(!group.has_selection() && !commands.copy.is_enabled());
        group.select_all().unwrap();
        assert!(commands.copy.is_enabled());
        group.clear();
        assert!(!commands.copy.is_enabled() && commands.select_all.is_enabled());
    });
}

#[test]
fn source_mutation_without_a_selection_refreshes_select_all_availability() {
    with_build_context(|ctx| {
        let (mut scene, group, mut members) = setup(ctx);
        scene.a.text(String::new());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group.replace_members(vec![members.remove(0)]).unwrap();
        let commands = group.commands();
        assert!(!commands.copy.is_enabled() && !commands.select_all.is_enabled());
        scene.a.text("Ready".to_owned());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group.reconcile();
        assert!(
            commands.select_all.is_enabled(),
            "Reconcile ignored content without a current selection"
        );
        group.select_all().unwrap();
        assert!(commands.copy.is_enabled());
        scene.a.text(String::new());
        settled_semantic_snapshot(scene.as_mut(), ctx, (300., 80.)).unwrap();
        group.reconcile();
        assert!(!commands.copy.is_enabled() && !commands.select_all.is_enabled());
    });
}

#[test]
fn retained_commands_do_not_keep_the_group_alive_or_expose_its_retired_selection() {
    with_build_context(|ctx| {
        let (_, group, members) = setup(ctx);
        group.select_all().unwrap();
        let commands = group.commands();
        let weak = Rc::downgrade(&group.0);
        let retained_group = group.clone();
        drop(group);
        assert!(commands.copy.is_enabled());
        drop(retained_group);
        assert!(
            weak.upgrade().is_none(),
            "Commands retained their document authority"
        );
        assert!(!commands.copy.is_enabled() && !commands.select_all.is_enabled());
        assert!(members.iter().all(|m| !m.selection.is_visible()));
    });
}

#[test]
fn reentrant_command_observers_cannot_reenable_select_all_after_members_retire() {
    with_build_context(|ctx| {
        let (scene, group, _) = setup(ctx);
        let commands = group.commands();
        let nested = group.clone();
        let _watch = commands.copy.enabled().watch(move |enabled| {
            if enabled {
                nested.replace_members(Vec::new()).unwrap();
            }
        });
        group
            .set_range(Some(range(scene.a.id(), 0, scene.a.id(), 3)))
            .unwrap();
        assert_eq!(group.range(), None);
        assert!(!commands.copy.is_enabled() && !commands.select_all.is_enabled());
    });
}
