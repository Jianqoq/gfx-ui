//! Native Win32 window and its client-sized GPU surface.
pub(super) mod lifetime;
mod redraw;

use std::{
    ffi::c_void,
    num::NonZeroIsize,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

pub use super::platform_window_id::PlatformWindowId;
use super::{
    display_refresh::{RefreshRateCache, query_monitor_refresh_rate},
    native_cursor::NativeCursor,
    native_error::native_state,
    platform_accessibility::PlatformAccessibility,
    platform_event::{PlatformEvent, PlatformEventEnvelope},
    platform_event_loop::EventLoopHandle,
    platform_window_events::window_proc,
    redraw_deadline::RedrawDeadline,
    surface_sizes::SurfaceSizes,
};
use crate::{
    input::CursorIcon,
    platform::{PhysicalPosition, PhysicalSize, Position},
    window::automation::ResizeEdge,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, Win32WindowHandle, WindowHandle, WindowsDisplayHandle,
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            InvalidateRect, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, UpdateWindow,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                AdjustWindowRectExForDpi, AreDpiAwarenessContextsEqual,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const TOP_LEVEL_CLASS: PCWSTR = w!("gfx_ui.NativeWindow");
pub(crate) const REDRAW_TIMER_ID: usize = 0x4758_5549;

pub(crate) use super::native_window::PlatformWindowOptions;
use super::native_window::{NativeResize, validate_requested_size};

pub(crate) struct WindowDispatch {
    pub window_id: PlatformWindowId,
    event_loop: EventLoopHandle,
    pub(super) cursor: Mutex<NativeCursor>,
    pub pending_high_surrogate: Mutex<Option<u16>>,
    pub(super) tracking_mouse_leave: std::cell::Cell<bool>,
    pub(super) pointer_capture: super::native_pointer_capture::NativePointerCapture,
    pub custom_title_bar: bool,
    pub(crate) minimum_inner_size: (u32, u32),
    redraw_epoch: AtomicU64,
    pending_redraw_epoch: AtomicU64,
    scheduled_redraw: Mutex<RedrawDeadline>,
    display_generation: AtomicU64,
    native_size_move: AtomicBool,
    accessibility: OnceLock<PlatformAccessibility>,
    native_alive: AtomicBool,
}

impl WindowDispatch {
    // Win32 can re-enter WindowProc from COM teardown after the UI thread has
    // destroyed AccessKit's TLS. Close adapter access with the loop even if the HWND survives.
    pub(super) fn accessibility(&self) -> Option<&PlatformAccessibility> {
        if self.event_loop.is_closed() {
            return None;
        }
        self.accessibility.get()
    }

    pub(crate) fn send(&self, event: PlatformEvent) {
        let envelope = PlatformEventEnvelope {
            window_id: self.window_id,
            event,
        };
        let envelope = if envelope.event.is_native_modal_dispatch_safe() {
            match super::modal_event_dispatch::dispatch(envelope) {
                Ok(()) => return,
                Err(envelope) => envelope,
            }
        } else {
            envelope
        };
        // A closed receiver means the owning application loop has already retired.
        let _ = self.event_loop.window_events.send(envelope);
    }

    pub(crate) fn report_failure(&self, error: anyhow::Error) {
        self.send(PlatformEvent::NativeFailure(error.into()));
    }
    pub(crate) fn display_changed(&self) {
        // The display query can enter Win32. Invalidate without taking its cache mutex from a
        // reentrant window callback; the next query observes a different generation.
        self.display_generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn set_native_size_move(&self, hwnd: HWND, active: bool) {
        self.native_size_move.store(active, Ordering::Release);
        if let Err(error) =
            self.event_loop
                .modal_wake_target
                .set_active(hwnd, self.window_id.as_u64(), active)
        {
            self.report_failure(error);
        }
    }

    pub(crate) fn is_native_size_move(&self) -> bool {
        self.native_size_move.load(Ordering::Acquire)
    }

    pub(super) fn native_modal_active(&self) -> anyhow::Result<bool> {
        self.event_loop.modal_wake_target.check_failure()?;
        Ok(self.event_loop.native_modal_active())
    }

    pub(crate) fn acknowledge_paint(
        &self,
        result: anyhow::Result<()>,
    ) -> anyhow::Result<Option<std::num::NonZeroU64>> {
        super::native_paint::acknowledged_request(&self.pending_redraw_epoch, result)
    }
}

/// A Win32 window whose client area owns its GPU surface.
pub struct PlatformWindow {
    id: PlatformWindowId,
    hwnd: HWND,
    dispatch: Arc<WindowDispatch>,
    owner_thread_id: u32,
    refresh_rate: Mutex<RefreshRateCache>,
    #[cfg(feature = "dx12")]
    resize_background: Arc<std::sync::atomic::AtomicU32>,
}

// HWND access is synchronized by Win32; mutations run on the owning UI thread. Drop posts native
// destruction back to that thread, and the HWND independently retains dispatch until WM_NCDESTROY.
unsafe impl Send for PlatformWindow {}
unsafe impl Sync for PlatformWindow {}

impl PlatformWindow {
    pub(crate) fn create(
        event_loop: &EventLoopHandle,
        options: PlatformWindowOptions<'_>,
    ) -> anyhow::Result<Arc<Self>> {
        options.validate()?;
        anyhow::ensure!(
            unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
                == event_loop.owner_thread_id(),
            "native windows must be created on their event loop thread"
        );
        enable_dpi_awareness()?;
        register_window_class()?;
        // WindowDispatch contains HWNDs, whose thread-affinity is enforced by the native event
        // loop rather than Rust's Send/Sync traits. Arc keeps the address passed to WNDPROC stable.
        #[allow(clippy::arc_with_non_send_sync)]
        let dispatch = Arc::new(WindowDispatch {
            window_id: PlatformWindowId::next()?,
            event_loop: event_loop.clone(),
            cursor: Mutex::new(NativeCursor::load(CursorIcon::Default)?),
            pointer_capture: Default::default(),
            pending_high_surrogate: Mutex::new(None),
            tracking_mouse_leave: Default::default(),
            custom_title_bar: options.custom_title_bar,
            minimum_inner_size: options.minimum_inner_size,
            redraw_epoch: AtomicU64::new(0),
            pending_redraw_epoch: AtomicU64::new(0),
            scheduled_redraw: Mutex::default(),
            display_generation: AtomicU64::new(0),
            native_size_move: AtomicBool::new(false),
            accessibility: OnceLock::new(),
            native_alive: AtomicBool::new(false),
        });
        let title = wide_null(options.title)?;
        let (style, ex_style) = top_level_styles(
            options.resizable,
            options.transparent,
            options.always_on_top,
        );
        let (outer_width, outer_height) =
            creation_outer_extent(options.inner_size, style, ex_style)?;
        let module = unsafe { GetModuleHandleW(None)? };
        let hinstance = HINSTANCE(module.0);
        let (x, y) = options.position.unwrap_or((CW_USEDEFAULT, CW_USEDEFAULT));
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                TOP_LEVEL_CLASS,
                PCWSTR(title.as_ptr()),
                style,
                x,
                y,
                outer_width,
                outer_height,
                None,
                None,
                Some(hinstance),
                Some(Arc::as_ptr(&dispatch).cast::<c_void>()),
            )?
        };
        anyhow::ensure!(
            dispatch.native_alive.load(Ordering::Acquire),
            "native window was destroyed during creation"
        );
        // The window itself is the rollback owner from this point onward. Later initialization
        // failures use the same native lifetime teardown as a successfully opened window.
        let window = Arc::new(Self {
            id: dispatch.window_id,
            hwnd,
            dispatch,
            owner_thread_id: event_loop.owner_thread_id(),
            refresh_rate: Mutex::new(RefreshRateCache::default()),
            #[cfg(feature = "dx12")]
            resize_background: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        });
        window
            .dispatch
            .accessibility
            .set(PlatformAccessibility::new(
                hwnd,
                options.title.to_owned(),
                window.id,
                event_loop.clone(),
            ))
            .map_err(|_| anyhow::anyhow!("native accessibility adapter initialized twice"))?;
        if let Some(size) = options.inner_size {
            window.request_inner_size(size)?;
        } else {
            let current = window.raw_physical_size()?;
            let constrained = constrain_inner_size(current, options.minimum_inner_size);
            if constrained != current {
                window.request_inner_size(constrained)?;
            }
        }
        Ok(window)
    }

    #[cfg(feature = "dx12")]
    pub(crate) fn resize_background(&self) -> crate::Color {
        let [r, g, b, _] = self.resize_background.load(Ordering::Relaxed).to_le_bytes();
        crate::Color::rgb(r, g, b)
    }

    #[cfg(feature = "dx12")]
    pub(crate) fn bind_resize_background(
        &self,
        color: &crate::var::DerivedCell<crate::Color>,
    ) -> crate::var::WatchHandle {
        let background = Arc::downgrade(&self.resize_background);
        let update = move |color: crate::Color| {
            if let Some(background) = background.upgrade() {
                background.store(
                    u32::from_le_bytes([color.r, color.g, color.b, 0]),
                    Ordering::Relaxed,
                );
            }
        };
        update(color.get_val());
        color.watch(update)
    }

    /// Reveal the fully initialized native window.
    ///
    /// Creation intentionally stays hidden while GPU pipelines, widgets, and the first frame are
    /// prepared, preventing users from watching the default Win32 background during startup.
    pub(crate) fn show(&self) -> anyhow::Result<()> {
        let hwnd = self.live_hwnd("updating native window client")?;
        unsafe {
            // ShowWindow's return is previous visibility, not a success result.
            let _ = ShowWindow(hwnd, SW_SHOW);
            // UpdateWindow documents a Boolean result, not a GetLastError contract.
            anyhow::ensure!(
                UpdateWindow(hwnd).as_bool(),
                "updating native window client failed"
            );
        }
        Ok(())
    }

    /// Top-level HWND used for native window management and DWM behavior.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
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

    /// Current native client extent rendered by gfx_ui.
    pub(crate) fn raw_physical_size(&self) -> anyhow::Result<(u32, u32)> {
        client_size(self.live_hwnd("querying native client size")?)
    }

    pub(crate) fn request_inner_size(&self, size: (u32, u32)) -> anyhow::Result<NativeResize> {
        validate_requested_size(size)?;
        let hwnd = self.live_hwnd("resizing native client")?;
        let size = constrain_inner_size(size, self.dispatch.minimum_inner_size);
        let outer_size = adjusted_outer_size(hwnd, size)?;
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                outer_size.0,
                outer_size.1,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        Ok(NativeResize::Applied(self.raw_physical_size()?))
    }

    pub(crate) fn request_inner_size_from_edge(
        &self,
        size: (u32, u32),
        edge: ResizeEdge,
    ) -> anyhow::Result<NativeResize> {
        validate_requested_size(size)?;
        anyhow::ensure!(
            unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
                == self.owner_thread_id,
            "native edge resizing must run on the owning event loop thread"
        );
        let hwnd = self.live_hwnd("starting native client edge resize")?;
        let size = constrain_inner_size(size, self.dispatch.minimum_inner_size);
        let outer_size = adjusted_outer_size(hwnd, size)?;
        let mut current = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut current)?;
        }
        // A sequence of independent SetWindowPos calls races DWM's non-client composition with
        // GPU presentation and makes both the client and third-party overlays visibly jump.
        // Enter the same native sizing transaction as a physical edge drag instead.
        let request =
            super::platform_native_resize::start(hwnd, &self.dispatch, current, outer_size, edge)?;
        // A tagged final result, rather than the first WM_SIZE, acknowledges the native loop.
        // Automation also waits for that final client extent to be actually presented.
        Ok(NativeResize::Pending(request))
    }

    pub fn scale_factor(&self) -> anyhow::Result<f32> {
        Ok(native_dpi(self.live_hwnd("querying native DPI")?)? as f32 / 96.0)
    }

    /// Publish a coherent post-layout semantic snapshot to the native accessibility adapter.
    pub(crate) fn publish_accessibility(
        &self,
        snapshot: &crate::semantics::AutomationSnapshot,
    ) -> anyhow::Result<()> {
        if let Some(accessibility) = self.dispatch.accessibility() {
            accessibility.publish(snapshot, self.surface_sizes()?)?;
        }
        Ok(())
    }

    pub(crate) fn accessibility_is_active(&self) -> bool {
        self.dispatch
            .accessibility()
            .is_some_and(PlatformAccessibility::is_active)
    }

    pub fn surface_sizes(&self) -> anyhow::Result<SurfaceSizes> {
        let hwnd = self.live_hwnd("querying native surface geometry")?;
        SurfaceSizes::from_physical(client_size(hwnd)?, native_dpi(hwnd)? as f32 / 96.0)
    }

    /// Reports whether `DefWindowProc` owns the native move/size modal loop.
    ///
    /// Rendering must not wait for the normal frame deadline in this state: DWM can expose the
    /// new client rectangle as soon as the nested `WM_SIZE` returns.
    pub(crate) fn is_native_size_move(&self) -> bool {
        self.dispatch.native_size_move.load(Ordering::Acquire)
    }

    pub fn refresh_rate_hz(&self) -> anyhow::Result<f64> {
        let monitor = unsafe {
            MonitorFromWindow(
                self.live_hwnd("querying native display refresh")?,
                MONITOR_DEFAULTTONEAREST,
            )
        };
        native_state(&self.refresh_rate, "display refresh cache")?.get_or_query(
            monitor.0 as isize,
            self.dispatch.display_generation.load(Ordering::Relaxed),
            query_monitor_refresh_rate,
        )
    }

    pub fn set_cursor(&self, cursor: CursorIcon) {
        let update = (|| -> anyhow::Result<()> {
            self.live_hwnd("setting native cursor")?;
            let prepared = NativeCursor::load(cursor)?;
            let mut current = native_state(&self.dispatch.cursor, "cursor")?;
            prepared.apply();
            *current = prepared;
            Ok(())
        })();
        if let Err(error) = update {
            self.dispatch.report_failure(error);
        }
    }

    pub fn set_ime_allowed(&self, allowed: bool) -> anyhow::Result<()> {
        super::platform_ime::set_allowed(
            self.live_hwnd("setting native IME availability")?,
            allowed,
        )
    }

    pub fn cancel_ime_composition(&self) -> anyhow::Result<()> {
        super::platform_ime::cancel_composition(
            self.live_hwnd("cancelling native IME composition")?,
        )
    }

    pub fn set_ime_cursor_area(
        &self,
        position: PhysicalPosition<f64>,
        size: PhysicalSize<f64>,
    ) -> anyhow::Result<()> {
        super::platform_ime::set_cursor_area(
            self.live_hwnd("setting native IME caret")?,
            position,
            size,
        )
    }

    pub fn set_minimized(&self, minimized: bool) -> anyhow::Result<()> {
        let hwnd = self.live_hwnd("setting native minimized state")?;
        unsafe {
            let _ = ShowWindow(hwnd, if minimized { SW_MINIMIZE } else { SW_RESTORE });
        }
        Ok(())
    }

    pub fn set_maximized(&self, maximized: bool) -> anyhow::Result<()> {
        let hwnd = self.live_hwnd("setting native maximized state")?;
        unsafe {
            let _ = ShowWindow(hwnd, if maximized { SW_MAXIMIZE } else { SW_RESTORE });
        }
        Ok(())
    }

    pub fn is_maximized(&self) -> anyhow::Result<bool> {
        Ok(unsafe { IsZoomed(self.live_hwnd("querying native maximized state")?) }.as_bool())
    }

    pub fn outer_position(&self) -> anyhow::Result<PhysicalPosition<i32>> {
        let mut rect = RECT::default();
        unsafe {
            GetWindowRect(
                self.live_hwnd("querying native window position")?,
                &mut rect,
            )?
        };
        Ok(PhysicalPosition::new(rect.left, rect.top))
    }

    pub fn set_outer_position<P: Into<Position>>(&self, position: P) -> anyhow::Result<()> {
        let position = match position.into() {
            Position::Physical(position) => position,
            Position::Logical(position) => {
                let scale = f64::from(self.scale_factor()?);
                super::native_window::checked_position(position.x * scale, position.y * scale)?
            }
        };
        let hwnd = self.live_hwnd("setting native window position")?;
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                position.x,
                position.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        Ok(())
    }

    /// Delegate a routed caption press to Windows, including native double-click behavior.
    pub fn drag_window(&self, double_click: bool) -> anyhow::Result<()> {
        let hwnd = self.live_hwnd("starting native window drag")?;
        let mut cursor = POINT::default();
        unsafe {
            GetCursorPos(&mut cursor)?;
            super::native_pointer_capture::NativePointerCapture::release_owned(hwnd)?;
            // WindowEventVisitor calls this only after the initiating UI callback unwinds and
            // installs an inline render dispatcher. Enter synchronously so even a one-step
            // programmatic drag keeps its pressed pointer sequence and native Snap behavior.
            let _ = SendMessageW(
                hwnd,
                if double_click {
                    WM_NCLBUTTONDBLCLK
                } else {
                    WM_NCLBUTTONDOWN
                },
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(pack_point(cursor))),
            );
        }
        Ok(())
    }
}

