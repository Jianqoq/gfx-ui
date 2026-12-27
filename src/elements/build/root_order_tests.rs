//! A root alias must not split one logical sibling set into separate input passes.
use crate::{
    build::{BuildContext, Widget},
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    input::MouseButton,
    layout::StyleExt,
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};

#[component(hierarchy:root {inside})]
struct Inner {
    #[child]
    root: Rect,
    #[child]
    inside: Rect,
}
#[component(hierarchy:inner {outside},prepare:prepare)]
struct Alias {
    #[child]
    inner: Inner,
    #[child]
    outside: Rect,
    #[default(crate::var::StateCell::new(false))]
    reverse: crate::var::StateCell<bool>,
}
impl Alias {
    fn prepare(&mut self, ctx: &mut BuildContext) -> crate::errors::Result<()> {
        // The source owns one direct-child order even when Rust ownership spans aliases.
        let ids = if self.reverse.get_val() {
            [self.inner.inside.id(), self.outside.id()]
        } else {
            [self.outside.id(), self.inner.inside.id()]
        };
        ctx.tree.set_children(self.id(), &ids)?;
        Ok(())
    }
}

#[test]
fn root_alias_uses_committed_logical_sibling_order_for_overlapping_hits() {
    with_build_context(|ctx| {
        let mut alias = Alias::build(ctx).unwrap();
        alias.width(px(200.)).height(px(40.));
        for child in [&mut alias.inner.inside, &mut alias.outside] {
            child
                .position(absolute())
                .inset_left(px(0.))
                .inset_top(px(0.))
                .width(px(200.))
                .height(px(40.));
            child.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
        }
        settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
        assert_eq!(
            ctx.tree.children(alias.id()).unwrap(),
            [alias.outside.id(), alias.inner.inside.id()]
        );
        let mut hit = BoxHitTestResult::default();
        assert!(alias.hit_test(&mut hit, (30., 20.), None).unwrap());
        assert_eq!(hit.entries()[0].target, alias.inner.inside.id());
    });
}
#[test]
fn peer_layers_span_both_wrapped_and_authored_children_without_reordering_semantics() {
    with_build_context(|ctx| {
        let mut alias = Alias::build(ctx).unwrap();
        alias.width(px(200.)).height(px(40.));
        for child in [&mut alias.inner.inside, &mut alias.outside] {
            child
                .position(absolute())
                .inset_left(px(0.))
                .inset_top(px(0.))
                .width(px(200.))
                .height(px(40.));
            child.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
        }
        for layer in [1, 0, 1] {
            alias.outside.paint_layer(layer);
            settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
            let mut hit = BoxHitTestResult::default();
            assert!(alias.hit_test(&mut hit, (30., 20.), None).unwrap());
            let wanted = if layer == 0 {
                alias.inner.inside.id()
            } else {
                alias.outside.id()
            };
            assert_eq!(hit.entries()[0].target, wanted);
            assert_eq!(
                ctx.tree.children(alias.id()).unwrap(),
                [alias.outside.id(), alias.inner.inside.id()]
            );
        }
    });
}

fn configure(alias: &mut Alias, ctx: &mut BuildContext) {
    alias.width(px(200.)).height(px(40.));
    for child in [&mut alias.inner.inside, &mut alias.outside] {
        child
            .position(absolute())
            .inset_left(px(0.))
            .inset_top(px(0.))
            .width(px(200.))
            .height(px(40.));
        child.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
    }
}
fn hit(widget: &impl Widget, point: (f32, f32)) -> crate::ids::ElementId {
    let mut result = BoxHitTestResult::default();
    assert!(widget.hit_test(&mut result, point, None).unwrap());
    result.entries()[0].target
}
#[test]
fn committed_source_order_changes_replace_the_projection_without_rebuilding_widgets() {
    with_build_context(|ctx| {
        let mut alias = Alias::build(ctx).unwrap();
        configure(&mut alias, ctx);
        let owners = [alias.id(), alias.inner.inside.id(), alias.outside.id()];
        for reverse in [false, true, false] {
            alias.reverse.set(reverse);
            settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
            assert_eq!(
                hit(alias.as_ref(), (30., 20.)),
                if reverse {
                    alias.outside.id()
                } else {
                    alias.inner.inside.id()
                }
            );
            assert_eq!(
                owners,
                [alias.id(), alias.inner.inside.id(), alias.outside.id()]
            );
        }
    });
}
#[component(hierarchy:alias)]
struct Nested {
    #[child]
    alias: Alias,
}
#[test]
fn root_only_aliases_forward_peer_priority_and_hidden_descendants() {
    with_build_context(|ctx| {
        let mut nested = Nested::build(ctx).unwrap();
        configure(&mut nested.alias, ctx);
        settled_semantic_snapshot(nested.as_mut(), ctx, (200., 40.)).unwrap();
        assert_eq!(
            hit(nested.as_ref(), (30., 20.)),
            nested.alias.inner.inside.id()
        );
        nested.alias.inner.inside.visible(false);
        settled_semantic_snapshot(nested.as_mut(), ctx, (200., 40.)).unwrap();
        assert_eq!(hit(nested.as_ref(), (30., 20.)), nested.alias.outside.id());
    });
}
#[component(hierarchy:root {inside})]
struct OverlayInner {
    #[child]
    root: Rect,
    #[child]
    #[overlay]
    inside: Rect,
}
#[component(hierarchy:inner {outside})]
struct OverlayAlias {
    #[child]
    inner: OverlayInner,
    #[child]
    outside: Rect,
}
#[test]
fn explicit_overlay_plane_remains_above_ordinary_peers_across_aliases() {
    with_build_context(|ctx| {
        let mut alias = OverlayAlias::build(ctx).unwrap();
        alias.width(px(200.)).height(px(40.));
        for child in [&mut alias.inner.inside, &mut alias.outside] {
            child
                .position(absolute())
                .inset_left(px(0.))
                .inset_top(px(0.))
                .width(px(200.))
                .height(px(40.));
            child.on_clicked(ctx, MouseButton::Left, |_| Ok(()));
        }
        alias.outside.paint_layer(i32::MAX);
        settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
        assert_eq!(hit(alias.as_ref(), (30., 20.)), alias.inner.inside.id());
        assert_eq!(
            ctx.tree.children(alias.id()).unwrap(),
            [alias.inner.inside.id(), alias.outside.id()]
        );
    });
}
#[test]
fn live_declared_child_clip_remains_a_separate_presentation_boundary() {
    with_build_context(|ctx| {
        let mut alias = Alias::build(ctx).unwrap();
        configure(&mut alias, ctx);
        alias.inner.root.clip_children(true);
        settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
        // A declared clip stays atomic: private content is rendered inside its own scope,
        // then the caller's child scope. Never split one antialiased clip per peer.
        assert_eq!(hit(alias.as_ref(), (30., 20.)), alias.outside.id());
        alias.inner.root.clip_children(false);
        settled_semantic_snapshot(alias.as_mut(), ctx, (200., 40.)).unwrap();
        assert_eq!(hit(alias.as_ref(), (30., 20.)), alias.inner.inside.id());
    });
}
