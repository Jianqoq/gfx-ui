use super::*;

#[crate::macros::component(hierarchy:root {owner {local portal {floating inner {nested}}} tail sibling {last}})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    owner: Rect,
    #[child]
    local: Text,
    #[child]
    portal: Rect,
    #[child]
    floating: Text,
    #[child]
    inner: Rect,
    #[child]
    nested: Text,
    #[child]
    tail: Text,
    #[child]
    sibling: Rect,
    #[child]
    last: Text,
}

#[test]
fn physical_portals_cut_inherited_policy_and_follow_the_ordinary_source_in_copy_order() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene
            .root
            .width(px(420.))
            .height(px(210.))
            .flex_direction(flex_column());
        for (leaf, text) in [
            (&mut scene.local, "Local"),
            (&mut scene.floating, "Portal"),
            (&mut scene.nested, "Nested"),
            (&mut scene.tail, "Tail"),
            (&mut scene.last, "Sibling"),
        ] {
            leaf.text(text.to_owned());
        }
        for root in [&scene.portal, &scene.inner, &scene.sibling] {
            ctx.set_window_layout_root(root.as_ref(), true).unwrap();
        }
        let declare = |ctx: &mut BuildContext<'_>, owner, policy| {
            ctx.provide_text_selection_style(
                owner,
                TextSelectionStyle {
                    user_select: Some(policy),
                    ..Default::default()
                },
            )
            .unwrap();
        };
        declare(ctx, scene.owner.id(), TextUserSelect::All);
        let document = TextSelectionDocument::new(ctx, scene.root.as_ref()).unwrap();
        let native_policy = TextSelectionPolicyReading::new(ctx, scene.floating.as_ref()).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        let group = document.selection();

        let local = document
            .0
            .press_hit(
                scene.local.id(),
                glyph(&scene.local, false),
                ModifiersState::empty(),
            )
            .unwrap();
        group.set_range(local.extent).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("Local"));
        let portal = document
            .0
            .press_hit(
                scene.floating.id(),
                glyph(&scene.floating, false),
                ModifiersState::empty(),
            )
            .unwrap();
        assert!(portal.extent.is_none());
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Local\nTail\nNested\nPortal\nSibling")
        );
        let root = scene.root.id();
        let owner = scene.owner.id();
        let tail = scene.tail.id();
        let sibling = scene.sibling.id();
        ctx.tree
            .set_children(root, &[sibling, tail, owner])
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Tail\nLocal\nNested\nPortal\nSibling")
        );
        ctx.tree
            .set_children(root, &[owner, tail, sibling])
            .unwrap();

        declare(ctx, scene.owner.id(), TextUserSelect::None);
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        assert!(!group.contains_member(scene.local.id()));
        assert!(native_policy.read(ctx).unwrap().allows_text_surface());
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Tail\nNested\nPortal\nSibling")
        );

        ctx.set_window_layout_root(scene.portal.as_ref(), false)
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        assert!(!native_policy.read(ctx).unwrap().allows_text_surface());
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Tail\nNested\nSibling")
        );

        declare(ctx, scene.owner.id(), TextUserSelect::All);
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Local\nPortal\nTail\nNested\nSibling")
        );

        ctx.set_window_layout_root(scene.portal.as_ref(), true)
            .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (420., 210.)).unwrap();
        group.select_all().unwrap();
        assert_eq!(
            group.selected_text().as_deref(),
            Some("Local\nTail\nNested\nSibling\nPortal")
        );
    });
}
