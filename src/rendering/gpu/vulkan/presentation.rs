use crate::frame::{FrameAttempt, FrameDeferReason};
use crate::rendering::config::{PresentMode, PresentationConfig};
use anyhow::Result;
use ash::vk;

pub(super) struct Policy {
    pub extent: vk::Extent2D,
    pub count: u32,
    pub mode: vk::PresentModeKHR,
}
impl Policy {
    pub fn new(
        config: PresentationConfig,
        size: [u32; 2],
        caps: &vk::SurfaceCapabilitiesKHR,
        mode: vk::PresentModeKHR,
    ) -> Result<FrameAttempt<Self>> {
        let extent = vk::Extent2D {
            width: size[0],
            height: size[1],
        };
        anyhow::ensure!(!size.contains(&0), "Vulkan viewport must be nonempty");
        // A native resize may overtake the worker's requested extent. No swapchain has been
        // touched yet, so keep the old resources and retry the new viewport instead of latching
        // a terminal configuration failure. A minimized fixed surface waits for native exposure.
        if caps.current_extent.width != u32::MAX && caps.current_extent != extent {
            let reason = if caps.current_extent.width == 0 || caps.current_extent.height == 0 {
                FrameDeferReason::Occluded
            } else {
                FrameDeferReason::Outdated
            };
            return Ok(FrameAttempt::Deferred(reason));
        }
        if size[0] < caps.min_image_extent.width
            || size[1] < caps.min_image_extent.height
            || size[0] > caps.max_image_extent.width
            || size[1] > caps.max_image_extent.height
        {
            anyhow::bail!("Vulkan surface extent differs from the prepared viewport");
        }
        let requested = config.preferred_buffer_count.map_or(2, |count| count.get());
        if config.preferred_buffer_count.is_some()
            && caps.max_image_count != 0
            && requested > caps.max_image_count
        {
            anyhow::bail!("requested Vulkan buffer count exceeds surface maximum");
        }
        let mut count = requested.max(caps.min_image_count);
        if caps.max_image_count != 0 {
            count = count.min(caps.max_image_count);
        }
        Ok(FrameAttempt::Complete(Self {
            extent,
            count,
            mode,
        }))
    }
}

