use crate::rendering::config::{PresentMode, PresentationConfig};

pub(super) fn composed_outcome(
    foreground: windows::core::HRESULT,
    background: windows::core::HRESULT,
) -> anyhow::Result<crate::frame::FrameAttempt<()>> {
    // Inspect both surfaces before acknowledging damage: a deferred surface must
    // never hide the other surface's fatal error or count as a completed frame.
    let background = outcome(background)?;
    match outcome(foreground)? {
        crate::frame::FrameAttempt::Complete(()) => Ok(background),
        deferred => Ok(deferred),
    }
}

pub(super) fn outcome(
    status: windows::core::HRESULT,
) -> anyhow::Result<crate::frame::FrameAttempt<()>> {
    use crate::frame::{FrameAttempt, FrameDeferReason};
    // Queue back-pressure is retryable; a nonblocking Present did not accept
    // this frame and must not clear the UI's pending damage.
    if status == windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING {
        return Ok(FrameAttempt::Deferred(FrameDeferReason::Timeout));
    }
    status.ok()?;
    // DXGI_STATUS_OCCLUDED passes HRESULT::ok(), but no visible frame was
    // presented. Publishing UI success here would incorrectly acknowledge damage.
    Ok(
        if status == windows::Win32::Foundation::DXGI_STATUS_OCCLUDED {
            FrameAttempt::Deferred(FrameDeferReason::Occluded)
        } else {
            FrameAttempt::Complete(())
        },
    )
}

pub(super) struct Policy {
    pub buffers: u32,
    pub interval: u32,
    pub supports_tearing: bool,
    pub allow_tearing: bool,
}

impl Policy {
    pub fn new(config: PresentationConfig, supports_tearing: bool) -> anyhow::Result<Self> {
        // Keep display, queued presentation, and the next copy in separate buffers.
        let buffers = config.preferred_buffer_count.map_or(3, |count| count.get());
        anyhow::ensure!(
            (2..=16).contains(&buffers),
            "DXGI flip swapchains require 2 to 16 buffers"
        );
        let interval = match config.mode {
            PresentMode::Auto => 0,
            PresentMode::VSync => 1,
            PresentMode::Immediate => {
                anyhow::ensure!(
                    supports_tearing,
                    "DXGI Immediate presentation requires tearing support"
                );
                0
            }
            PresentMode::Mailbox => {
                anyhow::bail!("DXGI does not expose Vulkan Mailbox presentation")
            }
        };
        Ok(Self {
            buffers,
            interval,
            supports_tearing,
            allow_tearing: config.mode == PresentMode::Immediate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU32;

    #[test]
    fn composed_frame_requires_both_presents_and_never_masks_fatal_errors() {
        use crate::frame::FrameAttempt;
        use windows::{
            Win32::{
                Foundation::DXGI_STATUS_OCCLUDED,
                Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_WAS_STILL_DRAWING},
            },
            core::HRESULT,
        };
        let statuses = [
            HRESULT(0),
            DXGI_ERROR_WAS_STILL_DRAWING,
            DXGI_STATUS_OCCLUDED,
            DXGI_ERROR_DEVICE_REMOVED,
        ];
        for foreground in statuses {
            for background in statuses {
                let result = composed_outcome(foreground, background);
                if foreground == DXGI_ERROR_DEVICE_REMOVED
                    || background == DXGI_ERROR_DEVICE_REMOVED
                {
                    assert!(result.is_err());
                } else if foreground == HRESULT(0) && background == HRESULT(0) {
                    assert!(matches!(result.unwrap(), FrameAttempt::Complete(())));
                } else {
                    assert!(matches!(result.unwrap(), FrameAttempt::Deferred(_)));
                }
            }
        }
    }

    #[test]
    fn auto_discards_superseded_flip_frames_without_enabling_tearing() {
        for supports_tearing in [false, true] {
            let policy = Policy::new(PresentationConfig::default(), supports_tearing).unwrap();
            assert_eq!(policy.interval, 0);
            assert!(!policy.allow_tearing);
            assert_eq!(policy.supports_tearing, supports_tearing);
        }
    }

    #[test]
    fn default_pipeline_uses_three_buffers_and_honors_explicit_capacity() {
        let config = PresentationConfig::default();
        assert_eq!(config.max_frames_in_flight.get(), 3);
        assert_eq!(Policy::new(config, false).unwrap().buffers, 3);
        assert_eq!(
            Policy::new(
                PresentationConfig {
                    preferred_buffer_count: NonZeroU32::new(2),
                    ..config
                },
                false
            )
            .unwrap()
            .buffers,
            2
        );
    }

    #[test]
    fn a_busy_present_defers_without_acknowledging_damage() {
        assert!(matches!(
            outcome(windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING).unwrap(),
            crate::frame::FrameAttempt::Deferred(crate::frame::FrameDeferReason::Timeout)
        ));
    }

    #[test]
    fn occlusion_is_deferred_even_though_dxgi_reports_a_success_status() {
        use crate::frame::{FrameAttempt, FrameDeferReason};
        use windows::{
            Win32::{Foundation::DXGI_STATUS_OCCLUDED, Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED},
            core::HRESULT,
        };
        assert!(matches!(
            outcome(DXGI_STATUS_OCCLUDED).unwrap(),
            FrameAttempt::Deferred(FrameDeferReason::Occluded)
        ));
        assert!(matches!(
            outcome(HRESULT(0)).unwrap(),
            FrameAttempt::Complete(())
        ));
        assert!(outcome(DXGI_ERROR_DEVICE_REMOVED).is_err());
    }

    #[test]
    fn capacity_and_resource_slots_are_independent_and_mailbox_is_not_emulated() {
        let mut config = PresentationConfig {
            preferred_buffer_count: NonZeroU32::new(3),
            max_frames_in_flight: NonZeroU32::new(1).unwrap(),
            ..Default::default()
        };
        assert_eq!(Policy::new(config, false).unwrap().buffers, 3);
        config.preferred_buffer_count = NonZeroU32::new(1);
        assert!(Policy::new(config, false).is_err());
        config.preferred_buffer_count = NonZeroU32::new(3);
        config.mode = PresentMode::Mailbox;
        assert!(Policy::new(config, true).is_err());
    }

    #[test]
    fn immediate_requires_tearing_and_vsync_does_not() {
        let mut config = PresentationConfig {
            mode: PresentMode::VSync,
            ..Default::default()
        };
        assert_eq!(Policy::new(config, false).unwrap().interval, 1);
        assert!(!Policy::new(config, true).unwrap().allow_tearing);
        config.mode = PresentMode::Immediate;
        assert!(Policy::new(config, false).is_err());
        let policy = Policy::new(config, true).unwrap();
        assert_eq!(policy.interval, 0);
        assert!(policy.allow_tearing);
    }
}
