//! Shared native-window configuration and resize outcomes.

pub(crate) struct PlatformWindowOptions<'a> {
    pub title: &'a str,
    pub inner_size: Option<(u32, u32)>,
    pub minimum_inner_size: (u32, u32),
    pub position: Option<(i32, i32)>,
    pub resizable: bool,
    pub transparent: bool,
    pub custom_title_bar: bool,
    pub always_on_top: bool,
}

impl PlatformWindowOptions<'_> {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(size) = self.inner_size {
            validate_requested_size(size)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeResize {
    Applied((u32, u32)),
    /// A queued owner-thread sizing transaction; its tagged outcome and presentation complete it.
    #[cfg(target_os = "windows")]
    Pending(super::native_resize::NativeResizeId),
}

pub(crate) fn validate_requested_size(size: (u32, u32)) -> anyhow::Result<()> {
    anyhow::ensure!(
        size.0 > 0 && size.1 > 0,
        "requested native client size must be positive"
    );
    Ok(())
}

pub(crate) fn checked_position(
    x: f64,
    y: f64,
) -> anyhow::Result<crate::platform::PhysicalPosition<i32>> {
    let coordinate = |value: f64| -> anyhow::Result<i32> {
        let value = value.round();
        anyhow::ensure!(
            value.is_finite() && value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX),
            "native window position exceeds finite i32 coordinates"
        );
        Ok(value as i32)
    };
    Ok(crate::platform::PhysicalPosition::new(
        coordinate(x)?,
        coordinate(y)?,
    ))
}

pub(crate) fn validate_caret_area(
    position: crate::platform::PhysicalPosition<f64>,
    size: crate::platform::PhysicalSize<f64>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        [
            position.x,
            position.y,
            size.width,
            size.height,
            position.x + size.width,
            position.y + size.height
        ]
        .into_iter()
        .all(f64::is_finite)
            && size.width >= 0.0
            && size.height >= 0.0,
        "native IME caret geometry must be finite with nonnegative dimensions"
    );
    Ok(())
}

/// Native display timing must be real and representable before it enters the scheduler.
pub(crate) fn frame_interval_for_rate(hz: f64) -> anyhow::Result<std::time::Duration> {
    anyhow::ensure!(
        hz.is_finite() && hz > 0.0,
        "native display refresh rate is unavailable or invalid"
    );
    let interval = std::time::Duration::try_from_secs_f64(1.0 / hz)?;
    anyhow::ensure!(
        !interval.is_zero(),
        "native display refresh interval is below clock resolution"
    );
    Ok(interval)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_initial_size_is_distinct_from_an_explicit_zero_extent() {
        let mut options = PlatformWindowOptions {
            title: "size contract",
            inner_size: None,
            minimum_inner_size: (0, 0),
            position: None,
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        };
        options.validate().unwrap();
        for size in [(0, 0), (0, 100), (100, 0)] {
            options.inner_size = Some(size);
            assert!(options.validate().is_err());
        }
        options.inner_size = Some((1, 1));
        options.validate().unwrap();
    }

    #[test]
    fn unknown_or_unrepresentable_display_timing_is_not_replaced_with_sixty_hertz() {
        for rate in [
            0.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::MIN_POSITIVE,
            f64::MAX,
        ] {
            assert!(frame_interval_for_rate(rate).is_err());
        }
        for rate in [1.0, 59.94, 60.0, 144.0, 240.0] {
            let interval = frame_interval_for_rate(rate).unwrap();
            assert!((interval.as_secs_f64() - 1.0 / rate).abs() <= 0.5e-9);
        }
    }

    #[test]
    fn native_positions_reject_invalid_values_without_saturating() {
        for coordinate in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from(i32::MAX) + 1.0,
            f64::from(i32::MIN) - 1.0,
        ] {
            assert!(checked_position(coordinate, 0.0).is_err());
            assert!(checked_position(0.0, coordinate).is_err());
        }
        assert_eq!(
            checked_position(-1024.0, 80.0).unwrap(),
            crate::platform::PhysicalPosition::new(-1024, 80)
        );
    }
}
