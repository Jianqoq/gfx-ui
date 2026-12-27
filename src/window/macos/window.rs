//! Owned AppKit windows. The bridge serializes native object access on main;
//! only thread-safe redraw/wake requests and opaque handle ownership cross threads.
pub(crate) use super::native_window::PlatformWindowOptions;
use super::native_window::{NativeResize, validate_requested_size};
pub use super::platform_window_id::PlatformWindowId;
use super::{
    automation::ResizeEdge,
    platform_event_loop::{EventLoopHandle, accessibility, ffi, pump},
    redraw_deadline::RedrawDeadline,
    surface_sizes::SurfaceSizes,
};
use crate::{
    input::CursorIcon,
    platform::{PhysicalPosition, PhysicalSize, Position},
};
use raw_window_handle::{
    AppKitDisplayHandle, AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use std::{
    ffi::{CString, c_void},
    ptr::NonNull,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
pub struct PlatformWindow {
    native: usize,
    weak: Weak<Self>,
    id: PlatformWindowId,
    pending: Arc<AtomicU64>,
    epoch: AtomicU64,
    deadline: Mutex<RedrawDeadline>,
    ime_allowed: AtomicBool,
    #[cfg(feature = "metal")]
    opaque_content: AtomicBool,
}
impl Drop for PlatformWindow {
    fn drop(&mut self) {
        unsafe { ffi::gfx_window_drop(self.ptr()) }
    }
}
impl PlatformWindow {
    fn ptr(&self) -> *mut c_void {
        self.native as *mut c_void
    }
    fn query(&self) -> [f64; 8] {
        let mut values = [0.; 8];
        unsafe { ffi::gfx_window_query(self.ptr(), values.as_mut_ptr()) };
        values
    }
    fn action(&self, a: u32, x: f64, y: f64) {
        unsafe { ffi::gfx_window_action(self.ptr(), a, x, y) }
    }
    pub(crate) fn create(
        handle: &EventLoopHandle,
        o: PlatformWindowOptions<'_>,
    ) -> anyhow::Result<Arc<Self>> {
        anyhow::ensure!(
            unsafe { ffi::gfx_is_main() },
            "AppKit window creation requires the process main thread"
        );
        let title = CString::new(o.title)?;
        o.validate()?;
        handle.initialize();
        let id = PlatformWindowId::next()?;
        let pending = Arc::new(AtomicU64::new(0));
        let ctx = handle.sink(id, pending.clone());
        let initial_size = o
            .inner_size
            .map(|(width, height)| ffi::NativeExtent { width, height });
        let flags = u32::from(o.resizable)
            | u32::from(o.transparent) << 1
            | u32::from(o.custom_title_bar) << 2
            | u32::from(o.always_on_top) << 3;
        let ptr = unsafe {
            ffi::gfx_window_new(
                title.as_ptr(),
                initial_size
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
                o.minimum_inner_size.0 as f64,
                o.minimum_inner_size.1 as f64,
                flags,
                ctx,
                pump::callback,
                pump::release_context,
            )
        };
        anyhow::ensure!(!ptr.is_null(), "AppKit window creation failed");
        let window = Arc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            native: ptr as usize,
            id,
            pending,
            epoch: AtomicU64::new(0),
            deadline: Mutex::default(),
            ime_allowed: AtomicBool::new(false),
            #[cfg(feature = "metal")]
            opaque_content: AtomicBool::new(false),
        });
        unsafe {
            ffi::gfx_window_set_accessibility_release(ptr, id.as_u64(), accessibility::release)
        };
        accessibility::register(ptr, id, o.title, handle.window_events.clone());
        handle
            .shared
            .windows
            .borrow_mut()
            .insert(id, Arc::downgrade(&window));
        if let Some((x, y)) = o.position {
            window.set_outer_position(PhysicalPosition::new(x, y))?;
        }
        Ok(window)
    }
    // Finalize before UI/GPU creation so the viewport matches the visible frame.
    pub(crate) fn prepare_initial_frame(&self, center: bool) {
        self.action(9, f64::from(center), 0.);
    }
    #[allow(
        clippy::unnecessary_wraps,
        reason = "Native backends share a fallible reveal contract: Win32 UpdateWindow can fail during Window::open"
    )]
    pub(crate) fn show(&self) -> anyhow::Result<()> {
        self.action(0, 0., 0.);
        self.arm_redraw_for_next_paint();
        Ok(())
    }
    pub fn id(&self) -> PlatformWindowId {
        self.id
    }
    pub fn inner_size(&self) -> anyhow::Result<(f32, f32)> {
        Ok(self.surface_sizes()?.logical())
    }
    pub fn physical_size(&self) -> anyhow::Result<(u32, u32)> {
        self.raw_physical_size()
    }
    pub(crate) fn raw_physical_size(&self) -> anyhow::Result<(u32, u32)> {
        Ok(self.surface_sizes()?.physical())
    }
    pub(crate) fn request_inner_size(&self, size: (u32, u32)) -> anyhow::Result<NativeResize> {
        validate_requested_size(size)?;
        self.action(1, size.0 as f64, size.1 as f64);
        self.arm_redraw_for_next_paint();
        Ok(NativeResize::Applied(self.raw_physical_size()?))
    }
    pub(crate) fn request_inner_size_from_edge(
        &self,
        size: (u32, u32),
        edge: ResizeEdge,
    ) -> anyhow::Result<NativeResize> {
        let p = self.outer_position()?;
        let old = self.raw_physical_size()?;
        validate_requested_size(size)?;
        self.action(1, size.0 as f64, size.1 as f64);
        self.arm_redraw_for_next_paint();
        let applied = self.raw_physical_size()?;
        self.set_outer_position(PhysicalPosition::new(
            i32::try_from(
                i64::from(p.x)
                    + if matches!(edge, ResizeEdge::Left) {
                        i64::from(old.0) - i64::from(applied.0)
                    } else {
                        0
                    },
            )?,
            i32::try_from(
                i64::from(p.y)
                    + if matches!(edge, ResizeEdge::Top) {
                        i64::from(old.1) - i64::from(applied.1)
                    } else {
                        0
                    },
            )?,
        ))?;
        Ok(NativeResize::Applied(applied))
    }
    pub fn scale_factor(&self) -> anyhow::Result<f32> {
        super::surface_sizes::checked_scale(self.query()[2] as f32)
    }
    pub fn surface_sizes(&self) -> anyhow::Result<SurfaceSizes> {
        let s = self.query();
        SurfaceSizes::from_native((s[0], s[1]), s[2] as f32)
    }
    pub(crate) fn publish_accessibility(
        &self,
        snapshot: &crate::semantics::AutomationSnapshot,
    ) -> anyhow::Result<()> {
        accessibility::publish(self.id, snapshot, self.surface_sizes()?);
        Ok(())
    }
    pub(crate) fn accessibility_is_active(&self) -> bool {
        accessibility::is_active(self.id)
    }
    pub(crate) fn update_accessibility_focus(&self, focused: bool) {
        accessibility::update_focus(self.id, focused);
    }
    pub(crate) const fn is_native_size_move(&self) -> bool {
        false
    }
    pub fn refresh_rate_hz(&self) -> anyhow::Result<f64> {
        let rate = self.query()[7];
        super::native_window::frame_interval_for_rate(rate)?;
        Ok(rate)
    }
    pub fn request_redraw(&self) {
        let next = self
            .epoch
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
            .max(1);
        self.pending.store(next, Ordering::Release);
        self.arm_redraw_for_next_paint();
    }
    pub(crate) fn pending_redraw_epoch(&self) -> u64 {
        self.pending.load(Ordering::Acquire)
    }
    pub(crate) fn complete_redraw_epoch(&self, epoch: u64) {
        if epoch != 0 {
            let _ = self
                .pending
                .compare_exchange(epoch, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }
    pub(crate) fn arm_redraw_for_next_paint(&self) {
        self.action(2, 0., 0.);
        unsafe { ffi::gfx_app_wake() };
    }
    pub(crate) fn request_redraw_at(&self, deadline: Instant) {
        self.deadline.lock().unwrap().schedule(deadline);
        unsafe { ffi::gfx_app_wake() };
    }
    pub(crate) fn cancel_scheduled_redraw(&self) {
        self.deadline.lock().unwrap().cancel();
    }
    pub(super) fn redraw_deadline(&self) -> Option<Instant> {
        self.deadline.lock().unwrap().get()
    }
    pub(super) fn redraw_if_due(&self) {
        let due = self.deadline.lock().unwrap().take_due(Instant::now());
        if due {
            self.arm_redraw_for_next_paint();
        }
    }
    pub fn set_cursor(&self, c: CursorIcon) {
        let code = cursor_code(c);
        unsafe { ffi::gfx_window_cursor(self.ptr(), code) }
    }
    pub fn set_ime_allowed(&self, allowed: bool) -> anyhow::Result<()> {
        self.ime_allowed.store(allowed, Ordering::Release);
        self.action(6, f64::from(allowed), 0.);
        Ok(())
    }
    pub fn cancel_ime_composition(&self) -> anyhow::Result<()> {
        if self.ime_allowed.load(Ordering::Acquire) {
            self.action(7, 0., 0.);
        }
        Ok(())
    }
    pub fn set_ime_cursor_area(
        &self,
        p: PhysicalPosition<f64>,
        s: PhysicalSize<f64>,
    ) -> anyhow::Result<()> {
        super::native_window::validate_caret_area(p, s)?;
        unsafe { ffi::gfx_window_caret(self.ptr(), p.x, p.y, s.width, s.height) };
        Ok(())
    }
    #[cfg(feature = "metal")]
    pub(crate) fn opaque_content(&self) -> bool {
        self.opaque_content.load(Ordering::Relaxed)
    }
    #[cfg(feature = "metal")]
    pub(crate) fn bind_opaque_content(
        &self,
        opaque: &crate::var::DerivedCell<bool>,
    ) -> crate::var::WatchHandle {
        self.opaque_content
            .store(opaque.get_val(), Ordering::Relaxed);
        let window = self.weak.clone();
        opaque.watch(move |opaque| {
            if let Some(window) = window.upgrade() {
                window.opaque_content.store(opaque, Ordering::Relaxed);
            }
        })
    }
    pub(crate) fn bind_dark_appearance(
        &self,
        dark: &crate::var::DerivedCell<bool>,
    ) -> crate::var::WatchHandle {
        self.action(10, f64::from(dark.get_val()), 0.);
        let window = self.weak.clone();
        dark.watch(move |dark| {
            if let Some(window) = window.upgrade() {
                window.action(10, f64::from(dark), 0.);
            }
        })
    }
    pub(crate) fn bind_help_menu(
        &self,
        title: &str,
        commands: &[crate::Command],
    ) -> Vec<crate::var::WatchHandle> {
        let weak = self.weak.clone();
        let title = title.to_owned();
        let commands = std::rc::Rc::new(commands.to_vec());
        let live = commands.clone();
        let refresh = std::rc::Rc::new(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            unsafe {
                ffi::gfx_help_menu_begin(window.ptr(), title.as_ptr().cast(), title.len());
            }
            for command in live.iter() {
                let id = command.id().as_str();
                let label = command.label().get_ref().clone();
                unsafe {
                    ffi::gfx_help_menu_add(
                        window.ptr(),
                        id.as_ptr().cast(),
                        id.len(),
                        label.as_ptr().cast(),
                        label.len(),
                        command.is_enabled(),
                        command.checked().is_some_and(|value| value.get_val()),
                    );
                }
            }
            unsafe {
                ffi::gfx_help_menu_publish(window.ptr());
            }
        });
        refresh();
        let mut watchers = Vec::new();
        for command in commands.iter() {
            let update = refresh.clone();
            watchers.push(command.label().watch(move || update()));
            let update = refresh.clone();
            watchers.push(command.enabled().watch(move |_| update()));
            if let Some(checked) = command.checked() {
                let update = refresh.clone();
                watchers.push(checked.watch(move |_| update()));
            }
        }
        watchers
    }
    #[allow(
        clippy::unnecessary_wraps,
        reason = "The common backend API propagates Win32 native lifetime failures"
    )]
    pub fn set_minimized(&self, v: bool) -> anyhow::Result<()> {
        self.action(4, f64::from(v), 0.);
        Ok(())
    }
    #[allow(
        clippy::unnecessary_wraps,
        reason = "The common backend API propagates Win32 native lifetime failures"
    )]
    pub fn set_maximized(&self, v: bool) -> anyhow::Result<()> {
        self.action(5, f64::from(v), 0.);
        Ok(())
    }
    #[allow(
        clippy::unnecessary_wraps,
        reason = "The common backend API propagates Win32 native lifetime failures"
    )]
    pub fn is_maximized(&self) -> anyhow::Result<bool> {
        Ok(self.query()[5] != 0.)
    }
    pub fn outer_position(&self) -> anyhow::Result<PhysicalPosition<i32>> {
        let s = self.query();
        super::native_window::checked_position(s[3], s[4])
    }
    pub fn set_outer_position<P: Into<Position>>(&self, p: P) -> anyhow::Result<()> {
        let (x, y) = match p.into() {
            Position::Physical(p) => (p.x as f64, p.y as f64),
            Position::Logical(p) => {
                let s = self.scale_factor()? as f64;
                (p.x * s, p.y * s)
            }
        };
        let position = super::native_window::checked_position(x, y)?;
        self.action(3, f64::from(position.x), f64::from(position.y));
        Ok(())
    }
    pub fn drag_window(&self) -> anyhow::Result<()> {
        self.action(8, 0., 0.);
        Ok(())
    }
}
impl HasWindowHandle for PlatformWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let ptr = NonNull::new(unsafe { ffi::gfx_window_view(self.ptr()) })
            .ok_or(HandleError::Unavailable)?;
        // SAFETY: the view is retained by this window until its last Arc is released.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(ptr)))
        })
    }
}
impl HasDisplayHandle for PlatformWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::AppKit(AppKitDisplayHandle::new()))
        })
    }
}
#[cfg(feature = "native-window-tests")]
pub(crate) fn verify_window_state(window: &PlatformWindow) {
    #[cfg(feature = "metal")]
    {
        verify_native_help(window);
        // Exercise the actual AppKit objects as well as the Rust-to-C code mapping.
        let arrow = objc2_app_kit::NSCursor::currentCursor();
        window.set_cursor(CursorIcon::NwseResize);
        let northwest = objc2_app_kit::NSCursor::currentCursor();
        window.set_cursor(CursorIcon::NeswResize);
        let northeast = objc2_app_kit::NSCursor::currentCursor();
        assert_ne!(northwest, arrow);
        assert_ne!(northeast, arrow);
        assert_ne!(northwest, northeast);
        window.set_cursor(CursorIcon::Default);
        // Native appearance must follow live app theme changes, and unsubscribe when
        // the owner drops its binding. Window controls inherit this view's appearance.
        let dark = crate::var::DerivedCell::new(false);
        let binding = window.bind_dark_appearance(&dark);
        let appearance = || unsafe {
            use objc2::{msg_send, runtime::AnyObject};
            use objc2_foundation::NSString;
            let view = &*ffi::gfx_window_view(window.ptr()).cast::<AnyObject>();
            let appearance: *mut AnyObject = msg_send![view, effectiveAppearance];
            let name: objc2::rc::Retained<NSString> = msg_send![appearance, name];
            name.to_string()
        };
        assert_eq!(appearance(), "NSAppearanceNameAqua");
        dark.set(true);
        assert_eq!(appearance(), "NSAppearanceNameDarkAqua");
        dark.set(false);
        assert_eq!(appearance(), "NSAppearanceNameAqua");
        drop(binding);
        dark.set(true);
        assert_eq!(appearance(), "NSAppearanceNameAqua");
    }

    window.request_redraw();
    let old = window.pending_redraw_epoch();
    window.request_redraw();
    let current = window.pending_redraw_epoch();
    window.complete_redraw_epoch(old);
    assert_eq!(
        window.pending_redraw_epoch(),
        current,
        "stale paint lost a newer invalidation"
    );
    window.complete_redraw_epoch(current);
    assert_eq!(window.pending_redraw_epoch(), 0);
    window.set_ime_allowed(false).unwrap();
    window.cancel_ime_composition().unwrap();
    assert!(!window.ime_allowed.load(Ordering::Acquire));
    window.set_ime_allowed(true).unwrap();
    window.cancel_ime_composition().unwrap();
    assert!(window.ime_allowed.load(Ordering::Acquire));
    window.set_ime_allowed(false).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    window.request_redraw_at(deadline);
    window.redraw_if_due();
    assert_eq!(window.redraw_deadline(), Some(deadline));
    window.cancel_scheduled_redraw();
    assert_eq!(window.redraw_deadline(), None);
}

