//! Coherent logical and physical window extents with a checked pixels-per-point scale.

/// An empty native client stays empty; only positive extents may enter GPU configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSizes {
    surface: tileink::CanvasSurface,
}

impl SurfaceSizes {
    pub fn from_physical(physical: (u32, u32), scale_factor: f32) -> anyhow::Result<Self> {
        Ok(Self {
            surface: tileink::CanvasSurface::from_physical(physical, scale_factor)?,
        })
    }

    pub fn from_native(physical: (f64, f64), scale_factor: f32) -> anyhow::Result<Self> {
        let extent = |value: f64| -> anyhow::Result<u32> {
            anyhow::ensure!(
                value.is_finite() && value >= 0.0,
                "native extent must be finite and nonnegative"
            );
            let value = value.round();
            anyhow::ensure!(
                value <= f64::from(u32::MAX),
                "native extent exceeds u32 coordinates"
            );
            Ok(value as u32)
        };
        Self::from_physical((extent(physical.0)?, extent(physical.1)?), scale_factor)
    }

    pub fn logical(self) -> (f32, f32) {
        let (width, height) = self.surface.logical_size();
        (width as f32, height as f32)
    }
    pub(crate) const fn canvas_surface(self) -> tileink::CanvasSurface {
        self.surface
    }
    pub const fn physical(self) -> (u32, u32) {
        self.surface.physical_size()
    }
    pub const fn scale_factor(self) -> f32 {
        self.surface.scale_factor()
    }
    pub const fn is_empty(self) -> bool {
        self.surface.is_empty()
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn checked_scale(scale: f32) -> anyhow::Result<f32> {
    anyhow::ensure!(
        scale.is_finite() && scale > 0.0,
        "native pixels per point must be finite and positive"
    );
    Ok(scale)
}

/// The native-window boundary has already checked the scale used by input dispatch.
pub(crate) fn physical_to_logical_coord(physical: f32, scale_factor: f32) -> f32 {
    physical / scale_factor
}

/// Checked conversion for authored logical extents, with no saturation or invented minimum.
pub(crate) fn physical_extent(logical: (u32, u32), scale: f32) -> Option<(u32, u32)> {
    if logical.0 == 0 || logical.1 == 0 || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let convert = |value: u32| {
        let value = (f64::from(value) * f64::from(scale)).round();
        (value >= 1.0 && value <= f64::from(u32::MAX)).then_some(value as u32)
    };
    Some((convert(logical.0)?, convert(logical.1)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A positive backing client remains renderable below one logical unit. Integer viewport
    // rounding loses its size or incorrectly classifies the native surface as empty.
    #[test]
    fn positive_native_clients_preserve_fractional_logical_extents() {
        for (physical, scale, logical) in [((1, 1), 4.0, (0.25, 0.25)), ((13, 7), 2.0, (6.5, 3.5))]
        {
            let sizes = SurfaceSizes::from_physical(physical, scale).unwrap();
            assert!(!sizes.is_empty());
            let actual = sizes.logical();
            assert_eq!((f64::from(actual.0), f64::from(actual.1)), logical);
        }
    }

    #[test]
    fn valid_surface_sizes_preserve_scale_and_backing_extent() {
        for (logical, scale, physical) in [
            ((800, 600), 1.0, (800, 600)),
            ((735, 709), 2.0, (1470, 1418)),
            ((800, 600), 1.25, (1000, 750)),
            ((800, 600), 1.5, (1200, 900)),
        ] {
            assert_eq!(physical_extent(logical, scale), Some(physical));
            let sizes = SurfaceSizes::from_physical(physical, scale).unwrap();
            assert_eq!(sizes.logical(), (logical.0 as f32, logical.1 as f32));
            assert_eq!(sizes.physical(), physical);
            assert_eq!(sizes.scale_factor(), scale);
            assert!(!sizes.is_empty());
        }
        assert_eq!(physical_to_logical_coord(200.0, 2.0), 100.0);
    }

    #[test]
    fn invalid_scale_and_unrepresentable_native_extents_are_errors() {
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(SurfaceSizes::from_physical((100, 100), scale).is_err());
            assert!(SurfaceSizes::from_native((100.0, 100.0), scale).is_err());
        }
        assert!(SurfaceSizes::from_physical((u32::MAX, 1), f32::MIN_POSITIVE).is_err());
        for extent in [f64::NAN, f64::INFINITY, -1.0, f64::from(u32::MAX) + 1.0] {
            assert!(SurfaceSizes::from_native((extent, 100.0), 1.0).is_err());
        }
    }

    #[test]
    fn an_empty_native_surface_never_becomes_a_one_pixel_surface() {
        for physical in [(0, 0), (0, 100), (100, 0)] {
            let sizes = SurfaceSizes::from_physical(physical, 2.0).unwrap();
            assert_eq!(sizes.physical(), physical);
            assert!(sizes.is_empty());
        }
    }

    #[test]
    fn authored_extents_reject_empty_and_overflow_without_saturation() {
        assert_eq!(physical_extent((17, 3), 1.5), Some((26, 5)));
        for (size, scale) in [
            ((0, 1), 2.0),
            ((u32::MAX, 1), 2.0),
            ((1, 1), f32::NAN),
            ((1, 1), 0.0),
        ] {
            assert_eq!(physical_extent(size, scale), None);
        }
    }
}
