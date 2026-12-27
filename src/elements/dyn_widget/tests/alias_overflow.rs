use super::*;
#[crate::macros::component(hierarchy:root)]
struct HostAlias {
    #[child]
    root: DynChildren,
}
#[test]
fn dynamic_host_alias_overflow_delegates_outside_the_root_rectangle() {
    crate::testing::with_build_context(|ctx| {
        let mut alias = HostAlias::build(ctx).unwrap();
        alias.root.width(px(100.0)).height(px(80.0));
        alias
            .root
            .handle()
            .push_with::<Rect, _>(|child, ctx| {
                child
                    .position(absolute())
                    .inset_left(px(120.0))
                    .width(px(20.0))
                    .height(px(20.0));
                child.on_clicked(ctx, crate::input::MouseButton::Left, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(alias.as_mut(), ctx, (200.0, 100.0)).unwrap();
        let mut direct = BoxHitTestResult::default();
        assert!(
            Widget::hit_test(alias.root.as_ref(), &mut direct, (125.0, 10.0), None).unwrap(),
            "the actual host and overflow geometry must work without the alias"
        );
        let mut wrapped = BoxHitTestResult::default();
        assert!(
            Widget::hit_test(alias.as_ref(), &mut wrapped, (125.0, 10.0), None).unwrap(),
            "a root alias must delegate its private runtime subtree outside its own rectangle"
        );
        assert_eq!(
            direct
                .entries()
                .iter()
                .map(|e| e.target)
                .collect::<Vec<_>>(),
            wrapped
                .entries()
                .iter()
                .map(|e| e.target)
                .collect::<Vec<_>>()
        );
    });
}

#[crate::macros::component(hierarchy:root)]
struct DoubleAlias {
    #[child]
    root: HostAlias,
}
#[test]
fn dynamic_host_alias_overflow_keeps_inherited_and_declared_clips_and_availability() {
    crate::testing::with_build_context(|ctx| {
        let mut alias = DoubleAlias::build(ctx).unwrap();
        alias.root.root.width(px(100.0)).height(px(80.0));
        alias
            .root
            .root
            .handle()
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(120.0))
                    .width(px(20.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(alias.as_mut(), ctx, (200.0, 100.0)).unwrap();
        let hit = |alias: &DoubleAlias, clip: Option<&ClipRegion>| {
            Widget::hit_test(alias, &mut BoxHitTestResult::default(), (125.0, 10.0), clip).unwrap()
        };
        assert!(hit(alias.as_ref(), None));
        assert!(!hit(
            alias.as_ref(),
            Some(&rectangular_clip(0.0, 0.0, 110.0, 80.0))
        ));
        alias.root.root.clip_children(true);
        assert!(!hit(alias.as_ref(), None));
        alias.root.root.clip_children(false);
        assert!(hit(alias.as_ref(), None));
        alias.root.root.set_enabled(false);
        assert!(!hit(alias.as_ref(), None));
        alias.root.root.set_enabled(true);
        alias.root.root.visible(false);
        assert!(!hit(alias.as_ref(), None));
    });
}
#[crate::macros::component(hierarchy:root {authored})]
struct MixedHost {
    #[child]
    root: DynChildren,
    #[child]
    authored: Rect,
}
#[test]
fn dynamic_host_alias_overflow_visits_private_and_authored_children() {
    // A generated static prefix and the root widget's runtime suffix have independent owners.
    crate::testing::with_build_context(|ctx| {
        let mut mixed = MixedHost::build(ctx).unwrap();
        mixed.root.width(px(100.0)).height(px(80.0));
        mixed
            .authored
            .position(absolute())
            .inset_left(px(120.0))
            .width(px(10.0))
            .height(px(20.0));
        mixed
            .root
            .handle()
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(140.0))
                    .width(px(10.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(mixed.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!(
            Widget::hit_test(
                mixed.as_ref(),
                &mut BoxHitTestResult::default(),
                (125.0, 10.0),
                None
            )
            .unwrap()
        );
        assert!(
            Widget::hit_test(
                mixed.as_ref(),
                &mut BoxHitTestResult::default(),
                (145.0, 10.0),
                None
            )
            .unwrap()
        );
        mixed.root.clip_children(true);
        assert!(
            !Widget::hit_test(
                mixed.as_ref(),
                &mut BoxHitTestResult::default(),
                (145.0, 10.0),
                None
            )
            .unwrap()
        );
    });
}

#[crate::macros::component(hierarchy:root {alias})]
struct ClippedAlias {
    #[child]
    #[clip]
    root: Rect,
    #[child]
    alias: HostAlias,
}
#[test]
fn dynamic_host_alias_overflow_respects_an_explicit_generated_ancestor_clip() {
    crate::testing::with_build_context(|ctx| {
        let mut clipped = ClippedAlias::build(ctx).unwrap();
        clipped.root.width(px(100.0)).height(px(80.0));
        clipped.alias.root.width(px(100.0)).height(px(80.0));
        clipped
            .alias
            .root
            .handle()
            .push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(120.0))
                    .width(px(20.0))
                    .height(px(20.0));
                Ok(())
            })
            .unwrap();
        crate::testing::semantic_snapshot(clipped.as_mut(), ctx, (200.0, 100.0)).unwrap();
        assert!(
            Widget::hit_test(
                clipped.alias.as_ref(),
                &mut BoxHitTestResult::default(),
                (125.0, 10.0),
                None
            )
            .unwrap()
        );
        assert!(
            !Widget::hit_test(
                clipped.as_ref(),
                &mut BoxHitTestResult::default(),
                (125.0, 10.0),
                None
            )
            .unwrap()
        );
    });
}
