use super::behavior::ScrollConsumption;
use super::*;
use std::{cell::Cell, rc::Rc};

use crate::{
    hit_test::result::BoxHitTestResult,
    interaction::flags::Interaction,
    testing::{semantic_snapshot, with_build_context},
};

#[test]
fn scrollbar_registers_pointer_and_semantic_scroll_targets() {
    with_build_context(|ctx| {
        let scroll_bar = ScrollBarY::build(ctx).unwrap();
        let scroll_id = scroll_bar.id();
        let scroll_interaction = scroll_bar.get_base().get_interaction().get();
        assert!(scroll_interaction.contains(Interaction::FOCUS_PRESERVING));
        assert!(!scroll_interaction.contains(Interaction::FOCUSABLE));
        assert!(
            scroll_bar
                .thumb_target
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::DRAGGABLE)
        );
        assert_eq!(
            ctx.event_hooks
                .on_drag
                .callback_count(&scroll_bar.thumb_target.id()),
            1
        );
        assert_eq!(ctx.event_hooks.on_wheel.callback_count(&scroll_id), 1);
        assert!(!ctx.event_hooks.on_mouse_down.contains_key(&scroll_id));
        assert!(
            ctx.event_hooks
                .on_mouse_down
                .contains_key(&scroll_bar.rail_target.id())
        );
        assert_eq!(ctx.event_hooks.on_scroll_by.callback_count(&scroll_id), 1);

        // Regression: a viewport target must expose the same device and deterministic semantic paths
        // as the scrollbar itself. Registering only Wheel made scroll_into_view unable to find the
        // clipped scrolling ancestor even though pointer scrolling worked.
        let mut viewport = Rect::build(ctx).unwrap();
        let viewport_id = viewport.id();
        scroll_bar.install_scroll_target(viewport.as_mut(), ctx);
        assert_eq!(ctx.event_hooks.on_wheel.callback_count(&viewport_id), 1);
        assert_eq!(ctx.event_hooks.on_scroll_by.callback_count(&viewport_id), 1);
        assert!(
            viewport
                .get_base()
                .get_interaction()
                .get()
                .contains(Interaction::SEMANTIC_SCROLLABLE)
        );
    });
}

#[test]
fn scrollbar_updates_visibility_without_a_second_layout_pass() {
    with_build_context(|ctx| {
        let mut scroll_bar = ScrollBarY::build(ctx).unwrap();

        // Regression: composite owners learn viewport/content sizes after Taffy. The scrollbar must
        // expose its manually positioned visuals in that same transaction without dirtying Taffy and
        // forcing a redundant whole-frame retry.
        scroll_bar.before_compute_layout(ctx, true).unwrap();
        assert!(!scroll_bar.thumb.is_visible());
        scroll_bar.set_viewport_size((100.0, 100.0)).unwrap();
        scroll_bar.set_content_size((100.0, 500.0)).unwrap();
        assert!(scroll_bar.thumb.is_visible());
        assert!(
            scroll_bar.background.is_visible(),
            "the full-rail background is part of every active scrollbar"
        );
        assert!(!scroll_bar.decrement_arrow.is_visible());
        assert!(!scroll_bar.increment_arrow.is_visible());
        assert!(
            !scroll_bar
                .thumb
                .get_base()
                .is_common_dirty(ScrollBarY::LAYOUT_DIRTY)
        );
    });
}

