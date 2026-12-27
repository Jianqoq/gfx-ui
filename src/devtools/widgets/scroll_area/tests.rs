use std::rc::Rc;

use gfx_ui::{
    build::{ElementSetup, Widget},
    interaction::{
        hit_test::rect::Rect as HitRect,
        spatial_index::{ClipRegion, Region},
    },
    lib::peniko::kurbo::Affine,
    props::BorderRadius,
    testing::{pointer_handler_counts, with_build_context},
};

use super::{ScrollArea, ScrollAreaStyle, ScrollBarPlacement, ScrollBarVisibility};
use super::{horizontal_axis_metrics, inherited_clip_contains};

#[test]
fn rejected_complete_style_preserves_axes_placement_and_scrollbar_geometry() {
    use gfx_ui::{elements::Empty, testing::semantic_snapshot};
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Empty>::build(ctx).unwrap();
        area.setup_styles(ScrollAreaStyle {
            axes: super::ScrollAxes::Both,
            placement: ScrollBarPlacement::Gutter,
            ..ScrollAreaStyle::default()
        })
        .unwrap();
        let width = area.scrollbar_width.get_val();
        for scroll_bar in [
            super::ScrollBarStyle {
                hit_thickness: f32::NAN,
                ..super::ScrollBarStyle::default()
            },
            super::ScrollBarStyle {
                hover_thickness: 20.0,
                ..super::ScrollBarStyle::default()
            },
        ] {
            assert!(
                area.setup_styles(ScrollAreaStyle {
                    axes: super::ScrollAxes::Horizontal,
                    placement: ScrollBarPlacement::Overlay,
                    scroll_bar,
                    ..ScrollAreaStyle::default()
                })
                .is_err()
            );
            assert_eq!(area.axes, super::ScrollAxes::Both);
            assert_eq!(area.placement, ScrollBarPlacement::Gutter);
            assert_eq!(area.scrollbar_width.get_val(), width);
            semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
        }
        area.setup_styles(ScrollAreaStyle {
            axes: super::ScrollAxes::Horizontal,
            placement: ScrollBarPlacement::Overlay,
            ..ScrollAreaStyle::default()
        })
        .unwrap();
        assert_eq!(area.axes, super::ScrollAxes::Horizontal);
        assert_eq!(area.placement, ScrollBarPlacement::Overlay);
    });
}

#[test]
fn rejected_scrollbar_style_does_not_change_reserved_width_or_poison_the_frame() {
    use gfx_ui::{elements::Empty, testing::semantic_snapshot};
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Empty>::build(ctx).unwrap();
        let width = area.scrollbar_width.get_val();
        for style in [
            super::ScrollBarStyle {
                hit_thickness: f32::NAN,
                ..super::ScrollBarStyle::default()
            },
            super::ScrollBarStyle {
                hover_thickness: 20.0,
                ..super::ScrollBarStyle::default()
            },
        ] {
            assert!(area.scroll_bar_style(style).is_err());
            assert_eq!(area.scrollbar_width.get_val(), width);
            semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
        }
    });
}

#[test]
fn invalid_authored_and_reactive_scroll_metrics_fail_the_frame_and_recover() {
    use gfx_ui::{elements::Empty, testing::semantic_snapshot, var::StateCell};
    with_build_context(|ctx| {
        let mut area = ScrollArea::<Empty>::build(ctx).unwrap();
        for invalid in [f32::NAN, f32::INFINITY, -1.0] {
            area.scrollbar_width(invalid);
            assert!(semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).is_err());
            area.scrollbar_width(8.0);
            semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
        }
        let inset = StateCell::new(0.0);
        area.bind_horizontal_metrics_inset(&inset);
        inset.set(f32::NAN);
        assert!(semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).is_err());
        inset.set(0.0);
        semantic_snapshot(area.as_mut(), ctx, (100.0, 100.0)).unwrap();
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
    assert_eq!(style.placement, ScrollBarPlacement::Overlay);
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

// Regression: an OnHover scrollbar is a sibling of the viewport, so viewport-only hover wiring
// cannot observe the pointer once the scrollbar itself wins hit testing. Dragging the hidden thumb
// must also reveal it immediately.
#[test]
fn hover_visibility_is_wired_to_the_scrollbar_and_its_drag_thumb() {
    with_build_context(|ctx| {
        let mut area = ScrollArea::<gfx_ui::elements::Rect>::build(ctx).unwrap();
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
        let mut area = ScrollArea::<gfx_ui::elements::Rect>::build(ctx).unwrap();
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

#[test]
fn fixed_horizontal_inset_uses_only_the_remaining_scrollable_viewport() {
    assert_eq!(
        horizontal_axis_metrics(300.0, 1_000.0, 200.0).unwrap(),
        (100.0, 800.0)
    );
    assert_eq!(
        horizontal_axis_metrics(300.0, 1_000.0, 0.0).unwrap(),
        (300.0, 1_000.0)
    );
    assert_eq!(
        horizontal_axis_metrics(300.0, 1_000.0, 300.0).unwrap(),
        (0.0, 0.0)
    );
    assert_eq!(
        horizontal_axis_metrics(300.0, 1_000.0, 400.0).unwrap(),
        (0.0, 0.0)
    );
}
