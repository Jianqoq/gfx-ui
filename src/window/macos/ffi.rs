//! Small C ABI to the ARC-managed AppKit implementation; no platform wrapper crate.
use std::ffi::{c_char, c_void};
#[repr(C)]
pub(crate) struct NativeExtent {
    pub width: u32,
    pub height: u32,
}
#[repr(C)]
pub(crate) struct Event {
    pub kind: u32,
    pub code: u32,
    pub flags: u64,
    pub x: f64,
    pub y: f64,
    pub a: u64,
    pub b: u64,
    pub text: *const c_char,
    pub text_len: usize,
}
unsafe extern "C" {
    pub fn gfx_help_menu_begin(p: *mut c_void, title: *const c_char, title_len: usize);
    pub fn gfx_help_menu_add(
        p: *mut c_void,
        id: *const c_char,
        id_len: usize,
        label: *const c_char,
        label_len: usize,
        enabled: bool,
        checked: bool,
    );
    pub fn gfx_help_menu_publish(p: *mut c_void);
    pub fn gfx_is_main() -> bool;
    pub fn gfx_app_init();
    pub fn gfx_app_wake();
    pub fn gfx_app_pump(seconds: f64);
    pub fn gfx_window_new(
        title: *const c_char,
        initial_size: *const NativeExtent,
        minw: f64,
        minh: f64,
        flags: u32,
        ctx: *mut c_void,
        callback: extern "C" fn(*mut c_void, *const Event),
        release: extern "C" fn(*mut c_void),
    ) -> *mut c_void;
    pub fn gfx_window_drop(p: *mut c_void);
    pub fn gfx_window_set_accessibility_release(
        p: *mut c_void,
        window_id: u64,
        release_accessibility: extern "C" fn(u64),
    );
    pub fn gfx_window_view(p: *mut c_void) -> *mut c_void;
    pub fn gfx_window_query(p: *mut c_void, out: *mut f64);
    pub fn gfx_window_action(p: *mut c_void, action: u32, x: f64, y: f64);
    pub fn gfx_window_caret(p: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    pub fn gfx_window_cursor(p: *mut c_void, code: u32);
}