#[test]
fn scrollbar_participation_preserves_visibility_display_and_live_styles() {
    fn check<D: ScrollAxis>(ctx: &mut BuildContext<'_>) {
        let mut bar = ScrollBar::<D>::build(ctx).unwrap();
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        bar.set_rail_size((100.0, 100.0)).unwrap();
        let visible = crate::var::StateCell::new(true);
        bar.background.visible(&visible);
        // Exercise the actual preparation path as overflow, ancestry, authored visibility,
        // endpoint policy, and authored display change; participation must not erase any of them.
        for (parent_visible, self_visible, overflow, endpoints, display) in [
            (true, true, true, true, taffy::Display::Grid),
            (true, true, false, true, taffy::Display::Grid),
            (true, true, true, false, taffy::Display::Grid),
            (false, true, true, true, taffy::Display::Grid),
            (true, false, true, true, taffy::Display::Grid),
            (true, true, true, true, taffy::Display::None),
            (true, true, true, true, taffy::Display::Block),
        ] {
            visible.set(self_visible);
            bar.background.display(display);
            bar.show_endpoints(endpoints);
            bar.set_content_size(if overflow {
                (400.0, 400.0)
            } else {
                (100.0, 100.0)
            })
            .unwrap();
            bar.before_compute_layout(ctx, parent_visible).unwrap();
            let active = parent_visible && overflow;
            for (id, authored, visible) in [
                (bar.background.id(), display, active && self_visible),
                (bar.thumb.id(), bar.thumb.style().display.get(), active),
                (
                    bar.decrement_target.id(),
                    bar.decrement_target.style().display.get(),
                    active && endpoints,
                ),
                (
                    bar.increment_target.id(),
                    bar.increment_target.style().display.get(),
                    active && endpoints,
                ),
            ] {
                let expected = if visible {
                    authored
                } else {
                    taffy::Display::None
                };
                assert_eq!(ctx.tree.taffy_style(id).unwrap().display, expected);
            }
            assert_eq!(bar.background.style().display.get(), display);
        }
        // Unchanged participation still lets normal widget preparation publish dirty properties.
        for width in [41.0, 63.0] {
            bar.background.width(crate::prelude::px(width));
            bar.before_compute_layout(ctx, true).unwrap();
            let expected: taffy::Dimension = crate::prelude::px(width).into();
            let style = ctx.tree.taffy_style(bar.background.id()).unwrap();
            assert_eq!(style.size.width, expected);
        }
    }
    with_build_context(|ctx| {
        check::<ScrollHorizontal>(ctx);
        check::<ScrollVertical>(ctx);
    });
}

#[test]
fn unchanged_scrollbar_layout_does_not_read_unrelated_style() {
    fn check<D: ScrollAxis>(ctx: &mut BuildContext<'_>) {
        let mut bar = ScrollBar::<D>::build(ctx).unwrap();
        bar.set_viewport_size((100.0, 100.0)).unwrap();
        bar.set_rail_size((100.0, 100.0)).unwrap();
        let names = Rc::new(std::cell::RefCell::new(Vec::new()));
        bar.background.style_mut().grid_template_row_names =
            crate::var::Variable::new(names.clone());
        for (overflow, parent_visible, self_visible) in [
            (true, true, true),
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            bar.set_content_size(if overflow {
                (400.0, 400.0)
            } else {
                (100.0, 100.0)
            })
            .unwrap();
            bar.background.visible(self_visible);
            bar.before_compute_layout(ctx, parent_visible).unwrap();
            // A stable pass needs only participation/visibility/display. Borrowing an unrelated
            // property makes eager full-Style conversion fail deterministically, without a timer
            // threshold or production instrumentation. This also covers retained hidden bars.
            let _unrelated_style = names.borrow_mut();
            bar.before_compute_layout(ctx, parent_visible).unwrap();
        }
    }
    with_build_context(|ctx| {
        check::<ScrollHorizontal>(ctx);
        check::<ScrollVertical>(ctx);
    });
}

