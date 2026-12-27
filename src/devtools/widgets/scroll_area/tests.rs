use std::rc::Rc;

use gfx_ui::{
    build::{ElementSetup, Widget},
    elements::Rect,
    interaction::{
        hit_test::rect::Rect as HitRect,
        spatial_index::{ClipRegion, Region},
    },
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    prelude::px,
    props::BorderRadius,
    testing::{pointer_handler_counts, settled_semantic_snapshot, with_build_context},
};

use super::{ScrollArea, ScrollAreaStyle, ScrollBarVisibility, inherited_clip_contains};

// A disabled horizontal rail still allocated a widget and installed a second scroll target.
// Inspector panes only scroll vertically, even when a label is wider than its viewport.
#[test]
fn inspector_scrolls_vertically_without_allocating_a_horizontal_rail() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Rect>::build(ctx).unwrap();
        area.width(px(160.0)).height(px(100.0)).pad_left(px(12.0));
        area.content
            .width(px(320.0))
            .height(px(300.0))
            .flex_shrink(0.0);
        settled_semantic_snapshot(area.as_mut(), ctx, (160.0, 100.0)).unwrap();
        let controller = area.controller();
        let viewport = controller.viewport().unwrap();
        assert_eq!((viewport.x, viewport.y), (12.0, 0.0));
        assert_eq!((viewport.width, viewport.height), (148.0, 100.0));
        assert_eq!(controller.vertical_controller().max_offset(), 200.0);
        assert_eq!(
            ctx.tree.children(area.id()).unwrap(),
            [area.content.id(), area.vertical.id()]
        );
    });
}

#[test]
fn rejected_scrollbar_style_preserves_the_live_hit_target() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Rect>::build(ctx).unwrap();
        area.width(px(100.0)).height(px(100.0));
        area.content
            .width(px(100.0))
            .height(px(400.0))
            .flex_shrink(0.0);
        let style = ScrollAreaStyle::default();
        area.setup_styles(style).unwrap();
        settled_semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
        assert_eq!(area.controller().vertical_controller().max_offset(), 300.0);
        let target = area.vertical.thumb_target.get_base().get_size();
        assert_eq!(target.0, style.scroll_bar.hit_thickness);
        for invalid in [
            super::ScrollBarStyle {
                hit_thickness: f32::NAN,
                ..style.scroll_bar
            },
            super::ScrollBarStyle {
                hover_thickness: 20.0,
                ..style.scroll_bar
            },
        ] {
            assert!(
                area.setup_styles(ScrollAreaStyle {
                    scroll_bar: invalid,
                    ..style
                })
                .is_err()
            );
            settled_semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
            assert_eq!(area.vertical.thumb_target.get_base().get_size(), target);
        }
    });
}

fn clip(width: f32, height: f32) -> ClipRegion {
    ClipRegion {
        region: Region {
            x: 0.0,
            y: 0.0,
            width,
            height,
            transform: Affine::IDENTITY,
            shape: Rc::new(
                HitRect::try_new(0.0, 0.0, width, height, BorderRadius::all(0.0)).unwrap(),
            ),
        },
    }
}

// Regression: ScrollArea installs its own child clip, but that must not erase an ancestor clip.
// The old hit-test path checked only the viewport bounds, so a viewport larger than its clipped
// parent remained interactive in the visually hidden region.
#[test]
fn inherited_clip_rejects_hidden_viewport_pixels() {
    let parent_clip = clip(40.0, 40.0);

    assert!(inherited_clip_contains(Some(&parent_clip), (20.0, 20.0)));
    assert!(!inherited_clip_contains(Some(&parent_clip), (60.0, 20.0)));
    assert!(inherited_clip_contains(None, (60.0, 20.0)));
}

// Regression: scrollable composites previously invented their own always-visible square rails.
// ScrollArea now owns one delayed overlay contract so wrappers such as TreeView cannot diverge.
#[test]
fn default_scrollbar_is_a_delayed_round_overlay() {
    let style = ScrollAreaStyle::default();
    assert_eq!(style.scroll_bar.resting_thickness, 8.0);
    assert_eq!(style.scroll_bar.hover_thickness, 8.0);
    assert_eq!(style.scroll_bar.hit_thickness, 8.0);
    assert_eq!(
        style.scroll_bar.border_radius,
        style.scroll_bar.resting_thickness / 2.0
    );
    assert!(matches!(
        style.scroll_bar.visibility,
        ScrollBarVisibility::OnHover {
            show_delay: Some(_),
            hide_delay: Some(_),
            ..
        }
    ));
}

// The rail can win hit testing over the viewport. It and its drag thumb must keep the
// overlay visible even when the viewport no longer receives pointer events.
#[test]
fn hover_visibility_is_wired_to_the_scrollbar_and_its_drag_thumb() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Rect>::build(ctx).unwrap();
        area.setup_styles(ScrollAreaStyle::default()).unwrap();
        area.setup_events(ctx, ()).unwrap();

        let viewport = pointer_handler_counts(ctx, area.viewport.id());
        let vertical = pointer_handler_counts(ctx, area.vertical.id());
        let thumb = pointer_handler_counts(ctx, area.vertical.thumb_target.id());

        assert!(viewport.hovered > 0 && viewport.hovered_out > 0);
        assert!(
            vertical.hovered > 0 && vertical.hovered_out > 0,
            "the scrollbar rail must own the same hover visibility behavior as the viewport"
        );
        assert!(
            thumb.drag_started >= 2,
            "the thumb needs both native scrolling and visibility drag-start handlers"
        );
        assert!(
            thumb.drag_ended > 0,
            "drag release must retire visibility activity after captured movement"
        );
    });
}

#[test]
fn persistent_scrollbar_still_wires_hover_when_its_thickness_animates() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Rect>::build(ctx).unwrap();
        area.setup_styles(ScrollAreaStyle {
            scroll_bar: super::ScrollBarStyle {
                resting_thickness: 3.0,
                hover_thickness: 8.0,
                hit_thickness: 12.0,
                thickness_transition: gfx_ui::MotionPolicy::Animated(
                    std::time::Duration::from_millis(120),
                ),
                visibility: ScrollBarVisibility::Always,
                ..super::ScrollBarStyle::default()
            },
            ..ScrollAreaStyle::default()
        })
        .unwrap();
        area.setup_events(ctx, ()).unwrap();

        let vertical = pointer_handler_counts(ctx, area.vertical.id());
        let thumb = pointer_handler_counts(ctx, area.vertical.thumb_target.id());
        assert!(vertical.hovered > 0 && vertical.hovered_out > 0);
        assert!(thumb.drag_started >= 2 && thumb.drag_ended > 0);
    });
}
