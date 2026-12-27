use super::*;
use crate::Command;

#[crate::macros::component(hierarchy:root {article {badge caption} detached})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    article: Rect,
    #[child]
    badge: Text,
    #[child]
    caption: Text,
    #[child]
    detached: Rect,
}

#[test]
fn local_selection_yields_pointer_focus_and_commands_to_the_document_and_can_return() {
    with_build_context(|ctx| {
        let mut scene = Scene::build(ctx).unwrap();
        scene.root.width(px(360.)).height(px(180.));
        scene.article.flex_direction(flex_column());
        scene.badge.text("Verified".to_owned());
        scene.caption.text("Account".to_owned());
        scene.caption.selectable_when_standalone(ctx).unwrap();
        let select_all = scene
            .caption
            .selection_commands()
            .unwrap()
            .select_all
            .clone();
        let caption = scene.caption.id();
        let badge = scene.badge.id();
        let article = scene.article.id();
        let root = scene.root.id();
        let detached = scene.detached.id();
        let custom = Command::new("caption.action", "Custom caption action", |_| Ok(()));
        ctx.register_command(caption, &custom).unwrap();
        let resolve = |ctx: &BuildContext<'_>| {
            ctx.command_registry
                .resolve_id(select_all.id(), ctx.tree, caption, root, |_| true)
        };
        let focusable = |text: &Text| {
            text.get_base()
                .get_interaction()
                .get()
                .contains(Interaction::FOCUSABLE)
        };

        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(focusable(&scene.caption));
        assert!(resolve(ctx).unwrap().shares_definition_with(&select_all));
        scene.caption.selection_handle().select_all();

        let document = TextSelectionDocument::new(ctx, scene.article.as_ref()).unwrap();
        let group = document.selection();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(!focusable(&scene.caption));
        assert!(group.contains_member(caption));
        assert!(!scene.caption.selection_handle().get().has_range());
        assert!(
            resolve(ctx)
                .unwrap()
                .shares_definition_with(&group.commands().select_all)
        );
        group.set_range(Some(range(badge, 4, caption, 3))).unwrap();
        assert_eq!(group.selected_text().as_deref(), Some("fied\nAcc"));

        ctx.provide_text_selection_style(
            caption,
            TextSelectionStyle {
                user_select: Some(TextUserSelect::None),
                ..Default::default()
            },
        )
        .unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(!group.contains_member(caption));
        assert!(!focusable(&scene.caption));
        assert!(!resolve(ctx).unwrap().shares_definition_with(&select_all));
        let still_registered = ctx
            .command_registry
            .resolve_id(custom.id(), ctx.tree, caption, root, |_| true)
            .unwrap();
        assert!(still_registered.shares_definition_with(&custom));

        ctx.provide_text_selection_style(caption, TextSelectionStyle::default())
            .unwrap();

        ctx.tree.set_children(article, &[badge]).unwrap();
        ctx.tree.set_children(detached, &[caption]).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(!group.contains_member(caption));
        assert!(focusable(&scene.caption));
        assert!(resolve(ctx).unwrap().shares_definition_with(&select_all));

        ctx.tree.set_children(detached, &[]).unwrap();
        ctx.tree.set_children(article, &[badge, caption]).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(group.contains_member(caption));
        assert!(!focusable(&scene.caption));
        assert!(!resolve(ctx).unwrap().shares_definition_with(&select_all));

        scene.caption.selectable(ctx).unwrap();
        settled_semantic_snapshot(scene.as_mut(), ctx, (360., 180.)).unwrap();
        assert!(!group.contains_member(caption));
        assert!(focusable(&scene.caption));
        assert!(resolve(ctx).unwrap().shares_definition_with(&select_all));
    });
}