#[test]
fn painted_thickness_expands_toward_the_leading_cross_axis_edge() {
    let origin = (10.0, 20.0);
    let rail_size = (100.0, 80.0);
    let compact = resolve_cross_axis_thickness(12.0, 3.0, false).unwrap();
    let expanded = resolve_cross_axis_thickness(12.0, 8.0, false).unwrap();

    let (vertical_root, vertical_root_size) =
        ScrollVertical::rect(origin, rail_size, 0.0, 80.0, compact.hit, 0.0, compact.hit);
    let (vertical_compact, vertical_compact_size) = ScrollVertical::rect(
        origin,
        rail_size,
        0.0,
        80.0,
        compact.hit,
        compact.paint_start,
        compact.paint,
    );
    let (vertical_expanded, vertical_expanded_size) = ScrollVertical::rect(
        origin,
        rail_size,
        0.0,
        80.0,
        expanded.hit,
        expanded.paint_start,
        expanded.paint,
    );
    assert_eq!((vertical_root.0, vertical_root_size.0), (98.0, 12.0));
    assert_eq!((vertical_compact.0, vertical_compact_size.0), (107.0, 3.0));
    assert_eq!(
        (vertical_expanded.0, vertical_expanded_size.0),
        (102.0, 8.0)
    );

    let (horizontal_root, horizontal_root_size) =
        ScrollHorizontal::rect(origin, rail_size, 0.0, 100.0, compact.hit, 0.0, compact.hit);
    let (horizontal_compact, horizontal_compact_size) = ScrollHorizontal::rect(
        origin,
        rail_size,
        0.0,
        100.0,
        compact.hit,
        compact.paint_start,
        compact.paint,
    );
    let (horizontal_expanded, horizontal_expanded_size) = ScrollHorizontal::rect(
        origin,
        rail_size,
        0.0,
        100.0,
        expanded.hit,
        expanded.paint_start,
        expanded.paint,
    );
    assert_eq!((horizontal_root.1, horizontal_root_size.1), (88.0, 12.0));
    assert_eq!(
        (horizontal_compact.1, horizontal_compact_size.1),
        (97.0, 3.0)
    );
    assert_eq!(
        (horizontal_expanded.1, horizontal_expanded_size.1),
        (92.0, 8.0)
    );
}

#[test]
fn centered_scrollbar_paint_keeps_the_whole_pointer_strip() {
    for (hit, paint, start, thickness) in [
        (15.0, 9.0, 3.0, 9.0),
        (12.0, 3.0, 4.5, 3.0),
        (4.0, 9.0, 0.0, 4.0),
    ] {
        let metrics = resolve_cross_axis_thickness(hit, paint, true).unwrap();
        assert_eq!(
            (metrics.hit, metrics.paint, metrics.paint_start),
            (hit, thickness, start)
        );
    }
}

#[test]
fn endpoint_hit_path_excludes_the_independent_rail_paging_target() {
    with_build_context(|ctx| {
        let mut scroll_bar = ScrollBarY::build(ctx).unwrap();
        scroll_bar
            .thickness(12.0)
            .show_endpoints(true)
            .endpoint_extent(16.0);
        scroll_bar.set_viewport_size((100.0, 100.0)).unwrap();
        scroll_bar.set_content_size((100.0, 500.0)).unwrap();
        scroll_bar.set_rail_size((100.0, 100.0)).unwrap();
        semantic_snapshot(scroll_bar.as_mut(), ctx, (100.0, 100.0)).unwrap();

        let origin = scroll_bar.increment_target.get_base().get_global_pos();
        let size = scroll_bar.increment_target.get_base().get_size();
        let point = (origin.0 + size.0 / 2.0, origin.1 + size.1 / 2.0);
        let mut result = BoxHitTestResult::new();

        assert!(scroll_bar.hit_test(&mut result, point, None).unwrap());
        assert!(
            result
                .entries()
                .iter()
                .any(|entry| entry.target == scroll_bar.increment_target.id())
        );
        assert!(
            result
                .entries()
                .iter()
                .all(|entry| entry.target != scroll_bar.rail_target.id())
        );
    });
}

