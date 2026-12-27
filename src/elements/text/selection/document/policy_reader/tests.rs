use super::*;
use crate::{
    elements::{
        Rect, TextSelectionDocument, TextSelectionHost, TextSelectionStyle, TextUserSelect,
    },
    input::ModifiersState,
    macros::component,
    testing::with_build_context,
};
#[component(hierarchy:root {left {leaf} right})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    left: Rect,
    #[child]
    leaf: Rect,
    #[child]
    right: Rect,
}
#[test]
fn local_policy_resolves_without_a_document_and_respects_explicit_text() {
    with_build_context(|ctx| {
        let tree = Scene::build(ctx).unwrap();
        let reading = TextSelectionPolicyReading::new(ctx, tree.leaf.as_ref()).unwrap();
        assert!(reading.read(ctx).unwrap().allows_text_surface());
        let cache = reading.cached.get();
        assert_eq!(reading.read(ctx).unwrap(), cache.unwrap().1);
        assert_eq!(reading.cached.get(), cache);
        ctx.provide_text_selection_host(tree.left.id(), Some(TextSelectionHost::Button))
            .unwrap();
        assert!(!reading.read(ctx).unwrap().allows_text_surface());
        ctx.provide_text_selection_style(
            tree.leaf.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::Text),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(reading.read(ctx).unwrap().allows_text_surface());
        ctx.provide_text_selection_style(
            tree.left.id(),
            TextSelectionStyle {
                user_select: Some(TextUserSelect::None),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(reading.read(ctx).unwrap().allows_text_surface());
        ctx.provide_text_selection_style(tree.leaf.id(), TextSelectionStyle::default())
            .unwrap();
        assert!(!reading.read(ctx).unwrap().allows_text_surface());
    });
}
#[test]
fn policy_and_document_share_host_rules_without_inferring_aria_roles() {
    with_build_context(|ctx| {
        let mut tree = Scene::build(ctx).unwrap();
        tree.left
            .semantic_role(crate::semantics::SemanticRole::Button);
        let reading = TextSelectionPolicyReading::new(ctx, tree.leaf.as_ref()).unwrap();
        assert!(
            reading
                .read(ctx)
                .unwrap()
                .permits_pointer(ModifiersState::empty())
        );
        let _document = TextSelectionDocument::new(ctx, tree.root.as_ref()).unwrap();
        for host in [
            TextSelectionHost::Button,
            TextSelectionHost::Link,
            TextSelectionHost::Isolate,
        ] {
            ctx.provide_text_selection_host(tree.left.id(), Some(host))
                .unwrap();
            let local = reading.read(ctx).unwrap();
            let document = ctx
                .scene
                .text_documents
                .resolve(ctx.tree, tree.leaf.id())
                .unwrap()
                .unwrap()
                .1;
            assert_eq!(local, document.interaction_policy());
            assert_eq!(
                local.permits_pointer(ModifiersState::ALT),
                document.permits_pointer(ModifiersState::ALT)
            );
            assert_eq!(
                local.permits_pointer(ModifiersState::empty()),
                document.permits_pointer(ModifiersState::empty())
            );
        }
        ctx.provide_text_selection_host(tree.left.id(), Some(TextSelectionHost::Link))
            .unwrap();
        let link = reading.read(ctx).unwrap();
        assert!(link.allows_text_surface());
        assert!(!link.permits_pointer(ModifiersState::empty()));
        assert!(link.permits_pointer(ModifiersState::ALT));
    });
}
#[test]
fn reparenting_and_policy_replacement_update_cached_readings() {
    with_build_context(|ctx| {
        let tree = Scene::build(ctx).unwrap();
        ctx.provide_text_selection_host(tree.left.id(), Some(TextSelectionHost::Button))
            .unwrap();
        let reading = TextSelectionPolicyReading::new(ctx, tree.leaf.as_ref()).unwrap();
        assert!(!reading.read(ctx).unwrap().allows_text_surface());
        ctx.tree
            .set_children(tree.right.id(), &[tree.leaf.id()])
            .unwrap();
        assert!(reading.read(ctx).unwrap().allows_text_surface());
        let generation = ctx.tree.structure_generation();
        ctx.provide_text_selection_host(tree.right.id(), Some(TextSelectionHost::Isolate))
            .unwrap();
        assert_eq!(ctx.tree.structure_generation(), generation);
        assert!(!reading.read(ctx).unwrap().allows_text_surface());
        ctx.provide_text_selection_host(tree.right.id(), None)
            .unwrap();
        assert!(reading.read(ctx).unwrap().allows_text_surface());
    });
}
#[test]
fn retired_and_foreign_owners_cannot_create_or_reuse_a_reading() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let reading = TextSelectionPolicyReading::new(ctx, owner.as_ref()).unwrap();
        reading.read(ctx).unwrap();
        with_build_context(|other| {
            let foreign = Rect::build(other).unwrap();
            assert_eq!(foreign.id(), owner.id());
            assert!(TextSelectionPolicyReading::new(ctx, foreign.as_ref()).is_err());
            assert!(reading.read(other).is_err());
        });
        ctx.remove(owner.id()).unwrap();
        assert!(reading.read(ctx).is_err());
        assert!(TextSelectionPolicyReading::new(ctx, owner.as_ref()).is_err());
    });
}
