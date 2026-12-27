#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ScrollBarGeometry {
    pub track_start: f32,
    pub track_len: f32,
    pub thumb_start: f32,
    pub thumb_len: f32,
    pub endpoint_extent: f32,
}

impl ScrollBarGeometry {
    pub fn thumb_travel(self) -> f32 {
        self.track_len - self.thumb_len
    }

    pub fn with_rounded_thumb(mut self, offset: f32, range: f32) -> Self {
        self.thumb_len = self
            .thumb_len
            .round()
            .clamp(self.track_len.min(1.0), self.track_len);
        self.thumb_start =
            self.track_start + offset.clamp(0.0, range) / range * self.thumb_travel();
        self
    }
}

pub(super) fn calculate(
    viewport: f32,
    rail: f32,
    content: f32,
    offset: f32,
    min_thumb: f32,
    requested_endpoint_extent: f32,
    requested_endpoint_gap: f32,
) -> anyhow::Result<Option<ScrollBarGeometry>> {
    use crate::elements::geometry::{finite, non_negative};
    for (value, property) in [
        (viewport, "ScrollBar.viewport"),
        (rail, "ScrollBar.rail"),
        (content, "ScrollBar.content"),
        (min_thumb, "ScrollBar.min_thumb"),
        (requested_endpoint_extent, "ScrollBar.endpoint_extent"),
        (requested_endpoint_gap, "ScrollBar.endpoint_gap"),
    ] {
        non_negative(value, property)?;
    }
    finite(offset, "ScrollBar.offset")?;
    if viewport == 0.0 || rail == 0.0 || content <= viewport {
        return Ok(None);
    }
    // Ratios and reservation arithmetic use f64: finite f32 extents must not overflow a
    // multiplication and silently expand the thumb to the whole rail.
    let [
        viewport,
        rail,
        content,
        offset,
        min_thumb,
        requested_endpoint_extent,
        requested_endpoint_gap,
    ] = [
        viewport,
        rail,
        content,
        offset,
        min_thumb,
        requested_endpoint_extent,
        requested_endpoint_gap,
    ]
    .map(f64::from);
    // Oversized endpoint metrics must not turn real overflow into an inactive scrollbar. Reserve
    // at most half of the space left after a one-pixel (or full subpixel) thumb rail.
    let minimum_track = rail.min(1.0);
    let maximum_side_reserve = (rail - minimum_track) * 0.5;
    let endpoint_extent = requested_endpoint_extent.min(maximum_side_reserve);
    let endpoint_gap = requested_endpoint_gap.min(maximum_side_reserve - endpoint_extent);
    let track_start = endpoint_extent + endpoint_gap;
    // Preserve the requested minimum rail even when a huge extent cannot represent its
    // one-pixel subtraction. This is the endpoint sizing constraint, not invalid-input repair.
    let track_len = (rail - 2.0 * track_start).max(minimum_track);
    let thumb_len = (track_len * viewport / content)
        .max(min_thumb)
        .min(track_len);
    let thumb_travel = track_len - thumb_len;
    let thumb_start =
        track_start + offset.clamp(0.0, content - viewport) / (content - viewport) * thumb_travel;
    Ok(Some(ScrollBarGeometry {
        track_start: track_start as f32,
        track_len: track_len as f32,
        thumb_start: thumb_start as f32,
        thumb_len: thumb_len as f32,
        endpoint_extent: endpoint_extent as f32,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_reserve_both_ends_of_thumb_travel() {
        let start = calculate(100.0, 100.0, 400.0, 0.0, 0.0, 10.0, 0.0)
            .unwrap()
            .unwrap();
        let end = calculate(100.0, 100.0, 400.0, 300.0, 0.0, 10.0, 0.0)
            .unwrap()
            .unwrap();

        assert_eq!(start.track_start, 10.0);
        assert_eq!(start.track_len, 80.0);
        assert_eq!(start.thumb_len, 20.0);
        assert_eq!(start.thumb_start, 10.0);
        assert_eq!(end.thumb_start, 70.0);
        assert_eq!(end.thumb_start + end.thumb_len, 90.0);
    }

    #[test]
    fn hidden_endpoints_preserve_the_full_thumb_travel() {
        let geometry = calculate(100.0, 100.0, 400.0, 150.0, 20.0, 0.0, 0.0)
            .unwrap()
            .unwrap();

        assert_eq!(geometry.track_start, 0.0);
        assert_eq!(geometry.track_len, 100.0);
        assert_eq!(geometry.thumb_len, 25.0);
        assert_eq!(geometry.thumb_start, 37.5);
    }

    #[test]
    fn oversized_endpoints_shrink_instead_of_hiding_an_overflowing_scrollbar() {
        let geometry = calculate(8.0, 8.0, 80.0, 0.0, 20.0, 20.0, 4.0)
            .unwrap()
            .unwrap();
        assert_eq!(geometry.track_len, 1.0);
        assert_eq!(geometry.thumb_len, 1.0);
        assert!(geometry.endpoint_extent < 4.0);

        let geometry = calculate(8.0, 8.0, 80.0, 72.0, 20.0, 0.0, 0.0)
            .unwrap()
            .unwrap();
        assert_eq!(geometry.thumb_start, 0.0);
        assert_eq!(geometry.thumb_len, 8.0);
    }

    #[test]
    fn endpoint_gap_separates_buttons_from_the_thumb_at_both_extremes() {
        let start = calculate(100.0, 100.0, 400.0, 0.0, 0.0, 10.0, 4.0)
            .unwrap()
            .unwrap();
        let end = calculate(100.0, 100.0, 400.0, 300.0, 0.0, 10.0, 4.0)
            .unwrap()
            .unwrap();

        assert_eq!(start.track_start, 14.0);
        assert_eq!(start.thumb_start, 14.0);
        assert_eq!(end.thumb_start + end.thumb_len, 86.0);
    }

    // Regression: a padded scroll area has a content viewport smaller than its rail. Thumb
    // travel follows the painted rail, while its ratio and terminal offset remain viewport-based.
    #[test]
    fn rail_extent_is_independent_from_scroll_viewport_extent() {
        let start = calculate(80.0, 100.0, 400.0, 0.0, 0.0, 0.0, 0.0)
            .unwrap()
            .unwrap();
        let end = calculate(80.0, 100.0, 400.0, 320.0, 0.0, 0.0, 0.0)
            .unwrap()
            .unwrap();

        assert_eq!(start.track_len, 100.0);
        assert_eq!(start.thumb_len, 20.0);
        assert_eq!(end.thumb_start, 80.0);
    }
}