#[test]
fn moving_the_rail_updates_paint_and_hit_without_changing_scroll_metrics() {
    with_build_context(|ctx| {
        let mut bar = ScrollBarX::build(ctx).unwrap();
        bar.thickness(10.0);
        bar.set_metrics((100.0, 50.0), (400.0, 50.0), None).unwrap();
        bar.set_offset(100.0).unwrap();
        semantic_snapshot(bar.as_mut(), ctx, (160.0, 80.0)).unwrap();
        let previous = bar.thumb.get_base().world_bounds();

        assert!(bar.set_rail_origin((12.0, -5.0)).unwrap());
        assert!(!bar.set_rail_origin((12.0, -5.0)).unwrap());
        assert!(bar.set_rail_origin((3.0, f32::NAN)).is_err());
        semantic_snapshot(bar.as_mut(), ctx, (160.0, 80.0)).unwrap();
        let current = bar.thumb.get_base().world_bounds();
        assert_eq!(current, previous + peniko::kurbo::Vec2::new(12.0, -5.0));
        assert_eq!(bar.controller().logical_offset(), 100.0);
        assert_eq!(bar.controller().max_offset(), 300.0);

        let mut result = BoxHitTestResult::new();
        let center = current.center();
        assert!(
            bar.hit_test(&mut result, (center.x as f32, center.y as f32), None)
                .unwrap()
        );
        assert!(
            result
                .entries()
                .iter()
                .any(|hit| hit.target == bar.thumb_target.id())
        );
    });
}

#[test]
fn default_wheel_sensitivity_adapts_to_the_live_viewport() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((200.0, 400.0));

    assert_eq!(state.sensitivity.get_val(), None);
    assert_eq!(
        ScrollBar::<ScrollVertical>::wheel_sensitivity(&state).unwrap(),
        40.0
    );
    assert_eq!(
        ScrollBar::<ScrollHorizontal>::wheel_sensitivity(&state).unwrap(),
        40.0
    );
}

#[test]
fn automatic_wheel_sensitivity_scales_with_bounded_extremes() {
    assert_eq!(automatic_wheel_sensitivity(20.0).unwrap(), 40.0);
    assert_eq!(automatic_wheel_sensitivity(400.0).unwrap(), 40.0);
    assert_eq!(automatic_wheel_sensitivity(1_000.0).unwrap(), 100.0);
    assert_eq!(automatic_wheel_sensitivity(2_000.0).unwrap(), 120.0);
    assert_eq!(automatic_wheel_sensitivity(0.0).unwrap(), 0.0);
    assert!(automatic_wheel_sensitivity(-400.0).is_err());
    assert!(automatic_wheel_sensitivity(f32::NAN).is_err());
    assert!(automatic_wheel_sensitivity(f32::INFINITY).is_err());
}

#[test]
fn fixed_wheel_sensitivity_can_return_to_live_viewport_scaling() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((200.0, 400.0));
    state.sensitivity.set(Some(42.0));

    assert_eq!(
        ScrollBar::<ScrollVertical>::wheel_sensitivity(&state).unwrap(),
        42.0
    );

    state.sensitivity.set(None);
    assert_eq!(
        ScrollBar::<ScrollVertical>::wheel_sensitivity(&state).unwrap(),
        40.0
    );
}

#[test]
fn routed_wheel_uses_the_live_axis_scale_and_reports_only_consumed_device_input() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((500.0, 100.0));
    state.content_size.set((600.0, 100.0));
    let controller: ScrollControllerX = ScrollController {
        state,
        phantom: PhantomData,
    };
    assert_eq!(controller.scroll_wheel(-1.0).unwrap(), -1.0);
    assert_eq!(controller.logical_offset(), 50.0);
    assert_eq!(controller.scroll_wheel(-2.0).unwrap(), -1.0);
    assert_eq!(controller.logical_offset(), 100.0);
    assert_eq!(controller.scroll_wheel(-1.0).unwrap(), 0.0);
    assert!(controller.scroll_wheel(f32::INFINITY).is_err());
    assert_eq!(controller.logical_offset(), 100.0);
}

