//! Physical target capacity is independent of the logical viewport on every backend.
//! Reuse interactive resize ranges; release severely oversized allocations.
pub(crate) fn resized_capacity(
    current: (u32, u32),
    required: (u32, u32),
    limit: u32,
) -> Option<(u32, u32)> {
    if required.0 <= current.0 && required.1 <= current.1 {
        let disproportionate =
            required.0.saturating_mul(3) < current.0 || required.1.saturating_mul(3) < current.1;
        return disproportionate.then_some(required);
    }
    Some((
        grow_offscreen_dimension(current.0, required.0, limit),
        grow_offscreen_dimension(current.1, required.1, limit),
    ))
}

fn grow_offscreen_dimension(current: u32, required: u32, limit: u32) -> u32 {
    if required <= current {
        current
    } else {
        required.max(current.saturating_add(current / 2).min(limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offscreen_capacity_reuses_large_interactive_resize_range() {
        assert_eq!(resized_capacity((2160, 1536), (900, 650), 8192), None);
    }

    #[test]
    fn offscreen_capacity_grows_geometrically_and_releases_extreme_excess() {
        assert_eq!(
            resized_capacity((1440, 1024), (1500, 1100), 8192),
            Some((2160, 1536))
        );
        assert_eq!(
            resized_capacity((3840, 2160), (900, 650), 8192),
            Some((900, 650))
        );
    }

    #[test]
    fn capacity_growth_respects_device_limit_and_unchanged_axis() {
        assert_eq!(
            resized_capacity((8000, 200), (8100, 200), 8192),
            Some((8192, 200))
        );
        assert_eq!(resized_capacity((8192, 200), (8192, 200), 8192), None);
    }
}
