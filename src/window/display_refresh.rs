//! Display-mode queries are independent of the window's client extent.
use super::native_window::frame_interval_for_rate;

#[derive(Default)]
pub(super) struct RefreshRateCache {
    current: Option<(isize, u64, f64)>,
}

impl RefreshRateCache {
    pub fn get_or_query(
        &mut self,
        monitor: isize,
        generation: u64,
        query: impl FnOnce(isize) -> anyhow::Result<f64>,
    ) -> anyhow::Result<f64> {
        if let Some((cached_monitor, cached_generation, hz)) = self.current
            && monitor == cached_monitor
            && generation == cached_generation
        {
            return Ok(hz);
        }
        self.current = None;
        anyhow::ensure!(monitor != 0, "native window has no display monitor");
        let hz = query(monitor)?;
        frame_interval_for_rate(hz)?;
        self.current = Some((monitor, generation, hz));
        Ok(hz)
    }
}

pub(super) fn query_monitor_refresh_rate(monitor: isize) -> anyhow::Result<f64> {
    use windows::{
        Win32::Graphics::Gdi::{
            DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, HMONITOR,
            MONITORINFO, MONITORINFOEXW,
        },
        core::PCWSTR,
    };
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(HMONITOR(monitor as *mut _), &mut info.monitorInfo) }.as_bool() {
        return Err(anyhow::Error::new(windows::core::Error::from_thread())
            .context("GetMonitorInfoW failed for window display"));
    }
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // A null device name would query the primary display, not this HWND's actual monitor.
    if !unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
    }
    .as_bool()
    {
        return Err(anyhow::Error::new(windows::core::Error::from_thread())
            .context("EnumDisplaySettingsW failed for window display"));
    }
    // Win32 values 0/1 mean a hardware-default mode, not a measured refresh frequency.
    anyhow::ensure!(
        mode.dmDisplayFrequency > 1,
        "native display mode has no explicit refresh frequency"
    );
    Ok(f64::from(mode.dmDisplayFrequency))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_on_one_monitor_does_not_requery_its_display_mode() {
        let mut cache = RefreshRateCache::default();
        let mut queries = Vec::new();
        for _ in 0..100 {
            assert_eq!(
                cache
                    .get_or_query(7, 0, |monitor| {
                        queries.push(monitor);
                        Ok(144.0)
                    })
                    .unwrap(),
                144.0
            );
        }
        assert_eq!(queries, [7]);
    }

    #[test]
    fn crossing_monitors_and_display_changes_refresh_the_cached_mode() {
        let mut cache = RefreshRateCache::default();
        assert_eq!(cache.get_or_query(7, 0, |_| Ok(144.0)).unwrap(), 144.0);
        assert_eq!(
            cache
                .get_or_query(9, 0, |monitor| {
                    assert_eq!(monitor, 9);
                    Ok(60.0)
                })
                .unwrap(),
            60.0
        );
        assert_eq!(cache.get_or_query(9, 1, |_| Ok(120.0)).unwrap(), 120.0);
        assert_eq!(cache.get_or_query(7, 0, |_| Ok(165.0)).unwrap(), 165.0);
    }

    #[test]
    fn missing_monitors_and_invalid_queries_report_failure_then_allow_recovery() {
        let mut cache = RefreshRateCache::default();
        assert!(
            cache
                .get_or_query(0, 0, |_| panic!("no monitor must not query a device"))
                .is_err()
        );
        for invalid in [
            0.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::MAX,
            f64::MIN_POSITIVE,
        ] {
            let mut cache = RefreshRateCache::default();
            assert!(cache.get_or_query(7, 0, |_| Ok(invalid)).is_err());
            assert!(cache.current.is_none());
            assert_eq!(cache.get_or_query(7, 0, |_| Ok(240.0)).unwrap(), 240.0);
        }
        let error = cache
            .get_or_query(7, 1, |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "display query rejected",
                )
                .into())
            })
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert!(cache.current.is_none());
        assert_eq!(cache.get_or_query(7, 1, |_| Ok(120.0)).unwrap(), 120.0);
    }
}