#[test]
fn delegating_scroll_input_keeps_native_pointer_gestures_on_the_rail() {
    with_build_context(|ctx| {
        let mut rail = ScrollBarY::build(ctx).unwrap();
        let mut viewport = Rect::build(ctx).unwrap();
        let before = rail.get_base().get_interaction().get();
        let thumb = rail.thumb_target.get_base().get_interaction().get();
        let track = rail.rail_target.get_base().get_interaction().get();
        rail.delegate_scroll_input_to(viewport.as_mut(), ctx);
        let after = rail.get_base().get_interaction().get();
        let destination = viewport.get_base().get_interaction().get();
        for flag in [Interaction::SCROLLABLE, Interaction::SEMANTIC_SCROLLABLE] {
            assert!(before.contains(flag));
            assert!(!after.contains(flag));
            assert!(destination.contains(flag));
        }
        assert_eq!(rail.thumb_target.get_base().get_interaction().get(), thumb);
        assert_eq!(rail.rail_target.get_base().get_interaction().get(), track);
    });
}

#[test]
fn existing_ancestor_scroll_policy_can_own_wheel_without_installing_another_target() {
    with_build_context(|ctx| {
        let mut rail = ScrollBarX::build(ctx).unwrap();
        let thumb = rail.thumb_target.get_base().get_interaction().get();
        let (_, increment) = rail.endpoint_targets_mut();
        let button = increment.get_base().get_interaction().get();
        rail.pass_scroll_input_to_ancestor();
        let flags = rail.get_base().get_interaction().get();
        assert!(!flags.contains(Interaction::SCROLLABLE));
        assert!(!flags.contains(Interaction::SEMANTIC_SCROLLABLE));
        assert_eq!(rail.thumb_target.get_base().get_interaction().get(), thumb);
        assert_eq!(
            rail.increment_target.get_base().get_interaction().get(),
            button
        );
    });
}

#[test]
fn platform_chrome_uses_the_rounded_thumb_for_travel_and_custom_page_steps() {
    with_build_context(|ctx| {
        let mut rail = ScrollBarX::build(ctx).unwrap();
        rail.show_endpoints(true)
            .endpoint_extent(18.0)
            .round_thumb_length(true)
            .page_step(Some(157.0));
        rail.set_metrics((180.0, 15.0), (420.0, 15.0), None)
            .unwrap();
        let geometry = rail.state.geometry::<ScrollHorizontal>().unwrap().unwrap();
        assert_eq!(geometry.thumb_len, 62.0);
        assert_eq!(geometry.thumb_travel(), 82.0);
        rail.state.thumb_axis_range.set((18.0, 80.0));
        assert!(ScrollBarX::activate_background(&rail.state, 110.0).unwrap());
        assert_eq!(rail.controller().logical_offset(), 157.0);
        rail.set_offset(240.0).unwrap();
        let geometry = rail.state.geometry::<ScrollHorizontal>().unwrap().unwrap();
        assert_eq!(geometry.thumb_start + geometry.thumb_len, 162.0);
        rail.page_step(Some(f32::NAN));
        assert!(
            rail.set_metrics((180.0, 15.0), (680.0, 15.0), None)
                .is_err()
        );
        assert_eq!(rail.controller().content_extent(), 420.0);
    });
}

#[test]
fn controller_updates_shared_offset_and_clamps_to_content() {
    let redraw = Rc::new(Cell::new(false));
    let state = ScrollBarState::new(redraw.clone());
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    let controller: ScrollControllerY = ScrollController {
        state: state.clone(),
        phantom: PhantomData,
    };

    assert!(controller.set_offset(80.5).unwrap());
    assert!(redraw.replace(false));
    assert_eq!(controller.offset(), 80.0);
    assert_eq!(state.logical_offset.get_val(), 80.5);
    assert_eq!(controller.content_extent(), 500.0);
    assert_eq!(controller.viewport_extent(), 100.0);

    assert!(!controller.set_offset(80.5).unwrap());
    assert!(
        !redraw.get(),
        "an unchanged offset must not schedule a frame"
    );

    assert!(!controller.set_offset(80.75).unwrap());
    assert_eq!(state.logical_offset.get_val(), 80.75);
    assert!(
        !redraw.get(),
        "a logical change inside the same painted pixel must not schedule a frame"
    );

    assert!(controller.set_offset(900.0).unwrap());
    assert!(redraw.get());
    assert_eq!(controller.offset(), 400.0);

    redraw.set(false);
    assert!(controller.set_offset(f32::NAN).is_err());
    assert!(!redraw.get());
    assert_eq!(controller.offset(), 400.0);
}

