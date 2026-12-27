use super::*;
use gfx_ui::{hit_test::result::BoxHitTestResult, testing::with_build_context};

#[test]
fn panel_positioning_observes_both_panel_and_content_layout() {
    with_build_context(|ctx| {
        let trigger = Rect::build(ctx).unwrap();
        let mut panel = Rect::build(ctx).unwrap();
        let mut list = Rect::build(ctx).unwrap();
        let (panel_id, list_id) = (panel.id(), list.id());
        let state = DropdownPanelState::new(StateCell::new(0.0), StateCell::new(0.0));
        wire_open_transition(
            panel.as_mut(),
            list.as_mut(),
            ctx,
            state,
            DropdownPanelOpenEvent {
                anchor: DropdownPanelAnchor {
                    trigger: trigger.id(),
                    panel: panel_id,
                    pads: (0.0, 0.0, 0.0, 0.0),
                    show_below: true,
                    point: Rc::new(Cell::new(None)),
                },
                list_id,
                transition: MotionPolicy::Instant,
                show: StateCell::new(false),
                scroll_bar_motion: None,
            },
        )
        .unwrap();
        assert_eq!(
            gfx_ui::testing::lifecycle_handler_counts(ctx, panel.id()).layout,
            1
        );
        assert_eq!(
            gfx_ui::testing::lifecycle_handler_counts(ctx, list.id()).layout,
            1
        );
    });
}

#[test]
fn panel_position_is_window_clamped_but_stored_relative_to_trigger() {
    assert_eq!(
        panel_translation(
            (250.0, 40.0),
            (250.0, 40.0),
            (40.0, 30.0),
            (100.0, 80.0),
            (300.0, 200.0),
            (8.0, 10.0, 12.0, 14.0),
            true,
        )
        .unwrap()
        .translation,
        (-64.0, 38.0)
    );
}

#[test]
fn panel_translation_cancels_its_absolute_layout_offset() {
    let trigger_pos = (250.0, 40.0);
    // An absolute child inset from a bordered trigger starts at the trigger's padding edge,
    // not at its global origin. The transform must still land on the window-clamped target.
    let panel_layout_origin = (251.0, 41.0);
    let translation = panel_translation(
        trigger_pos,
        panel_layout_origin,
        (40.0, 30.0),
        (100.0, 80.0),
        (300.0, 200.0),
        (8.0, 10.0, 12.0, 14.0),
        true,
    )
    .unwrap()
    .translation;

    assert_eq!(
        (
            panel_layout_origin.0 + translation.0,
            panel_layout_origin.1 + translation.1,
        ),
        (186.0, 78.0)
    );
}

#[test]
fn anchor_translation_requires_live_geometry_even_for_point_menus() {
    let anchor = DropdownPanelAnchor {
        trigger: ElementId::new(1),
        panel: ElementId::new(2),
        pads: (8.0, 8.0, 8.0, 8.0),
        show_below: true,
        point: Rc::new(Cell::new(None)),
    };
    let translate = |origin| {
        anchor.translation(
            origin,
            (1.5, -0.25),
            (30.0, 15.5),
            (80.0, 40.0),
            (300.0, 200.0),
        )
    };
    assert!(translate(None).is_err());
    // Subtract the exact fractional base origin; rounding would shift the painted panel.
    assert_eq!(
        translate(Some((10.25, 20.5))).unwrap().translation,
        (-1.5, 23.75)
    );
    anchor.point.set(Some((90.25, 80.5)));
    assert!(translate(None).is_err());
    assert_eq!(
        translate(Some((10.25, 20.5))).unwrap().translation,
        (78.5, 60.25)
    );
}

#[test]
fn point_anchor_opens_at_the_pointer_and_clamps_both_window_edges() {
    assert_eq!(
        panel_translation_at_point(
            (80.0, 60.0),
            (10.0, 10.0),
            (100.0, 80.0),
            (300.0, 200.0),
            (8.0, 8.0, 8.0, 8.0),
        )
        .unwrap()
        .translation,
        (70.0, 50.0)
    );
    assert_eq!(
        panel_translation_at_point(
            (290.0, 190.0),
            (40.0, 40.0),
            (100.0, 80.0),
            (300.0, 200.0),
            (8.0, 10.0, 12.0, 14.0),
        )
        .unwrap()
        .translation,
        (146.0, 70.0)
    );
}