#[cfg(all(feature = "native-window-tests", feature = "metal"))]
pub(crate) fn verify_native_ime(window: &PlatformWindow) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::{NSRange, NSString};
    window.set_ime_allowed(true).unwrap();
    let text = NSString::from_str("😀é");
    // SAFETY: this is the live GfxView on main, implementing NSTextInputClient.
    // Cocoa ranges count UTF-16 units; the Rust IME vocabulary counts UTF-8 bytes.
    unsafe {
        let view = &*ffi::gfx_window_view(window.ptr()).cast::<AnyObject>();
        let _: () = msg_send![view, setMarkedText: &*text,
            selectedRange: NSRange::new(2, 1), replacementRange: NSRange::new(usize::MAX, 0)];
        let marked: bool = msg_send![view, hasMarkedText];
        assert!(marked);
        window.set_ime_allowed(false).unwrap();
        let marked: bool = msg_send![view, hasMarkedText];
        assert!(!marked, "disabling IME must cancel the native composition");
    }
}

#[cfg(all(feature = "native-window-tests", feature = "metal"))]
fn verify_native_help(window: &PlatformWindow) {
    use objc2::{class, msg_send, runtime::AnyObject};
    use objc2_foundation::NSString;
    let checked = crate::var::StateCell::new(false);
    let command = crate::Command::new("application.native-help\0test", "Developer tools", |_| {
        Ok(())
    })
    .with_checked_state(&checked);
    let binding = window.bind_help_menu("Help\0工具", std::slice::from_ref(&command));
    let inspect = || unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let menu: *mut AnyObject = msg_send![app, helpMenu];
        assert!(!menu.is_null());
        let count: isize = msg_send![menu, numberOfItems];
        assert_eq!(count, 1);
        let item: *mut AnyObject = msg_send![menu, itemAtIndex: 0isize];
        let title: objc2::rc::Retained<NSString> = msg_send![item, title];
        let id: objc2::rc::Retained<NSString> = msg_send![item, representedObject];
        let menu_title: objc2::rc::Retained<NSString> = msg_send![menu, title];
        assert_eq!(id.to_string(), "application.native-help\0test");
        assert_eq!(menu_title.to_string(), "Help\0工具");
        let enabled: bool = msg_send![item, isEnabled];
        let state: isize = msg_send![item, state];
        (title.to_string(), enabled, state)
    };
    assert_eq!(inspect(), ("Developer tools".into(), true, 0));
    command.label().set("Tools\0 — 工具".into());
    command.enabled().set(false);
    checked.set(true);
    assert_eq!(inspect(), ("Tools\0 — 工具".into(), false, 1));
    drop(binding);
    command.label().set("Detached".into());
    assert_eq!(inspect().0, "Tools\0 — 工具");
}

