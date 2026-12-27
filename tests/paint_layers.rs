//! Ordinary native sibling layers share paint and reverse input order without changing layout.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};
#[component(hierarchy:root {first second third})]
struct Layers {
    #[child]
    root: Rect,
    #[child]
    first: Rect,
    #[child]
    second: Rect,
    #[child]
    third: Rect,
}
#[test]
fn static_layers_change_hit_priority_without_tree_geometry_or_semantic_reordering() {
    with_build_context(|ctx| {
        let mut s = Layers::build(ctx).unwrap();
        s.root.width(px(80.)).height(px(80.));
        for (name, w) in [
            ("first", &mut s.first),
            ("second", &mut s.second),
            ("third", &mut s.third),
        ] {
            w.position(absolute())
                .inset(px(0.))
                .width(px(60.))
                .height(px(60.))
                .accessible_name(name);
            w.on_activated(ctx, |_| Ok(()));
        }
        let original = settled_semantic_snapshot(s.as_mut(), ctx, (80., 80.)).unwrap();
        let generation = ctx.tree.structure_generation();
        for (layers, winner) in [
            ([0, 0, 0], s.third.id()),
            ([20, 10, 0], s.first.id()),
            ([20, 20, 0], s.second.id()),
            ([-1, 0, -2], s.second.id()),
            ([0, 0, 0], s.third.id()),
        ] {
            for (w, z) in [
                (&mut s.first, layers[0]),
                (&mut s.second, layers[1]),
                (&mut s.third, layers[2]),
            ] {
                w.paint_layer(z);
            }
            let mut hit = BoxHitTestResult::default();
            assert!(s.hit_test(&mut hit, (10., 10.), None).unwrap());
            assert_eq!(hit.entries()[0].target, winner);
            let snapshot = settled_semantic_snapshot(s.as_mut(), ctx, (80., 80.)).unwrap();
            assert_eq!(original.nodes, snapshot.nodes);
            assert_eq!(ctx.tree.structure_generation(), generation);
        }
    });
}