fn constrain_inner_size(size: (u32, u32), minimum: (u32, u32)) -> (u32, u32) {
    (size.0.max(minimum.0), size.1.max(minimum.1))
}

fn adjusted_outer_size(hwnd: HWND, size: (u32, u32)) -> anyhow::Result<(i32, i32)> {
    validate_requested_size(size)?;
    let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32);
    let ex_style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: i32::try_from(size.0)?,
        bottom: i32::try_from(size.1)?,
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut rect, style, false, ex_style, native_dpi(hwnd)?)?;
    }
    Ok((rect.right - rect.left, rect.bottom - rect.top))
}

/// Convert a client-area minimum into the outer tracking extent expected by Win32.
pub(crate) fn minimum_outer_size(
    hwnd: HWND,
    minimum: (u32, u32),
) -> anyhow::Result<Option<(i32, i32)>> {
    if minimum == (0, 0) {
        return Ok(None);
    }
    let outer = adjusted_outer_size(hwnd, (minimum.0.max(1), minimum.1.max(1)))?;
    Ok(Some((
        if minimum.0 == 0 { 0 } else { outer.0 },
        if minimum.1 == 0 { 0 } else { outer.1 },
    )))
}

fn pack_point(point: POINT) -> isize {
    let x = point.x as i16 as u16 as u32;
    let y = point.y as i16 as u16 as u32;
    (x | y << 16) as isize
}

