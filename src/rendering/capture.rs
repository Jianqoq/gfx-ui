/// Logical extent and device scale used by an offscreen widget capture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureSize {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
}

impl CaptureSize {
    pub fn new(width: u32, height: u32, scale_factor: f32) -> anyhow::Result<Self> {
        anyhow::ensure!(width > 0 && height > 0, "capture size must be non-zero");
        anyhow::ensure!(
            scale_factor.is_finite() && scale_factor > 0.0,
            "capture scale factor must be finite and positive"
        );
        Ok(Self {
            width,
            height,
            scale_factor,
        })
    }

    pub(crate) fn physical(self) -> anyhow::Result<(u32, u32)> {
        fn dimension(logical: u32, scale_factor: f32) -> anyhow::Result<u32> {
            let physical = (logical as f64 * scale_factor as f64).ceil();
            anyhow::ensure!(
                physical.is_finite() && physical > 0.0 && physical <= u32::MAX as f64,
                "capture physical size is out of range"
            );
            Ok(physical as u32)
        }
        Ok((
            dimension(self.width, self.scale_factor)?,
            dimension(self.height, self.scale_factor)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::CaptureSize;

    #[test]
    fn physical_capture_extent_rounds_outward() {
        assert_eq!(
            CaptureSize::new(901, 641, 1.25)
                .unwrap()
                .physical()
                .unwrap(),
            (1127, 802)
        );
    }

    #[test]
    fn capture_size_rejects_invalid_extents_and_scale() {
        assert!(CaptureSize::new(0, 10, 1.0).is_err());
        assert!(CaptureSize::new(10, 10, 0.0).is_err());
        assert!(CaptureSize::new(10, 10, -1.0).is_err());
        assert!(CaptureSize::new(10, 10, f32::NAN).is_err());
        assert!(CaptureSize::new(10, 10, f32::INFINITY).is_err());
        assert!(
            CaptureSize::new(u32::MAX, 1, 2.0)
                .unwrap()
                .physical()
                .is_err()
        );
    }
}
