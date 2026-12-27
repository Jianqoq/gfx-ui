//! Capture validation from instance/device creation as well as rendering.
use ash::vk;
use std::{
    ffi::{CStr, c_void},
    sync::{Arc, Mutex},
};

pub(super) type Messages = Arc<Mutex<Vec<String>>>;
pub(super) fn descriptor(messages: &Messages) -> vk::DebugUtilsMessengerCreateInfoEXT<'static> {
    vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(callback))
        .user_data(Arc::as_ptr(messages).cast_mut().cast())
}
unsafe extern "system" fn callback(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut c_void,
) -> vk::Bool32 {
    // Vulkan supplies callback data for this call; descriptor supplies a live Arc-owned user
    // pointer. Platform drops its messenger/instance before releasing that owner. Copy text
    // while callback data is valid. The descriptor excludes address-binding events; Vulkan
    // guarantees a non-null, UTF-8 pMessage for every subscribed message type.
    let (data, messages) = unsafe { (&*data, &*user.cast::<Mutex<Vec<String>>>()) };
    let message = unsafe {
        std::str::from_utf8_unchecked(CStr::from_ptr(data.p_message).to_bytes()).to_owned()
    };
    // Poison remains a terminal state observed by check; do not access recovered data or unwind
    // through a native stack. Vulkan requires the application callback to return VK_FALSE.
    let Ok(mut captured) = messages.lock() else {
        return vk::FALSE;
    };
    captured.push(message);
    vk::FALSE
}
pub(super) fn check(messages: &Messages) -> anyhow::Result<()> {
    let messages = messages
        .lock()
        .map_err(|_| anyhow::anyhow!("Vulkan validation diagnostic lock is poisoned"))?;
    anyhow::ensure!(
        messages.is_empty(),
        "Vulkan host validation: {}",
        messages.join("\n")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_subscribes_to_text_diagnostics_without_address_binding_events() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let descriptor = descriptor(&messages);
        assert_eq!(
            descriptor.message_severity,
            vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
        );
        assert_eq!(
            descriptor.message_type,
            vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE
        );
        assert!(
            !descriptor
                .message_type
                .contains(vk::DebugUtilsMessageTypeFlagsEXT::DEVICE_ADDRESS_BINDING)
        );
        assert_eq!(
            descriptor.p_user_data,
            Arc::as_ptr(&messages).cast_mut().cast()
        );
    }

    unsafe fn emit(
        messages: &Messages,
        data: &vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    ) -> vk::Bool32 {
        unsafe {
            callback(
                vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL,
                data,
                descriptor(messages).p_user_data,
            )
        }
    }

    #[test]
    fn callback_copies_valid_text_before_its_native_lifetime_ends() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        {
            let text = std::ffi::CString::new("validation failure: 验证失败").unwrap();
            let data = vk::DebugUtilsMessengerCallbackDataEXT {
                p_message: text.as_ptr(),
                ..Default::default()
            };
            assert_eq!(unsafe { emit(&messages, &data) }, vk::FALSE);
        }
        assert!(
            check(&messages)
                .unwrap_err()
                .to_string()
                .contains("validation failure: 验证失败")
        );
    }

    #[test]
    fn poisoned_diagnostics_do_not_unwind_through_the_callback_or_recover_the_data() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let poisoned = messages.clone();
        assert!(
            std::thread::spawn(move || {
                let _guard = poisoned.lock().unwrap();
                panic!("poison validation capture")
            })
            .join()
            .is_err()
        );
        let data = vk::DebugUtilsMessengerCallbackDataEXT {
            p_message: c"failure".as_ptr(),
            ..Default::default()
        };
        assert_eq!(unsafe { emit(&messages, &data) }, vk::FALSE);
        assert!(
            check(&messages)
                .unwrap_err()
                .to_string()
                .contains("poisoned")
        );
    }
}