#[test]
fn controller_scroll_by_uses_offset_direction_and_reports_boundary_consumption() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    let controller: ScrollControllerY = ScrollController {
        state,
        phantom: PhantomData,
    };

    assert_eq!(controller.scroll_by(30.0).unwrap(), 30.0);
    assert_eq!(controller.offset(), 30.0);
    assert_eq!(controller.scroll_by(-50.0).unwrap(), -30.0);
    assert_eq!(controller.offset(), 0.0);
    assert_eq!(controller.scroll_by(1_000.0).unwrap(), 400.0);
    assert_eq!(controller.offset(), 400.0);
    assert!(controller.scroll_by(f32::NAN).is_err());
}

#[test]
fn offset_watch_reports_the_same_pixel_aligned_position_as_rendering() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((500.0, 100.0));
    let controller: ScrollControllerX = ScrollController {
        state,
        phantom: PhantomData,
    };
    let observed = Rc::new(Cell::new(-1.0));
    let notifications = Rc::new(Cell::new(0));
    let watched = Rc::clone(&observed);
    let notification_count = Rc::clone(&notifications);
    let _watch = controller.watch_offset(move |offset| {
        watched.set(offset);
        notification_count.set(notification_count.get() + 1);
    });

    controller.set_offset(42.75).unwrap();

    assert_eq!(controller.offset(), 42.0);
    assert_eq!(observed.get(), 42.0);
    assert_eq!(notifications.get(), 1);

    controller.set_offset(42.9).unwrap();
    assert_eq!(notifications.get(), 1);
}

#[test]
fn clamping_notifies_offset_watchers_only_when_the_offset_changes() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    let notifications = Rc::new(Cell::new(0));
    let observed = Rc::clone(&notifications);
    let _watch = state
        .logical_offset
        .watch(move |_| observed.set(observed.get() + 1));

    state.clamp_offset::<ScrollVertical>();
    assert_eq!(notifications.get(), 0);

    state.logical_offset.set(600.0);
    notifications.set(0);
    state.clamp_offset::<ScrollVertical>();
    assert_eq!(state.logical_offset.get_val(), 400.0);
    assert_eq!(notifications.get(), 1);

    state.clamp_offset::<ScrollVertical>();
    assert_eq!(notifications.get(), 1);
}

#[test]
fn semantic_scroll_distance_is_not_scaled_by_wheel_sensitivity() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 1_000.0));
    state.sensitivity.set(Some(3.0));

    ScrollBar::<ScrollVertical>::apply_content_delta(&state, -200.0).unwrap();

    assert_eq!(state.logical_offset.get_val(), 200.0);
}

#[test]
fn content_delta_reports_only_effective_offset_changes() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));

    assert!(!ScrollBar::<ScrollVertical>::apply_content_delta(&state, 40.0).unwrap());
    assert!(ScrollBar::<ScrollVertical>::apply_content_delta(&state, -40.0).unwrap());
    assert_eq!(state.logical_offset.get_val(), 40.0);
    state.logical_offset.set(40.5);
    assert!(!ScrollBar::<ScrollVertical>::apply_content_delta(&state, 0.0).unwrap());
    assert_eq!(state.logical_offset.get_val(), 40.5);
    assert!(ScrollBar::<ScrollVertical>::apply_content_delta(&state, f64::NAN).is_err());
    assert_eq!(state.logical_offset.get_val(), 40.5);
}

