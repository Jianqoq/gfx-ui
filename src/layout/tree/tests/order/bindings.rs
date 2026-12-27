use super::*;
use crate::{build::Widget, elements::Rect, layout::StyleExt, prelude::px, var::StateCell};

#[crate::macros::component(hierarchy:root {a b c})]
struct OrderedScene {
    #[child]
    root: Rect,
    #[child]
    a: Rect,
    #[child]
    b: Rect,
    #[child]
    c: Rect,
}

#[test]
fn native_layout_order_widget_bindings_move_live_widgets_and_preserve_semantic_order() {
    crate::testing::with_build_context(|ctx| {
        let mut scene = OrderedScene::build(ctx).unwrap();
        scene
            .root
            .width(px(90.0))
            .height(px(10.0))
            .automation_id("root");
        scene.a.width(px(30.0)).height(px(10.0)).automation_id("a");
        scene.b.width(px(30.0)).height(px(10.0)).automation_id("b");
        scene.c.width(px(30.0)).height(px(10.0)).automation_id("c");
        let order = StateCell::new(-1_i32);
        scene.b.layout_order(&order);
        let b = scene.b.id();
        for (rank, expected) in [(-1, (30.0, 0.0, 60.0)), (2, (0.0, 60.0, 30.0))] {
            order.set(rank);
            let snapshot =
                crate::testing::semantic_snapshot(scene.as_mut(), ctx, (90.0, 10.0)).unwrap();
            assert_eq!(
                (
                    x(ctx.tree, scene.a.id()),
                    x(ctx.tree, b),
                    x(ctx.tree, scene.c.id())
                ),
                expected
            );
            let root = snapshot.unique_node_by_automation_id("root").unwrap();
            assert_eq!(root.children.len(), 3);
            for (child, expected) in root.children.iter().zip(["a", "b", "c"]) {
                assert_eq!(
                    snapshot.node(*child).unwrap().automation_id.as_deref(),
                    Some(expected)
                );
            }
            assert_eq!(scene.b.id(), b);
        }
        scene.b.layout_order(0);
        order.set(i32::MIN);
        crate::testing::semantic_snapshot(scene.as_mut(), ctx, (90.0, 10.0)).unwrap();
        assert_eq!(ctx.tree.layout_order(b).unwrap(), 0);
        assert_eq!(
            (
                x(ctx.tree, scene.a.id()),
                x(ctx.tree, b),
                x(ctx.tree, scene.c.id())
            ),
            (0.0, 30.0, 60.0)
        );
        assert_eq!(
            ctx.tree.children(scene.root.id()).unwrap(),
            [scene.a.id(), b, scene.c.id()]
        );
    });
}