#[test]
fn narrower_viewport_reclamps_an_unchanged_trigger() {
    let trigger_pos = (250.0, 40.0);
    let trigger_size = (40.0, 30.0);
    let panel_size = (100.0, 80.0);
    let pads = (8.0, 10.0, 12.0, 14.0);

    let wide = panel_translation(
        trigger_pos,
        (f64::from(trigger_pos.0), f64::from(trigger_pos.1)),
        trigger_size,
        panel_size,
        (500.0, 200.0),
        pads,
        true,
    )
    .unwrap()
    .translation;
    let narrow = panel_translation(
        trigger_pos,
        (f64::from(trigger_pos.0), f64::from(trigger_pos.1)),
        trigger_size,
        panel_size,
        (300.0, 200.0),
        pads,
        true,
    )
    .unwrap()
    .translation;

    assert_eq!(wide.0, 0.0);
    assert_eq!(narrow.0, -64.0);
    assert_eq!(narrow.1, wide.1);
}

#[test]
fn preferred_below_panel_flips_above_when_the_bottom_edge_is_constrained() {
    let position = panel_translation(
        (100.0, 170.0),
        (100.0, 170.0),
        (40.0, 20.0),
        (120.0, 80.0),
        (300.0, 220.0),
        (8.0, 8.0, 8.0, 8.0),
        true,
    )
    .unwrap();

    assert_eq!(position.translation, (0.0, -88.0));
    assert_eq!(position.placement, PopoverPlacement::TopStart);
}

#[test]
fn flipped_panel_uses_the_gap_for_its_resolved_side() {
    let translation = panel_translation(
        (100.0, 170.0),
        (100.0, 170.0),
        (40.0, 20.0),
        (120.0, 80.0),
        (300.0, 220.0),
        (4.0, 12.0, 8.0, 8.0),
        true,
    )
    .unwrap()
    .translation;

    assert_eq!(translation, (0.0, -92.0));
}

#[test]
fn open_panel_option_hit_does_not_reenter_trigger_hover_domain() {
    with_build_context(|ctx| {
        let mut trigger = Rect::build(ctx).unwrap();
        let mut panel = Rect::build(ctx).unwrap();
        let mut option = Rect::build(ctx).unwrap();
        trigger.get_base_mut().set_size(100.0, 32.0);
        panel.get_base_mut().set_size(100.0, 64.0);
        option.get_base_mut().set_size(100.0, 64.0);
        let trigger_id = trigger.id();
        let panel_id = panel.id();
        let option_id = option.id();

        let mut outside = BoxHitTestResult::new();
        assert!(
            !hit_test_panel_portals(
                trigger_id,
                trigger.as_ref(),
                panel.as_ref(),
                option.as_ref(),
                &mut outside,
                (120.0, 120.0),
            )
            .unwrap()
        );
        assert!(
            outside
                .entries()
                .iter()
                .all(|entry| entry.target != trigger_id),
            "leaving the dropdown trigger must retire its hover target"
        );

        let mut over_option = BoxHitTestResult::new();
        assert!(
            hit_test_panel_portals(
                trigger_id,
                trigger.as_ref(),
                panel.as_ref(),
                option.as_ref(),
                &mut over_option,
                (50.0, 50.0),
            )
            .unwrap()
        );
        assert!(
            over_option
                .entries()
                .iter()
                .all(|entry| entry.target != trigger_id),
            "hovering an open dropdown option must not hover the trigger"
        );
        assert!(
            over_option
                .entries()
                .iter()
                .any(|entry| entry.target == option_id),
            "the open dropdown option must remain the pointer target"
        );
        assert!(
            over_option
                .entries()
                .iter()
                .any(|entry| entry.target == panel_id),
            "the open dropdown panel must remain in the hit path"
        );
    });
}
