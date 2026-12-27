use super::device::Device;
use anyhow::{Result, ensure};
use ash::vk;

/// Reusable output storage, never a cache of surface capabilities.
#[derive(Default)]
pub(super) struct SurfaceFormats(Vec<vk::SurfaceFormatKHR>);

impl SurfaceFormats {
    pub fn query(&mut self, device: &Device) -> Result<&[vk::SurfaceFormatKHR]> {
        self.read(|count, output| unsafe {
            (device
                .surfaces()
                .fp()
                .get_physical_device_surface_formats_khr)(
                device.physical,
                device.surface(),
                count,
                output,
            )
        })
    }

    fn read(
        &mut self,
        mut enumerate: impl FnMut(&mut u32, *mut vk::SurfaceFormatKHR) -> vk::Result,
    ) -> Result<&[vk::SurfaceFormatKHR]> {
        // Root fix: the driver's count-only query can repeat the same expensive display
        // discovery as its fill query. Reuse initialized output storage, not old values.
        loop {
            let mut count = u32::try_from(self.0.len())?;
            let count_only = self.0.is_empty();
            let output = if count_only {
                std::ptr::null_mut()
            } else {
                self.0.as_mut_ptr()
            };
            let result = enumerate(&mut count, output);
            match result {
                vk::Result::SUCCESS => {
                    if count_only && count != 0 {
                        self.resize(count)?;
                        continue;
                    }
                    ensure!(
                        count as usize <= self.0.len(),
                        "Vulkan returned too many formats"
                    );
                    return Ok(&self.0[..count as usize]);
                }
                vk::Result::INCOMPLETE => {
                    let next = u32::try_from(self.0.len())?.checked_mul(2).ok_or_else(|| {
                        anyhow::anyhow!("Vulkan surface format capacity overflow")
                    })?;
                    self.resize(next.max(1))?;
                }
                error => return Err(error.into()),
            }
        }
    }

    fn resize(&mut self, count: u32) -> Result<()> {
        let count = usize::try_from(count)?;
        self.0.try_reserve(count.saturating_sub(self.0.len()))?;
        self.0.resize(count, vk::SurfaceFormatKHR::default());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(value: vk::Format) -> vk::SurfaceFormatKHR {
        vk::SurfaceFormatKHR {
            format: value,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
        }
    }

    fn enumerate(
        values: &[vk::SurfaceFormatKHR],
        count: &mut u32,
        out: *mut vk::SurfaceFormatKHR,
    ) -> vk::Result {
        if out.is_null() {
            *count = values.len() as u32;
            return vk::Result::SUCCESS;
        }
        let n = (*count as usize).min(values.len());
        unsafe {
            std::ptr::copy_nonoverlapping(values.as_ptr(), out, n);
        }
        *count = n as u32;
        if n < values.len() {
            vk::Result::INCOMPLETE
        } else {
            vk::Result::SUCCESS
        }
    }

    #[test]
    fn warm_query_reads_fresh_formats_without_a_redundant_count_call() {
        let mut buffer = SurfaceFormats::default();
        let first = [format(vk::Format::R8G8B8A8_UNORM)];
        assert_eq!(
            buffer
                .read(|count, out| enumerate(&first, count, out))
                .unwrap(),
            first
        );
        let previous = buffer.0.as_ptr();
        let changed = [format(vk::Format::B8G8R8A8_UNORM)];
        let mut calls = Vec::new();
        assert_eq!(
            buffer
                .read(|count, out| {
                    calls.push(out.is_null());
                    enumerate(&changed, count, out)
                })
                .unwrap(),
            changed
        );
        assert_eq!(
            calls,
            [false],
            "warm queries must fetch current values with one driver call"
        );
        assert_eq!(buffer.0.as_ptr(), previous);
    }

    #[test]
    fn growth_during_enumeration_retries_and_shrink_excludes_stale_tail() {
        let mut buffer = SurfaceFormats::default();
        let first = [format(vk::Format::R8G8B8A8_UNORM)];
        buffer
            .read(|count, out| enumerate(&first, count, out))
            .unwrap();
        let changed = [
            format(vk::Format::B8G8R8A8_UNORM),
            format(vk::Format::R8G8B8A8_UNORM),
            format(vk::Format::R16G16B16A16_SFLOAT),
        ];
        let mut incomplete = 0;
        assert_eq!(
            buffer
                .read(|count, out| {
                    let result = enumerate(&changed, count, out);
                    incomplete += usize::from(result == vk::Result::INCOMPLETE);
                    result
                })
                .unwrap(),
            changed
        );
        assert!(incomplete > 0);
        assert_eq!(
            buffer
                .read(|count, out| enumerate(&first, count, out))
                .unwrap(),
            first
        );
        assert!(
            buffer
                .read(|count, out| enumerate(&[], count, out))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            buffer
                .read(|count, out| enumerate(&changed, count, out))
                .unwrap(),
            changed
        );
    }

    #[test]
    fn initially_empty_surface_can_publish_formats_on_a_later_query() {
        let mut buffer = SurfaceFormats::default();
        assert!(
            buffer
                .read(|count, out| enumerate(&[], count, out))
                .unwrap()
                .is_empty()
        );
        let value = [format(vk::Format::B8G8R8A8_UNORM)];
        assert_eq!(
            buffer
                .read(|count, out| enumerate(&value, count, out))
                .unwrap(),
            value
        );
    }

    #[test]
    fn failed_enumeration_does_not_return_stale_values_or_prevent_retry() {
        let mut buffer = SurfaceFormats::default();
        let value = [format(vk::Format::R8G8B8A8_UNORM)];
        buffer
            .read(|count, out| enumerate(&value, count, out))
            .unwrap();
        let error = buffer
            .read(|_, _| vk::Result::ERROR_SURFACE_LOST_KHR)
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<vk::Result>(),
            Some(&vk::Result::ERROR_SURFACE_LOST_KHR)
        );
        assert_eq!(
            buffer
                .read(|count, out| enumerate(&value, count, out))
                .unwrap(),
            value
        );
    }
}