fn cursor_code(c: CursorIcon) -> u32 {
    match c {
        CursorIcon::Text | CursorIcon::VerticalText => 1,
        CursorIcon::Pointer => 2,
        CursorIcon::Crosshair | CursorIcon::Cell => 3,
        CursorIcon::Grab => 4,
        CursorIcon::Grabbing | CursorIcon::Move => 5,
        CursorIcon::EwResize
        | CursorIcon::EResize
        | CursorIcon::WResize
        | CursorIcon::ColResize => 6,
        CursorIcon::NsResize
        | CursorIcon::NResize
        | CursorIcon::SResize
        | CursorIcon::RowResize => 7,
        CursorIcon::NotAllowed | CursorIcon::NoDrop => 8,
        CursorIcon::NwResize | CursorIcon::SeResize | CursorIcon::NwseResize => 9,
        CursorIcon::NeResize | CursorIcon::SwResize | CursorIcon::NeswResize => 10,
        _ => 0,
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;
    #[test]
    fn diagonal_resize_cursors_reach_the_native_bridge() {
        for cursor in [
            CursorIcon::NwResize,
            CursorIcon::SeResize,
            CursorIcon::NwseResize,
        ] {
            assert_eq!(cursor_code(cursor), 9);
        }
        for cursor in [
            CursorIcon::NeResize,
            CursorIcon::SwResize,
            CursorIcon::NeswResize,
        ] {
            assert_eq!(cursor_code(cursor), 10);
        }
        assert_eq!(cursor_code(CursorIcon::NsResize), 7);
        assert_eq!(cursor_code(CursorIcon::EwResize), 6);
        assert_eq!(cursor_code(CursorIcon::Default), 0);
    }
}