// Regression: nested scrollers must receive only the portion that an inner scroll range could not
// consume. The previous boolean result discarded this boundary remainder, so Wheel always bubbled
// its full delta and moved both ancestors.
#[test]
fn content_delta_reports_the_unconsumed_portion_at_each_boundary() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));

    state.logical_offset.set(390.0);
    let trailing = ScrollBar::<ScrollVertical>::consume_content_delta(&state, -30.0).unwrap();
    assert_eq!(trailing.consumed, -10.0);
    assert_eq!(-30.0 - trailing.consumed, -20.0);
    assert_eq!(state.logical_offset.get_val(), 400.0);

    state.logical_offset.set(10.0);
    let leading = ScrollBar::<ScrollVertical>::consume_content_delta(&state, 30.0).unwrap();
    assert_eq!(leading.consumed, 10.0);
    assert_eq!(30.0 - leading.consumed, 20.0);
    assert_eq!(state.logical_offset.get_val(), 0.0);
}

// Regression: flooring every input update could move a fractional controller offset backwards
// when a small delta requested movement toward the trailing edge. Preserve logical precision and
// keep pixel alignment in visual_offset instead.
#[test]
fn fractional_content_delta_never_moves_opposite_to_the_request() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    state.logical_offset.set(40.5);

    let consumption = ScrollBar::<ScrollVertical>::consume_content_delta(&state, -0.2).unwrap();

    assert!(!consumption.visual_changed);
    assert!((consumption.consumed + 0.2).abs() < 0.0001);
    assert!((state.logical_offset.get_val() - 40.7).abs() < 0.0001);
}

// Regression: deriving the consumed delta by subtracting two large offsets can lose precision even
// when the request did not hit a boundary. A fully applied request must retain its exact input so
// semantic chaining cannot manufacture a remainder.
#[test]
fn unclamped_content_consumption_preserves_the_exact_request() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 2_000_100.0));
    state.logical_offset.set(1_000_000.0);

    let consumption = ScrollBar::<ScrollVertical>::consume_content_delta(&state, -0.1).unwrap();

    assert!(consumption.fully_consumed);
    assert_eq!(consumption.consumed, -0.1);
}

// Regression: multiplying a device delta by sensitivity and dividing the resulting content delta
// back can round down. A fully applied request consumes the original device value exactly, while a
// boundary-limited request still converts only its actual content movement.
#[test]
fn wheel_consumption_preserves_full_input_and_converts_boundary_part() {
    let device_delta = 10.016_048_f32;
    let sensitivity = 7.0;
    let content_delta = device_delta * sensitivity;
    let consumption = ScrollConsumption {
        visual_changed: true,
        consumed: f64::from(content_delta),
        fully_consumed: true,
    };

    assert!(content_delta / sensitivity < device_delta);
    assert_eq!(
        consumption.consumed_device_delta(device_delta, sensitivity),
        device_delta
    );

    let boundary_limited = ScrollConsumption {
        visual_changed: true,
        consumed: -10.0,
        fully_consumed: false,
    };
    assert_eq!(boundary_limited.consumed_device_delta(-3.0, 10.0), -1.0);
}

#[test]
fn thumb_geometry_never_escapes_a_viewport_smaller_than_its_minimum() {
    let geometry = calculate_geometry(8.0, 8.0, 80.0, 72.0, 20.0, 0.0, 0.0)
        .unwrap()
        .unwrap();
    assert_eq!((geometry.thumb_start, geometry.thumb_len), (0.0, 8.0));
    assert!(
        calculate_geometry(0.0, 8.0, 80.0, 0.0, 20.0, 0.0, 0.0)
            .unwrap()
            .is_none()
    );
    assert!(calculate_geometry(f32::NAN, 8.0, 80.0, 0.0, 20.0, 0.0, 0.0).is_err());
}