// Select first: maintenance1 limits are specific to the chosen presentation mode.
pub(super) fn select_mode(
    requested: PresentMode,
    modes: &[vk::PresentModeKHR],
) -> Result<vk::PresentModeKHR> {
    let mode = match requested {
        // FIFO queues obsolete resize frames and can stall old-swapchain retirement.
        // Auto prefers the latest tear-free image; explicit VSync keeps FIFO semantics.
        PresentMode::Auto if modes.contains(&vk::PresentModeKHR::MAILBOX) => {
            vk::PresentModeKHR::MAILBOX
        }
        PresentMode::Auto | PresentMode::VSync => vk::PresentModeKHR::FIFO,
        PresentMode::Immediate => vk::PresentModeKHR::IMMEDIATE,
        PresentMode::Mailbox => vk::PresentModeKHR::MAILBOX,
    };
    if !modes.contains(&mode) {
        anyhow::bail!("requested Vulkan presentation mode is unsupported: {mode:?}");
    }
    Ok(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn policy(
        config: PresentationConfig,
        size: [u32; 2],
        caps: &vk::SurfaceCapabilitiesKHR,
        modes: &[vk::PresentModeKHR],
    ) -> Result<FrameAttempt<Policy>> {
        Policy::new(config, size, caps, select_mode(config.mode, modes)?)
    }
    fn ready(result: Result<FrameAttempt<Policy>>) -> Policy {
        let FrameAttempt::Complete(policy) = result.unwrap() else {
            panic!("matching native extent must be ready")
        };
        policy
    }

    #[test]
    fn changed_native_extent_is_recoverable_before_swapchain_creation() {
        let caps = vk::SurfaceCapabilitiesKHR::default()
            .min_image_count(2)
            .current_extent(vk::Extent2D {
                width: 640,
                height: 480,
            })
            .min_image_extent(vk::Extent2D {
                width: 640,
                height: 480,
            })
            .max_image_extent(vk::Extent2D {
                width: 640,
                height: 480,
            });
        assert!(matches!(
            policy(
                PresentationConfig::default(),
                [320, 240],
                &caps,
                &[vk::PresentModeKHR::FIFO]
            )
            .unwrap(),
            FrameAttempt::Deferred(FrameDeferReason::Outdated)
        ));
        assert!(
            policy(
                PresentationConfig::default(),
                [0, 240],
                &caps,
                &[vk::PresentModeKHR::FIFO]
            )
            .is_err()
        );
        let minimized = caps.current_extent(vk::Extent2D {
            width: 0,
            height: 0,
        });
        assert!(matches!(
            policy(
                PresentationConfig::default(),
                [320, 240],
                &minimized,
                &[vk::PresentModeKHR::FIFO]
            )
            .unwrap(),
            FrameAttempt::Deferred(FrameDeferReason::Occluded)
        ));
    }

    #[test]
    fn auto_prefers_latest_tear_free_frame_without_overriding_explicit_modes() {
        let caps = vk::SurfaceCapabilitiesKHR::default()
            .min_image_count(2)
            .current_extent(vk::Extent2D {
                width: 400,
                height: 300,
            })
            .min_image_extent(vk::Extent2D {
                width: 1,
                height: 1,
            })
            .max_image_extent(vk::Extent2D {
                width: 8192,
                height: 8192,
            });
        for (requested, available, expected) in [
            (
                PresentMode::Auto,
                &[vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX][..],
                vk::PresentModeKHR::MAILBOX,
            ),
            (
                PresentMode::Auto,
                &[vk::PresentModeKHR::FIFO][..],
                vk::PresentModeKHR::FIFO,
            ),
            (
                PresentMode::VSync,
                &[vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX][..],
                vk::PresentModeKHR::FIFO,
            ),
            (
                PresentMode::Immediate,
                &[vk::PresentModeKHR::FIFO, vk::PresentModeKHR::IMMEDIATE][..],
                vk::PresentModeKHR::IMMEDIATE,
            ),
        ] {
            let config = PresentationConfig {
                mode: requested,
                ..PresentationConfig::default()
            };
            assert_eq!(
                ready(policy(config, [400, 300], &caps, available)).mode,
                expected
            );
        }
    }
    #[test]
    fn count_limits_and_explicit_modes_are_not_silently_relabelled() {
        let caps = vk::SurfaceCapabilitiesKHR::default()
            .min_image_count(3)
            .max_image_count(4)
            .current_extent(vk::Extent2D {
                width: 400,
                height: 300,
            })
            .min_image_extent(vk::Extent2D {
                width: 1,
                height: 1,
            })
            .max_image_extent(vk::Extent2D {
                width: 8192,
                height: 8192,
            });
        let mut config = PresentationConfig::default();
        assert_eq!(
            ready(policy(
                config,
                [400, 300],
                &caps,
                &[vk::PresentModeKHR::FIFO]
            ))
            .count,
            3
        );
        assert!(matches!(
            policy(config, [399, 300], &caps, &[vk::PresentModeKHR::FIFO]).unwrap(),
            FrameAttempt::Deferred(FrameDeferReason::Outdated)
        ));
        config.preferred_buffer_count = std::num::NonZeroU32::new(5);
        assert!(policy(config, [400, 300], &caps, &[vk::PresentModeKHR::FIFO]).is_err());
        config.preferred_buffer_count = None;
        config.mode = PresentMode::Mailbox;
        assert!(policy(config, [400, 300], &caps, &[vk::PresentModeKHR::FIFO]).is_err());
        assert_eq!(
            ready(policy(
                config,
                [400, 300],
                &caps,
                &[vk::PresentModeKHR::MAILBOX]
            ))
            .mode,
            vk::PresentModeKHR::MAILBOX
        );
    }
}
