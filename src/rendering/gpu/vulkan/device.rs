use crate::window::platform_window::PlatformWindow;
use anyhow::{Result, anyhow};
use ash::{Entry, vk};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{rc::Rc, sync::Arc};

struct Platform {
    entry: Entry,
    instance: ash::Instance,
    surface_api: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    #[cfg(test)]
    messages: super::validation::Messages,
    #[cfg(test)]
    debug: ash::ext::debug_utils::Instance,
    #[cfg(test)]
    messenger: vk::DebugUtilsMessengerEXT,
    _window: Arc<PlatformWindow>,
}
impl Drop for Platform {
    fn drop(&mut self) {
        unsafe {
            self.surface_api.destroy_surface(self.surface, None);
            #[cfg(test)]
            self.debug
                .destroy_debug_utils_messenger(self.messenger, None);
            self.instance.destroy_instance(None);
        }
    }
}

pub(super) struct Device {
    platform: Arc<Platform>,
    pub raw: ash::Device,
    pub physical: vk::PhysicalDevice,
    pub queue: vk::Queue,
    pub present_queue: vk::Queue,
    pub family: u32,
    pub swapchains: ash::khr::swapchain::Device,
    pub limits: vk::PhysicalDeviceLimits,
    pub name: String,
}

impl Device {
    pub fn new(window: Arc<PlatformWindow>) -> Result<(Arc<Self>, tileink::NativeContext)> {
        #[cfg(test)]
        crate::testing::prepare_vulkan_test_process();
        unsafe {
            let entry = Entry::load()?;
            let extensions = [
                ash::khr::surface::NAME.as_ptr(),
                ash::khr::win32_surface::NAME.as_ptr(),
                ash::ext::debug_utils::NAME.as_ptr(),
                ash::khr::get_surface_capabilities2::NAME.as_ptr(),
                ash::ext::surface_maintenance1::NAME.as_ptr(),
            ];
            let layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_2);
            let create = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_extension_names(&extensions)
                .enabled_layer_names(if cfg!(test) { &layers } else { &[] });
            #[cfg(test)]
            let messages = Arc::new(std::sync::Mutex::new(Vec::new()));
            #[cfg(test)]
            let mut callback = super::validation::descriptor(&messages);
            #[cfg(test)]
            let create = create.push_next(&mut callback);
            let instance = entry.create_instance(&create, None)?;
            #[cfg(test)]
            let debug = ash::ext::debug_utils::Instance::new(&entry, &instance);
            let surface_api = ash::khr::surface::Instance::new(&entry, &instance);
            let mut platform = Platform {
                entry,
                instance,
                surface_api,
                surface: vk::SurfaceKHR::null(),
                _window: window.clone(),
                #[cfg(test)]
                messages,
                #[cfg(test)]
                debug,
                #[cfg(test)]
                messenger: vk::DebugUtilsMessengerEXT::null(),
            };
            #[cfg(test)]
            {
                platform.messenger = platform
                    .debug
                    .create_debug_utils_messenger(&callback, None)?;
            }
            let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
                anyhow::bail!("Vulkan host requires a Win32 window")
            };
            platform.surface =
                ash::khr::win32_surface::Instance::new(&platform.entry, &platform.instance)
                    .create_win32_surface(
                        &vk::Win32SurfaceCreateInfoKHR::default()
                            .hwnd(handle.hwnd.get())
                            .hinstance(
                                handle
                                    .hinstance
                                    .ok_or_else(|| anyhow!("missing HINSTANCE"))?
                                    .get(),
                            ),
                        None,
                    )?;
            let platform = Arc::new(platform);
            let mut selected = None;
            for physical in platform.instance.enumerate_physical_devices()? {
                for (index, family) in platform
                    .instance
                    .get_physical_device_queue_family_properties(physical)
                    .iter()
                    .enumerate()
                {
                    if family
                        .queue_flags
                        .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                        && platform.surface_api.get_physical_device_surface_support(
                            physical,
                            index as u32,
                            platform.surface,
                        )?
                    {
                        selected = Some((physical, index as u32, family.queue_count.min(2)));
                        break;
                    }
                }
                if selected.is_some() {
                    break;
                }
            }
            let (physical, family, queue_count) = selected
                .ok_or_else(|| anyhow!("no Vulkan graphics/compute/present queue family"))?;
            let properties = platform.instance.get_physical_device_properties(physical);
            #[cfg(test)]
            {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                platform.instance.get_physical_device_properties2(
                    physical,
                    &mut vk::PhysicalDeviceProperties2::default().push_next(&mut id),
                );
                anyhow::ensure!(id.device_luid_valid != 0, "Vulkan GPU LUID unavailable");
                let name =
                    std::ffi::CStr::from_ptr(properties.device_name.as_ptr()).to_string_lossy();
                super::super::testing::identity("native/Vulkan", &name, &id.device_luid)?;
            }
            let mut indexing = vk::PhysicalDeviceDescriptorIndexingFeatures::default();
            let mut maintenance = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
            platform.instance.get_physical_device_features2(
                physical,
                &mut vk::PhysicalDeviceFeatures2::default()
                    .push_next(&mut indexing)
                    .push_next(&mut maintenance),
            );
            if maintenance.swapchain_maintenance1 == 0 {
                anyhow::bail!(
                    "Vulkan window backend requires VK_EXT_swapchain_maintenance1 for safe presentation retirement"
                );
            }
            let tables = indexing.shader_sampled_image_array_non_uniform_indexing != 0;
            // Enable only the capability promised to Tileink, not every queried feature.
            let mut enabled = vk::PhysicalDeviceDescriptorIndexingFeatures::default()
                .shader_sampled_image_array_non_uniform_indexing(tables);
            // Query chains retain pNext links. Build a fresh enable chain so the
            // queried indexing structure is not appended a second time.
            let mut maintenance = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default()
                .swapchain_maintenance1(true);
            // Separate submission roles reduced resize stalls on the profiled Windows driver.
            // Both queues share a family, so no ownership transfers are needed.
            // One-queue devices retain the existing path.
            let priorities = [1.0, 1.0];
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&priorities[..queue_count as usize])];
            let raw = platform.instance.create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&[
                        ash::khr::swapchain::NAME.as_ptr(),
                        ash::ext::swapchain_maintenance1::NAME.as_ptr(),
                    ])
                    .push_next(&mut enabled)
                    .push_next(&mut maintenance),
                None,
            )?;
            let queue = raw.get_device_queue(family, 0);
            let present_queue = raw.get_device_queue(family, queue_count - 1);
            let swapchains = ash::khr::swapchain::Device::new(&platform.instance, &raw);
            let name = std::ffi::CStr::from_ptr(properties.device_name.as_ptr())
                .to_string_lossy()
                .into_owned();
            let owner = Arc::new(Self {
                platform,
                raw,
                physical,
                queue,
                present_queue,
                family,
                swapchains,
                limits: properties.limits,
                name,
            });
            let context = tileink::NativeContext::from_vulkan(
                tileink::native_interop::vulkan::ContextDescriptor {
                    entry: owner.platform.entry.clone(),
                    instance: owner.platform.instance.clone(),
                    physical_device: physical,
                    device: owner.raw.clone(),
                    queue,
                    queue_family: family,
                    texture_tables: tables,
                    timeline_semaphores: false,
                    validation: cfg!(test),
                    owner: Rc::new(owner.clone()),
                },
            )
            .map_err(super::super::native_error)?;
            Ok((owner, context))
        }
    }
    pub fn presentation_capabilities(
        &self,
        mode: vk::PresentModeKHR,
    ) -> Result<(
        vk::SurfaceCapabilitiesKHR,
        vk::SurfacePresentScalingCapabilitiesEXT<'static>,
    )> {
        let api = ash::khr::get_surface_capabilities2::Instance::new(
            &self.platform.entry,
            &self.platform.instance,
        );
        let mut mode = vk::SurfacePresentModeEXT::default().present_mode(mode);
        let info = vk::PhysicalDeviceSurfaceInfo2KHR::default()
            .surface(self.surface())
            .push_next(&mut mode);
        let mut scaling = vk::SurfacePresentScalingCapabilitiesEXT::default();
        let mut caps = vk::SurfaceCapabilities2KHR::default().push_next(&mut scaling);
        unsafe {
            api.get_physical_device_surface_capabilities2(self.physical, &info, &mut caps)?;
        }
        Ok((caps.surface_capabilities, scaling))
    }
    pub fn surface(&self) -> vk::SurfaceKHR {
        self.platform.surface
    }
    pub fn surfaces(&self) -> &ash::khr::surface::Instance {
        &self.platform.surface_api
    }
    pub fn instance(&self) -> &ash::Instance {
        &self.platform.instance
    }
    #[cfg(test)]
    pub fn validation_messages(&self) -> &super::validation::Messages {
        &self.platform.messages
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        // Host retirement and Tileink's imported-context owner jointly cover all work.
        unsafe {
            self.raw.destroy_device(None);
        }
    }
}
