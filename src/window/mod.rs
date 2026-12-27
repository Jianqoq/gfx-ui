pub(crate) mod app_event;
pub(crate) mod automation;
#[cfg(target_os = "windows")]
mod display_refresh;
pub(crate) mod frame_coordinator;
pub(crate) mod frame_transaction;
pub(crate) mod input_dispatch;
pub(crate) mod message;
pub(crate) mod modal_event_dispatch;
#[cfg(target_os = "windows")]
mod modal_wake;
pub(crate) mod multi_window;
#[cfg(target_os = "windows")]
mod native_cursor;
mod native_error;
mod native_identity;
#[cfg(any(target_os = "windows", test))]
mod native_paint;
#[cfg(target_os = "windows")]
mod native_pointer_capture;
#[cfg(any(target_os = "windows", test))]
mod native_resize;
#[cfg(all(target_os = "macos", feature = "native-window-tests"))]
pub(crate) mod native_scope_tests;
pub(crate) mod native_window;
#[cfg(target_os = "windows")]
mod platform_accessibility;
pub(crate) mod platform_event;
#[cfg(target_os = "windows")]
pub(crate) mod platform_event_loop;
#[cfg(target_os = "windows")]
mod platform_ime;
#[cfg(target_os = "windows")]
mod platform_native_resize;
#[cfg(target_os = "windows")]
mod platform_timer;
#[cfg(target_os = "windows")]
pub(crate) mod platform_window;
#[cfg(target_os = "windows")]
pub(crate) mod platform_window_events;
mod platform_window_id;
#[cfg(any(target_os = "windows", target_os = "macos", test))]
mod redraw_deadline;
pub(crate) mod resize_tracker;
pub(crate) mod runner;
pub(crate) mod surface_sizes;
#[cfg(target_os = "windows")]
pub(crate) mod title_bar;
pub(crate) mod ui;
pub(crate) mod visitors;
// The subsystem facade keeps the public Window model in window.rs.
#[allow(clippy::module_inception)]
pub(crate) mod window;

#[cfg(target_os = "macos")]
#[path = "macos/event_loop.rs"]
pub(crate) mod platform_event_loop;
#[cfg(target_os = "macos")]
#[path = "macos/window.rs"]
pub(crate) mod platform_window;
