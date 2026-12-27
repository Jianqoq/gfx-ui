use gfx_ui::{
    build::Widget,
    elements::{DynChildren, Rect},
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    lib::taffy::Position,
    macros::component,
    prelude::*,
    props::BorderRadius,
    testing::{settled_semantic_snapshot, with_build_context},
};

#[component(hierarchy:root {clip {flow target {leaf}}})]
struct Sample {
    #[child]
    root: Rect,
    #[child]
    clip: DynChildren,
    #[child]
    flow: Rect,
    #[child]
    target: Rect,
    #[child]
    leaf: Rect,
}

#[test]
fn containing_block_clips_allow_only_descendants_anchored_beyond_the_boundary_to_escape() {
    with_build_context(|ctx| {
        let mut sample = Sample::build(ctx).unwrap();
        sample.root.width(px(240.0)).height(px(176.0));
        sample
            .clip
            .width(px(80.0))
            .height(px(80.0))
            .margin_left(px(10.0))
            .margin_top(px(10.0));
        sample
            .clip
            .surface_mut()
            .border_radius(BorderRadius::all(12.0))
            .clip_positioned_overflow(true);
        sample
            .flow
            .width(px(148.0))
            .height(px(18.0))
            .flex_shrink(0.0);
        sample
            .target
            .position(Position::Absolute)
            .inset_left(px(110.0))
            .inset_top(px(50.0))
            .width(px(20.0))
            .height(px(20.0));
        sample.leaf.width(px(20.0)).height(px(20.0));
        let clip_id = sample.clip.id();
        let flow_id = sample.flow.id();
        let leaf_id = sample.leaf.id();

        for (position, overflow, hard, hit) in [
            (Position::Static, true, false, true),
            (Position::Relative, true, false, false),
            (Position::Static, true, true, false),
            (Position::Static, false, false, true),
            (Position::Static, true, false, true),
        ] {
            sample.clip.position(position).clip_children(hard);
            sample.clip.surface_mut().clip_positioned_overflow(overflow);
            settled_semantic_snapshot(sample.as_mut(), ctx, (240.0, 176.0)).unwrap();
            let path = |point| {
                let mut result = BoxHitTestResult::new();
                sample.hit_test(&mut result, point, None).unwrap();
                result
                    .entries()
                    .iter()
                    .map(|entry| entry.target)
                    .collect::<Vec<_>>()
            };
            let point = if position == Position::Relative {
                (125.0, 65.0)
            } else {
                (115.0, 55.0)
            };
            let target = path(point);
            assert_eq!(
                target.contains(&leaf_id),
                hit,
                "{position:?} overflow {overflow} hard {hard}"
            );
            if hit {
                assert!(
                    target.contains(&clip_id),
                    "escaped descendants retain their event ancestry"
                );
            }
            assert_eq!(path((105.0, 20.0)).contains(&flow_id), !overflow && !hard);
            assert_eq!(path((11.0, 11.0)).contains(&flow_id), !overflow && !hard);
            assert!(path((32.0, 20.0)).contains(&flow_id));
        }
    });
}

#[test]
fn selecting_positioning_ancestry_preserves_the_child_clip_switch() {
    with_build_context(|ctx| {
        let mut sample = Sample::build(ctx).unwrap();
        sample.root.width(px(240.)).height(px(176.));
        sample
            .clip
            .position(Position::Static)
            .width(px(80.))
            .height(px(80.))
            .clip_children(true);
        sample.flow.width(px(140.)).height(px(16.)).flex_shrink(0.);
        sample
            .target
            .position(Position::Absolute)
            .inset_left(px(108.))
            .inset_top(px(32.))
            .width(px(20.))
            .height(px(20.));
        sample.leaf.width(px(20.)).height(px(20.));
        let leaf = sample.leaf.id();
        let flow = sample.flow.id();
        let mut check = |sample: &mut Sample, overflow_hit, flow_hit| {
            settled_semantic_snapshot(sample, ctx, (240., 176.)).unwrap();
            for (id, point, expected) in [
                (leaf, (112., 36.), overflow_hit),
                (flow, (112., 6.), flow_hit),
            ] {
                let mut hits = BoxHitTestResult::new();
                sample.hit_test(&mut hits, point, None).unwrap();
                assert_eq!(
                    hits.entries().iter().any(|entry| entry.target == id),
                    expected,
                    "hit at {point:?}",
                );
            }
        };

        check(sample.as_mut(), false, false);
        sample
            .clip
            .surface_mut()
            .clip_children_follow_positioning(true);
        check(sample.as_mut(), true, false);
        sample.clip.clip_children(false);
        check(sample.as_mut(), true, true);
        sample.clip.clip_children(true);
        check(sample.as_mut(), true, false);
        sample
            .clip
            .surface_mut()
            .clip_children_follow_positioning(false);
        check(sample.as_mut(), false, false);
    });
}