impl HasWindowHandle for PlatformWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        if !self.dispatch.native_alive.load(Ordering::Acquire) {
            return Err(HandleError::Unavailable);
        }
        let hwnd = NonZeroIsize::new(self.hwnd.0 as isize).ok_or(HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(hwnd);
        handle.hinstance =
            NonZeroIsize::new(unsafe { GetWindowLongPtrW(self.hwnd, GWLP_HINSTANCE) });
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for PlatformWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Windows(WindowsDisplayHandle::new()))
        })
    }
}

#[cfg(test)]
static DPI_INITIALIZATION_BARRIER: OnceLock<std::sync::Barrier> = OnceLock::new();

fn enable_dpi_awareness() -> anyhow::Result<()> {
    let is_v2 = || unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool()
    };
    // An embedding host may already provide the required V2 context. V1 would change the
    // renderer/input coordinate contract, so unsupported process/thread policy is an error.
    if !is_v2() {
        #[cfg(test)]
        if let Some(barrier) = DPI_INITIALIZATION_BARRIER.get() {
            barrier.wait();
        }
        // Another window thread may install the same process policy between the read and set.
        // Win32 then returns ACCESS_DENIED. Re-read the actual thread policy: this fixes the
        // race at its source while still rejecting incompatible embedding/thread policies.
        if let Err(error) =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
            && !is_v2()
        {
            return Err(error.into());
        }
    }
    anyhow::ensure!(
        is_v2(),
        "native window creation requires per-monitor V2 DPI awareness"
    );
    Ok(())
}

