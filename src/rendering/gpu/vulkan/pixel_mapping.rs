//! Explicit pixel mapping is optional; never substitute stretching or change image extent.
use ash::vk;

pub(super) fn supported(
    caps: &vk::SurfacePresentScalingCapabilitiesEXT<'_>,
    transform: vk::SurfaceTransformFlagsKHR,
    extent: vk::Extent2D,
) -> bool {
    transform == vk::SurfaceTransformFlagsKHR::IDENTITY
        && caps
            .supported_present_scaling
            .contains(vk::PresentScalingFlagsEXT::ONE_TO_ONE)
        && caps
            .supported_present_gravity_x
            .contains(vk::PresentGravityFlagsEXT::MIN)
        && caps
            .supported_present_gravity_y
            .contains(vk::PresentGravityFlagsEXT::MIN)
        && extent.width >= caps.min_scaled_image_extent.width
        && extent.height >= caps.min_scaled_image_extent.height
        && extent.width <= caps.max_scaled_image_extent.width
        && extent.height <= caps.max_scaled_image_extent.height
}

#[cfg(test)]
mod tests {
    use super::*;
    fn extent(width: u32, height: u32) -> vk::Extent2D {
        vk::Extent2D { width, height }
    }
    fn caps() -> vk::SurfacePresentScalingCapabilitiesEXT<'static> {
        vk::SurfacePresentScalingCapabilitiesEXT::default()
            .supported_present_scaling(vk::PresentScalingFlagsEXT::ONE_TO_ONE)
            .supported_present_gravity_x(vk::PresentGravityFlagsEXT::MIN)
            .supported_present_gravity_y(vk::PresentGravityFlagsEXT::MIN)
            .min_scaled_image_extent(extent(1, 1))
            .max_scaled_image_extent(extent(2000, 1200))
    }
    #[test]
    fn only_unscaled_top_left_identity_mapping_is_supported() {
        let valid = caps();
        let identity = vk::SurfaceTransformFlagsKHR::IDENTITY;
        assert!(supported(&valid, identity, extent(400, 300)));
        for bad in [
            valid.supported_present_scaling(vk::PresentScalingFlagsEXT::STRETCH),
            valid.supported_present_gravity_x(vk::PresentGravityFlagsEXT::CENTERED),
            valid.supported_present_gravity_y(vk::PresentGravityFlagsEXT::MAX),
        ] {
            assert!(!supported(&bad, identity, extent(400, 300)));
        }
        assert!(!supported(
            &valid,
            vk::SurfaceTransformFlagsKHR::ROTATE_90,
            extent(400, 300),
        ));
        for size in [
            extent(0, 100),
            extent(100, 0),
            extent(2001, 100),
            extent(100, 1201),
        ] {
            assert!(!supported(&valid, identity, size));
        }
    }
}
