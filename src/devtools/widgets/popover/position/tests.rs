use super::*;

fn style(placement: PopoverPlacement) -> PopoverStyleArgs {
    PopoverStyleArgs {
        placement,
        gap: 4.0,
        viewport_padding: PopoverPadding::all(8.0),
    }
}

#[test]
fn bottom_placement_flips_above_when_only_the_opposite_side_fits() {
    let resolved = resolve_position(
        (100.0, 170.0),
        (40.0, 20.0),
        (120.0, 80.0),
        (300.0, 220.0),
        style(PopoverPlacement::BottomStart),
    )
    .unwrap();
    assert_eq!(resolved.placement, PopoverPlacement::TopStart);
    assert_eq!(resolved.origin, (100.0, 86.0));
}

#[test]
fn cross_axis_is_shifted_inside_the_viewport() {
    let resolved = resolve_position(
        (310.0, 40.0),
        (20.0, 20.0),
        (100.0, 60.0),
        (320.0, 200.0),
        style(PopoverPlacement::BottomEnd),
    )
    .unwrap();
    assert_eq!(resolved.placement, PopoverPlacement::BottomEnd);
    assert_eq!(resolved.origin, (212.0, 64.0));
}

#[test]
fn all_twelve_placements_keep_their_declared_edge_and_alignment() {
    use PopoverPlacement::*;
    for (placement, origin) in [
        (BottomStart, (100.0, 104.0)),
        (Bottom, (90.0, 104.0)),
        (BottomEnd, (80.0, 104.0)),
        (TopStart, (100.0, 46.0)),
        (Top, (90.0, 46.0)),
        (TopEnd, (80.0, 46.0)),
        (RightStart, (144.0, 80.0)),
        (Right, (144.0, 75.0)),
        (RightEnd, (144.0, 70.0)),
        (LeftStart, (36.0, 80.0)),
        (Left, (36.0, 75.0)),
        (LeftEnd, (36.0, 70.0)),
    ] {
        let resolved = resolve_position(
            (100.0, 80.0),
            (40.0, 20.0),
            (60.0, 30.0),
            (300.0, 200.0),
            style(placement),
        )
        .unwrap();
        assert_eq!(resolved, ResolvedPosition { placement, origin });
    }
}

#[test]
fn invalid_geometry_and_configuration_are_errors_rather_than_leading_coordinates() {
    let valid_style = style(PopoverPlacement::BottomStart);
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            resolve_position(
                (invalid, 10.0),
                (20.0, 20.0),
                (50.0, 40.0),
                (300.0, 200.0),
                valid_style
            )
            .is_err()
        );
        assert!(
            resolve_position(
                (10.0, invalid),
                (20.0, 20.0),
                (50.0, 40.0),
                (300.0, 200.0),
                valid_style
            )
            .is_err()
        );
    }
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        for size in [(invalid, 20.0), (20.0, invalid)] {
            assert!(
                resolve_position(
                    (10.0, 10.0),
                    size,
                    (50.0, 40.0),
                    (300.0, 200.0),
                    valid_style
                )
                .is_err()
            );
            assert!(
                resolve_position(
                    (10.0, 10.0),
                    (20.0, 20.0),
                    size,
                    (300.0, 200.0),
                    valid_style
                )
                .is_err()
            );
            assert!(
                resolve_position((10.0, 10.0), (20.0, 20.0), (50.0, 40.0), size, valid_style)
                    .is_err()
            );
        }
        for args in [
            PopoverStyleArgs {
                gap: invalid,
                ..valid_style
            },
            PopoverStyleArgs {
                viewport_padding: PopoverPadding {
                    top: invalid,
                    ..valid_style.viewport_padding
                },
                ..valid_style
            },
            PopoverStyleArgs {
                viewport_padding: PopoverPadding {
                    right: invalid,
                    ..valid_style.viewport_padding
                },
                ..valid_style
            },
            PopoverStyleArgs {
                viewport_padding: PopoverPadding {
                    bottom: invalid,
                    ..valid_style.viewport_padding
                },
                ..valid_style
            },
            PopoverStyleArgs {
                viewport_padding: PopoverPadding {
                    left: invalid,
                    ..valid_style.viewport_padding
                },
                ..valid_style
            },
        ] {
            assert!(
                resolve_position(
                    (10.0, 10.0),
                    (20.0, 20.0),
                    (50.0, 40.0),
                    (300.0, 200.0),
                    args
                )
                .is_err()
            );
        }
        assert!(
            resolve_position_with_opposite_gap(
                (10.0, 10.0),
                (20.0, 20.0),
                (50.0, 40.0),
                (300.0, 200.0),
                valid_style,
                invalid
            )
            .is_err()
        );
    }
}

#[test]
fn finite_overflowing_intermediate_edges_still_clamp_to_the_correct_side() {
    let half = f32::MAX * 0.5;
    let resolved = resolve_position(
        (f32::MAX, f32::MAX),
        (f32::MAX, f32::MAX),
        (half, half),
        (f32::MAX, f32::MAX),
        PopoverStyleArgs {
            placement: PopoverPlacement::BottomStart,
            gap: f32::MAX,
            viewport_padding: PopoverPadding::all(0.0),
        },
    )
    .unwrap();
    assert_eq!(resolved.origin, (half, half));
}

#[test]
fn finite_oversized_and_collapsed_boxes_keep_explicit_leading_edge_policy() {
    let resolved = resolve_position(
        (10.0, 10.0),
        (0.0, 0.0),
        (500.0, 400.0),
        (300.0, 200.0),
        style(PopoverPlacement::BottomStart),
    )
    .unwrap();
    assert_eq!(resolved.origin, (8.0, 8.0));
    let collapsed = resolve_position(
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        (0.0, 0.0),
        style(PopoverPlacement::BottomStart),
    )
    .unwrap();
    assert_eq!(collapsed.origin, (8.0, 8.0));
}