fn creation_outer_extent(
    inner_size: Option<(u32, u32)>,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
) -> anyhow::Result<(i32, i32)> {
    let Some((width, height)) = inner_size else {
        // CW_USEDEFAULT is meaningful to CreateWindowExW and intentionally differs from a
        // library-chosen fallback size: Windows picks the initial size using current OS policy.
        return Ok((CW_USEDEFAULT, CW_USEDEFAULT));
    };
    let mut outer = RECT {
        left: 0,
        top: 0,
        right: i32::try_from(width)?,
        bottom: i32::try_from(height)?,
    };
    unsafe {
        AdjustWindowRectExForDpi(&mut outer, style, false, ex_style, 96)?;
    }
    Ok((outer.right - outer.left, outer.bottom - outer.top))
}

fn register_window_class() -> anyhow::Result<()> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    static REGISTRATION: Mutex<()> = Mutex::new(());
    if REGISTERED.get().is_some() {
        return Ok(());
    }
    // Platform windows can be created concurrently. Serialize registration so
    // another thread cannot observe the pre-registration state and then fail with
    // ERROR_CLASS_ALREADY_EXISTS. This fixes the root race rather than accepting that error,
    // which would hide an incompatible class registered by another module.
    let _registration = native_state(&REGISTRATION, "window class registration")?;
    if REGISTERED.get().is_some() {
        return Ok(());
    }
    let module = unsafe { GetModuleHandleW(None)? };
    let hinstance = HINSTANCE(module.0);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW)? };
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC | CS_DBLCLKS,
        lpfnWndProc: Some(window_proc),
        hInstance: hinstance,
        hCursor: cursor,
        lpszClassName: TOP_LEVEL_CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(windows::core::Error::from_thread().into());
    }
    let _ = REGISTERED.set(());
    Ok(())
}

