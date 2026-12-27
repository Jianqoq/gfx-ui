//! Queue selection and submission roles on the real native device.
use super::{device::Device, validation};
use crate::window::{
    app_event::AppEvent,
    platform_event_loop::NativeEventLoop,
    platform_window::{PlatformWindow, PlatformWindowOptions},
};
use ash::vk;

#[test]
fn presentation_uses_an_independent_queue_when_the_family_supports_it() {
    let events = NativeEventLoop::<AppEvent>::new().unwrap();
    let window = PlatformWindow::create(
        events.handle(),
        PlatformWindowOptions {
            title: "Vulkan queue selection",
            inner_size: Some((160, 120)),
            minimum_inner_size: (0, 0),
            position: Some((100, 100)),
            resizable: true,
            transparent: false,
            custom_title_bar: false,
            always_on_top: false,
        },
    )
    .unwrap();
    let (device, context) = Device::new(window).unwrap();
    unsafe {
        let family = device
            .instance()
            .get_physical_device_queue_family_properties(device.physical)[device.family as usize];
        assert!(
            device
                .surfaces()
                .get_physical_device_surface_support(
                    device.physical,
                    device.family,
                    device.surface()
                )
                .unwrap()
        );
        // Separate queues do not promise independent hardware engines or a speedup.
        // Verify the native submission roles, not a timing assumption.
        assert_eq!(
            device.queue == device.present_queue,
            family.queue_count == 1,
            "presentation should share rendering only when no second queue is available"
        );
        let fences = [device.queue, device.present_queue].map(|queue| {
            let fence = device
                .raw
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .unwrap();
            device.raw.queue_submit(queue, &[], fence).unwrap();
            fence
        });
        device
            .raw
            .wait_for_fences(&fences, true, 5_000_000_000)
            .unwrap();
        for fence in fences {
            device.raw.destroy_fence(fence, None);
        }
    }
    validation::check(device.validation_messages()).unwrap();
    context.check_validation().unwrap();
}
