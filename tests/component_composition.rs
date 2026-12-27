//! Composing a public component must preserve its private root children in layout order.
use gfx_ui::{
    build::Widget,
    elements::{DynChildren, Rect},
    layout::StyleExt,
    macros::component,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
};
#[component(hierarchy:root {prefix})]
struct Inner {
    #[child]
    root: Rect,
    #[child]
    prefix: Rect,
}
#[component(hierarchy:root {suffix})]
struct Outer {
    #[child]
    root: Inner,
    #[child]
    suffix: Rect,
}
#[test]
fn external_children_append_after_the_aliased_components_existing_children() {
    with_build_context(|ctx| {
        let mut outer = Outer::build(ctx).unwrap();
        outer
            .root
            .root
            .width(px(100.0))
            .flex_direction(flex_column())
            .gap(px(4.0));
        outer.root.prefix.height(px(12.0));
        outer.suffix.height(px(16.0));
        assert_eq!(
            ctx.tree.children(outer.id()).unwrap(),
            [outer.root.prefix.id(), outer.suffix.id()]
        );
        semantic_snapshot(outer.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(outer.root.prefix.get_base().world_bounds().y0, 0.0);
        assert_eq!(outer.suffix.get_base().world_bounds().y0, 16.0);
        assert_eq!(outer.get_base().world_bounds().height(), 32.0);
    });
}
#[component(hierarchy:root {prefix})]
struct DynamicInner {
    #[child]
    root: DynChildren,
    #[child]
    prefix: Rect,
}
#[component(hierarchy:root {suffix})]
struct DynamicOuter {
    #[child]
    root: DynamicInner,
    #[child]
    suffix: Rect,
}
#[test]
fn queued_dynamic_children_preserve_both_owned_and_external_static_children() {
    with_build_context(|ctx| {
        let mut outer = DynamicOuter::build(ctx).unwrap();
        outer
            .root
            .root
            .width(px(100.0))
            .flex_direction(flex_column())
            .gap(px(4.0));
        outer.root.prefix.height(px(12.0));
        outer.suffix.height(px(16.0));
        let handle = outer.root.root.handle();
        let (id, _) = handle
            .push_with::<Rect, _>(|rect, _| {
                rect.height(px(20.0));
                Ok(())
            })
            .unwrap();
        semantic_snapshot(outer.as_mut(), ctx, (100.0, 100.0)).unwrap();
        let children = ctx.tree.children(outer.id()).unwrap();
        assert_eq!(&children[..2], [outer.root.prefix.id(), outer.suffix.id()]);
        assert_eq!(children.len(), 3);
        assert_eq!(outer.get_base().world_bounds().height(), 56.0);
        handle.remove(id).unwrap();
        semantic_snapshot(outer.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(
            ctx.tree.children(outer.id()).unwrap(),
            [outer.root.prefix.id(), outer.suffix.id()]
        );
        assert_eq!(outer.get_base().world_bounds().height(), 32.0);
    });
}