fn top_level_styles(
    resizable: bool,
    transparent: bool,
    always_on_top: bool,
) -> (WINDOW_STYLE, WINDOW_EX_STYLE) {
    // Preserve the native custom-title-bar lifecycle: create a complete overlapped frame first,
    // then let title_bar's WM_NCCALCSIZE subclass extend the client through the caption. Creating
    // a captionless popup up front changes the frame rect that the unchanged subclass receives.
    let mut style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
    if !resizable {
        style &= !(WS_THICKFRAME | WS_MAXIMIZEBOX);
    }
    let mut ex_style = WS_EX_APPWINDOW;
    if transparent || cfg!(feature = "dx12") {
        ex_style |= WS_EX_NOREDIRECTIONBITMAP;
    }
    if always_on_top {
        ex_style |= WS_EX_TOPMOST;
    }
    (style, ex_style)
}

fn native_dpi(hwnd: HWND) -> anyhow::Result<u32> {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    anyhow::ensure!(
        dpi > 0,
        "GetDpiForWindow returned no DPI for the native window"
    );
    Ok(dpi)
}

pub(crate) fn client_size(hwnd: HWND) -> anyhow::Result<(u32, u32)> {
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rect)? };
    Ok((
        u32::try_from(i64::from(rect.right) - i64::from(rect.left))?,
        u32::try_from(i64::from(rect.bottom) - i64::from(rect.top))?,
    ))
}

fn wide_null(value: &str) -> anyhow::Result<Vec<u16>> {
    let mut encoded = Vec::with_capacity(value.len() + 1);
    for unit in value.encode_utf16() {
        anyhow::ensure!(unit != 0, "native window titles cannot contain NUL");
        encoded.push(unit);
    }
    encoded.push(0);
    Ok(encoded)
}

#[cfg(test)]
mod tests;