#[test]
fn explicit_rail_size_survives_later_viewport_updates() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((80.0, 80.0));
    state.content_size.set((80.0, 400.0));
    state.min_thumb.set(0.0);
    assert_eq!(
        state
            .geometry::<ScrollVertical>()
            .unwrap()
            .unwrap()
            .track_len,
        80.0
    );

    state.rail_size.set(Some((100.0, 100.0)));
    state.viewport_size.set((60.0, 60.0));
    let geometry = state.geometry::<ScrollVertical>().unwrap().unwrap();
    assert_eq!(geometry.track_len, 100.0);
    assert_eq!(geometry.thumb_len, 15.0);
}

#[test]
fn endpoint_activation_steps_in_both_directions_and_clamps() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    state.line_step.set(30.0);

    assert!(ScrollBar::<ScrollVertical>::activate_endpoint(&state, true).unwrap());
    assert_eq!(state.logical_offset.get_val(), 30.0);
    assert!(ScrollBar::<ScrollVertical>::activate_endpoint(&state, false).unwrap());
    assert_eq!(state.logical_offset.get_val(), 0.0);
    assert!(!ScrollBar::<ScrollVertical>::activate_endpoint(&state, false).unwrap());
}

#[test]
fn background_activation_pages_only_outside_the_thumb() {
    let state = ScrollBarState::new(Rc::new(Cell::new(false)));
    state.viewport_size.set((100.0, 100.0));
    state.content_size.set((100.0, 500.0));
    state.logical_offset.set(200.0);
    state.thumb_axis_range.set((40.0, 60.0));

    assert!(!ScrollBar::<ScrollVertical>::activate_background(&state, 50.0).unwrap());
    assert!(ScrollBar::<ScrollVertical>::activate_background(&state, 20.0).unwrap());
    assert_eq!(state.logical_offset.get_val(), 100.0);
    assert!(ScrollBar::<ScrollVertical>::activate_background(&state, 80.0).unwrap());
    assert_eq!(state.logical_offset.get_val(), 200.0);
}

#[test]
fn scrollbar_drag_keeps_the_press_origin_when_recognition_occurs_after_the_first_move() {
    use crate::interaction::component_event::{DragStarted, Dragging};
    fn check<D: ScrollAxis>(ctx: &mut BuildContext<'_>) {
        let mut bar = ScrollBar::<D>::build(ctx).unwrap();
        bar.show_endpoints(false);
        bar.set_metrics((240., 240.), (720., 720.), Some((240., 240.)))
            .unwrap();
        // Different first-move distances must not consume part of the same 160px gesture.
        // Exercise the real native drag algorithm, including both axes and range clamping.
        for first in [40., 45., 60., 80.] {
            bar.controller().set_offset(0.).unwrap();
            ScrollBar::<D>::handle_drag_started(
                &bar.state,
                &DragStarted {
                    id: bar.thumb_target.id(),
                    start_x: 40.,
                    start_y: 40.,
                    x: first,
                    y: first,
                    modifiers: crate::input::ModifiersState::empty(),
                },
            )
            .unwrap();
            for (cursor, expected) in [(120., 240.), (200., 480.), (300., 480.), (20., 0.)] {
                ScrollBar::<D>::handle_drag(
                    &bar.state,
                    &Dragging {
                        id: bar.thumb_target.id(),
                        x: cursor,
                        y: cursor,
                        dx: cursor - first,
                        dy: cursor - first,
                        total_dx: cursor - 40.,
                        total_dy: cursor - 40.,
                    },
                )
                .unwrap();
                assert_eq!(
                    bar.controller().logical_offset(),
                    expected,
                    "first={first}, cursor={cursor}"
                );
            }
        }
    }
    with_build_context(|ctx| {
        check::<ScrollHorizontal>(ctx);
        check::<ScrollVertical>(ctx);
    });
}
