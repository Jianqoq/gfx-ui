use super::Slot;
use crate::{
    rendering::gpu::vulkan::{copy::Commands, device::Device, target::Allocation, validation},
    window::{
        app_event::AppEvent,
        platform_event_loop::NativeEventLoop,
        platform_window::{PlatformWindow, PlatformWindowOptions},
    },
};

#[test]
fn busy_frame_slot_defers_and_keeps_both_completion_requirements() {
    let event_loop = NativeEventLoop::<AppEvent>::new().unwrap();
    let window = PlatformWindow::create(
        event_loop.handle(),
        PlatformWindowOptions {
            title: "Nonblocking Vulkan frame admission",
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
    let allocation = Allocation::new(device.clone(), [160, 120]).unwrap();
    let owner = std::rc::Rc::downgrade(&allocation);
    let mut slot = Slot {
        commands: Commands::new(device.clone()).unwrap(),
        pending: true,
        present_pending: true,
        rendering: None,
        chain: None,
        source: Some(allocation.clone()),
    };
    // Neither fence has been submitted. A blocking implementation cannot make
    // progress here; admission must return while preserving the slot for retry.
    assert!(!slot.try_wait().unwrap());
    assert!(slot.pending && slot.present_pending);
    assert!(std::rc::Rc::ptr_eq(
        slot.source.as_ref().unwrap(),
        &allocation
    ));
    unsafe {
        device
            .raw
            .queue_submit(device.queue, &[], slot.commands.fence)
            .unwrap();
    }
    slot.commands.wait(true, false).unwrap();
    assert!(
        !slot.try_wait().unwrap(),
        "copy completion cannot retire a pending present"
    );
    assert!(slot.pending && slot.present_pending);
    unsafe {
        device
            .raw
            .queue_submit(device.queue, &[], slot.commands.present_fence)
            .unwrap();
    }
    slot.commands.wait(false, true).unwrap();
    assert!(slot.try_wait().unwrap());
    assert!(!slot.pending && !slot.present_pending);
    assert!(slot.source.is_none());
    assert!(
        slot.try_wait().unwrap(),
        "an unused slot is immediately available"
    );
    // A zero-timeout WSI acquire can leave only Tileink rendering in the slot.
    // Poll that receipt without assuming that the fast GPU is still busy here.
    let texture = allocation.import(&context, [160, 120]).unwrap();
    let mut renderer = tileink::NativeRenderer::with_context(&context, 160, 120).unwrap();
    let canvas = tileink::Canvas::new(160, 120, 1.0);
    slot.rendering = Some(
        renderer
            .render_with_text_to_texture(
                &canvas,
                &mut tileink::TextFontSystem::new(),
                &mut tileink::TextContext::new(),
                &texture,
            )
            .unwrap(),
    );
    slot.source = Some(allocation);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !slot.try_wait().unwrap() {
        assert!(slot.rendering.is_some() && slot.source.is_some());
        assert!(owner.upgrade().is_some());
        assert!(!slot.pending && !slot.present_pending);
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(slot.rendering.is_none() && slot.source.is_none());
    validation::check(device.validation_messages()).unwrap();
    context.check_validation().unwrap();
}
