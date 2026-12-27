use super::{ScrollAxes, ScrollBarPlacement};

/// Convert Taffy's parent-relative content-box position into a node-local inset.
pub(super) fn content_box_inset(
    content_box_position: (f32, f32),
    node_location: (f32, f32),
) -> (f32, f32) {
    (
        content_box_position.0 - node_location.0,
        content_box_position.1 - node_location.1,
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ScrollMetrics {
    pub viewport: (f32, f32),
    pub content: (f32, f32),
    pub horizontal_active: bool,
    pub vertical_active: bool,
}

fn overflows(content: f32, viewport: f32) -> bool {
    // Layout units may be subpixel and subsequently transformed. Keep only relative rounding
    // tolerance; an absolute one-unit floor would hide real overflow at small scales.
    let content = f64::from(content);
    let viewport = f64::from(viewport);
    let tolerance = content.max(viewport) * f64::from(f32::EPSILON) * 2.0;
    content - viewport > tolerance
}

pub(super) fn measure_scroll(
    inner_size: (f32, f32),
    content_size: (f32, f32),
    gutter_size: (f32, f32),
    axes: ScrollAxes,
    placement: ScrollBarPlacement,
) -> anyhow::Result<ScrollMetrics> {
    let inner = crate::devtools::widgets::geometry::size(inner_size, "ScrollArea.inner")?;
    let content = crate::devtools::widgets::geometry::size(content_size, "ScrollArea.content")?;
    let gutter_size = crate::devtools::widgets::geometry::size(gutter_size, "ScrollArea.gutter")?;
    let gutter = if placement == ScrollBarPlacement::Gutter {
        gutter_size
    } else {
        (0.0, 0.0)
    };
    let viewport = ((inner.0 - gutter.0).max(0.0), (inner.1 - gutter.1).max(0.0));

    Ok(ScrollMetrics {
        viewport,
        content,
        horizontal_active: axes.horizontal() && overflows(content.0, viewport.0),
        vertical_active: axes.vertical() && overflows(content.1, viewport.1),
    })
}

pub(super) fn measure_rails(
    padding_box_size: (f32, f32),
    gutter_size: (f32, f32),
    placement: ScrollBarPlacement,
) -> anyhow::Result<((f32, f32), (f32, f32))> {
    let padding_box =
        crate::devtools::widgets::geometry::size(padding_box_size, "ScrollArea.padding_box")?;
    let gutter_size = crate::devtools::widgets::geometry::size(gutter_size, "ScrollArea.gutter")?;
    let gutter = if placement == ScrollBarPlacement::Gutter {
        gutter_size
    } else {
        (0.0, 0.0)
    };
    Ok((
        ((padding_box.0 - gutter.0).max(0.0), padding_box.1),
        (padding_box.0, (padding_box.1 - gutter.1).max(0.0)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_tolerance_scales_with_small_and_large_layout_units() {
        for extent in [100.0, 1.0e-20] {
            let metrics = measure_scroll(
                (extent, extent),
                (extent * 1.5, extent),
                (0.0, 0.0),
                ScrollAxes::Both,
                ScrollBarPlacement::Gutter,
            )
            .unwrap();
            assert!(metrics.horizontal_active);
            assert!(!metrics.vertical_active);
        }
    }

    #[test]
    fn gutter_metrics_keep_each_rail_out_of_the_cross_axis_corner() {
        let metrics = measure_scroll(
            (120.0, 80.0),
            (300.0, 240.0),
            (10.0, 10.0),
            ScrollAxes::Both,
            ScrollBarPlacement::Gutter,
        )
        .unwrap();

        assert_eq!(metrics.viewport, (110.0, 70.0));
        assert!(metrics.horizontal_active);
        assert!(metrics.vertical_active);

        let (horizontal, vertical) =
            measure_rails((140.0, 100.0), (10.0, 10.0), ScrollBarPlacement::Gutter).unwrap();
        assert_eq!(horizontal, (130.0, 100.0));
        assert_eq!(vertical, (140.0, 90.0));
    }

    #[test]
    fn overlay_scrollbars_do_not_reduce_the_content_viewport() {
        let metrics = measure_scroll(
            (120.0, 80.0),
            (121.0, 81.0),
            (10.0, 10.0),
            ScrollAxes::Both,
            ScrollBarPlacement::Overlay,
        )
        .unwrap();

        assert_eq!(metrics.viewport, (120.0, 80.0));
        assert!(metrics.horizontal_active);
        assert!(metrics.vertical_active);

        let (horizontal, vertical) =
            measure_rails((140.0, 100.0), (10.0, 10.0), ScrollBarPlacement::Overlay).unwrap();
        assert_eq!(horizontal, (140.0, 100.0));
        assert_eq!(vertical, (140.0, 100.0));
    }

    #[test]
    fn disabled_axis_never_becomes_active() {
        let metrics = measure_scroll(
            (100.0, 100.0),
            (500.0, 500.0),
            (0.0, 0.0),
            ScrollAxes::Vertical,
            ScrollBarPlacement::Gutter,
        )
        .unwrap();

        assert!(!metrics.horizontal_active);
        assert!(metrics.vertical_active);
    }

    #[test]
    fn invalid_extents_cannot_escape_into_scroll_geometry() {
        for invalid in [f32::NAN, f32::INFINITY, -1.0] {
            for placement in [ScrollBarPlacement::Gutter, ScrollBarPlacement::Overlay] {
                for bad in [(invalid, 100.0), (100.0, invalid)] {
                    assert!(
                        measure_scroll(
                            bad,
                            (400.0, 400.0),
                            (10.0, 10.0),
                            ScrollAxes::Both,
                            placement
                        )
                        .is_err()
                    );
                    assert!(
                        measure_scroll(
                            (100.0, 100.0),
                            bad,
                            (10.0, 10.0),
                            ScrollAxes::Both,
                            placement
                        )
                        .is_err()
                    );
                    assert!(
                        measure_scroll(
                            (100.0, 100.0),
                            (400.0, 400.0),
                            bad,
                            ScrollAxes::Both,
                            placement
                        )
                        .is_err()
                    );
                    assert!(measure_rails(bad, (10.0, 10.0), placement).is_err());
                    assert!(measure_rails((100.0, 100.0), bad, placement).is_err());
                }
            }
        }
    }

    #[test]
    fn gutter_policy_ignores_layout_rounding_noise_at_the_viewport_boundary() {
        let viewport = 874.0;
        let rounding_noise = viewport + viewport * f32::EPSILON;
        let metrics = measure_scroll(
            (229.0, viewport),
            (286.0, rounding_noise),
            (0.0, 0.0),
            ScrollAxes::Vertical,
            ScrollBarPlacement::Gutter,
        )
        .unwrap();

        // Regression: treating this one-ULP Taffy residue as real overflow alternated the gutter
        // between Hidden and Scroll forever because the reserved-gutter pass rounded back to 874.
        assert!(!metrics.vertical_active);
        assert!(
            measure_scroll(
                (229.0, viewport),
                (286.0, viewport + 0.01),
                (0.0, 0.0),
                ScrollAxes::Vertical,
                ScrollBarPlacement::Gutter,
            )
            .unwrap()
            .vertical_active,
            "the tolerance must not hide meaningful fractional overflow"
        );
    }

    // Regression: Taffy's content_box_x/y already include the node's parent-relative location.
    // Adding them directly to SceneInfo's global position doubled every non-zero parent offset.
    #[test]
    fn content_box_origin_removes_the_nodes_parent_relative_location() {
        assert_eq!(content_box_inset((32.0, 54.0), (20.0, 40.0)), (12.0, 14.0));
    }
}
