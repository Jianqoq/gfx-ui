# macOS windows and native Metal

Build one backend per executable. `metal` is forwarded by `gfx_components` and
`gallery`; it selects Tileink's native Metal renderer. The AppKit adapter owns the native window and Metal presentation.

The two libraries have no default features; Gallery selects Metal by default.
`cargo run --release -p gallery` therefore runs Metal. To select another backend,
use `--no-default-features --features dx12` or `vulkan` on Windows. Cargo
features are additive; enabling a second Gallery backend without disabling its
default is invalid. Standalone library commands need an explicit `--features metal`
(or another backend), while workspace commands inherit Gallery's selection.
The checked-in rust-analyzer configuration follows these defaults.

```sh
cargo run --release -p gallery --no-default-features --features metal
GFX_UI_AUTOMATION_TEST=1 MTL_DEBUG_LAYER=1 cargo run --release -p gallery --no-default-features --features metal
MTL_DEBUG_LAYER=1 cargo test --release -p gfx_ui --no-default-features --features metal,native-window-tests --test macos_window_backend
MTL_DEBUG_LAYER=1 cargo test --release -p gfx_ui --no-default-features --features metal rgba_to_bgra --lib -- --ignored --test-threads=1
cargo test --release -p gfx_ui -p gfx_components --no-default-features --features metal --lib -- --test-threads=1
```

The harness-free window acceptance target executes on the process main thread,
which AppKit requires. Its dedicated entry links the ordinary library with the opt-in
`native-window-tests` feature; only native acceptance fixtures and private inspection hooks
are enabled by that feature. It must never reuse `src/lib.rs` as an integration-test crate root:
a harness-free target strips `#[test]` functions but retains unit-module imports, causing hundreds
of false unused diagnostics in rust-analyzer and `cargo check --all-targets`. Splitting the entry
fixes that compilation boundary without suppressing warnings or disabling editor test analysis.
Ordinary unit tests still use libtest. The `cargo_targets` regression verifies distinct target
roots through Cargo metadata. Strict checks cover both ordinary and native feature sets:

```sh
cargo clippy --release -p gfx_ui --no-default-features --features metal --all-targets -- -D warnings
cargo clippy --release -p gfx_ui --no-default-features --features metal,native-window-tests --all-targets -- -D warnings
```

Do not run interactive window scenarios concurrently: native focus changes intentionally cancel gestures.
Set `GFX_UI_BACKEND_CAPTURE_DIR` to save acceptance screenshots; compare separate
Metal builds on the selected GPU. `GFX_UI_METAL_GPU` optionally pins a 16-digit
hexadecimal Metal registry ID; initialization logs the selected ID.

## Platform boundary

`src/window/macos` directly owns AppKit windows and pumps NSApplication events.
The ARC-managed Objective-C bridge implements NSWindowDelegate and NSTextInputClient;
Rust owns the event vocabulary, redraw epochs, scheduling and frame transactions.
A small C ABI separates platform objects from the shared UI. Window creation requires
main; native object operations marshal to main, and cross-thread wakeups post an
application event. Window registries hold weak references.

Native paint callbacks dispatch synchronously. A developer-supplied CAMetalLayer
is layer-hosted, so AppKit may stretch its old contents during live resize without
calling `drawRect`. `windowDidResize` therefore queues the new backing extent and
immediately paints before returning to AppKit's nested tracking loop. The outer
event pump also drains explicitly requested paints. Earlier queued input/resize events dispatch
before each paint. The queue is retained independently while dispatching, so closing
a window inside an input callback cannot invalidate the active event drain. A scoped callback borrow allows nested window creation; reentrant
callbacks queue instead of aliasing the active mutable UI transaction. Rust panics are
caught at the C boundary and resumed after the native pump returns. IME selection
ranges convert Cocoa UTF-16 offsets to the framework's UTF-8 byte offsets, and candidate
navigation stays with the input method while marked text exists.

AppKit resize does not guarantee the Windows resize/paint pairing. The adapter
explicitly requests paint and reads back the actual extent after `setContentSize`.
This fixes stalled resize transactions at the platform boundary. AppKit can round
odd backing extents to whole logical points; configure the GPU using the actual size.
Keyboard, modifiers, mouse, wheel, IME, focus, move, resize and close events enter the
shared event vocabulary. IME cancellation preserves the focused control's IME policy.
Custom title bars remain framework widgets. On macOS, `HIDE_TITLE_BAR` uses a titled
NSWindow with `FullSizeContentView`, hidden system title text and a transparent
title bar. AppKit retains the native red/yellow/green buttons, rounded window frame,
shadow and button hit testing. `WindowTitleBar` reserves 80 logical points on the
left and hides its framework-drawn right-side controls. Native chrome is not part
of Tileink's screenshot texture.

Only the framework-designated drag region requests title-bar dragging. Its originating
mouse event is retained across queued dispatch; double click calls `performZoom:` to
zoom/restore, while ordinary content double clicks do not zoom. Both drag and zoom
are deferred to the main queue until the Rust input transaction releases its mutable
UI borrow. Calling zoom inline kept the reentrancy guard active through AppKit's
animation, queueing resize paints until the animation ended and stretching old pixels.
Framework maximize/restore uses the same deferred boundary, checking the desired
state at execution time. Deferred actions hold a weak owner and skip closed windows. Native close goes
through the runner's close-request policy (and Devtools close path), not the custom
widget close handler. Native controls retain their AppKit accessibility, while the
framework content view publishes its semantic tree through AccessKit.

AppKit's normal screen constraint may shrink oversized titled windows, so the native
subclass preserves the entire proposed runtime frame. Reusing the default position
constraint snapped oversized windows back to the top after every drag. Only explicit
initial placement clamps the origin; subsequent moves preserve both position and size.

`WindowTitleBar` binds native appearance to its reactive background brightness via
`EventCtx::bind_native_window_dark_appearance`. The binding uses a weak window reference
and does not retain closed windows. This fixes inactive Dark Aqua controls rendering
white on a light application title bar even when the OS uses dark mode. Theme changes
update the native controls as well as the framework background; AppKit still owns
active/inactive button drawing and hit testing.
Pointer events convert window coordinates to top-left view coordinates,
then multiply by the backing scale. `convertPointToBacking` is unsuitable here: it
also applies CAMetalLayer's backing transform and can negate the flipped view's Y,
preventing hover/click hit testing. This fixes the native input boundary, rather than
special-casing Devtools buttons. `macos_appkit_input` tests real AppKit mouse events
on ordinary, custom, floating and non-resizable windows, before and after resize.

The AppKit content view installs AccessKit before the window is shown or becomes key.
VoiceOver activation requests a coherent frame when no snapshot
has been published; later successful frames publish incremental semantic updates.
Native actions return through the same UI event queue as Windows, and focus changes
update the adapter. The adapter is owned by the main-thread window registry and is
removed before AppKit closes the view, even if the last Rust window reference drops
on another thread. This fixes the missing macOS native accessibility bridge at its
root; it does not add a second widget hierarchy.

Initial size presence crosses the AppKit bridge explicitly. An omitted size selects the adapter's
native creation policy; an explicitly supplied zero extent is rejected. Size, DPR, and refresh
queries report invalid/unavailable values instead of inventing a backing pixel or 60 Hz timing.
Native regression probes pass `NULL` for an omitted size and a `GfxExtent` pointer for authored
physical pixels, matching the Rust creation boundary.
`SurfaceSizes` carries checked backing/logical extents to the renderer and accessibility adapter.
IME caret geometry is checked before crossing the bridge. These are permanent boundary fixes.

Logical native extents retain fractional points: a 13×7 backing client at 2× DPR is 6.5×3.5
points, and a positive 1×1 client at 4× DPR remains renderable. Layout and both viewport hooks
consume that fractional extent. Renderer, immediate/transition canvases and retained transactions
share `CanvasSurface` with the original physical dimensions; they never reconstruct backing
pixels through rounded logical integers. Offscreen captures retain their authored logical size
and outward-rounded physical allocation. This fixes the unit conversion at its source rather
than substituting a one-point minimum or treating a positive client as minimized.

The AppKit owner retains authored minimum dimensions in physical pixels and derives Cocoa point
limits from the current backing scale. Creation and each backing-properties change rebuild that
cache and enforce it against the client size. Keeping only the initial point minimum changed the
physical minimum after moving between displays with different DPR; the authoritative physical
record fixes that unit/lifecycle bug without a screen-specific workaround.

Initial placement runs after resolving the requested logical size and before the
UI/GPU reads its viewport. It changes only the origin, never the requested window
or content size. Windows that fit are centered in `visibleFrame` (excluding menu bar
and Dock), or retain a saved position if visible. Oversized windows align to the
visible area's left/top edge on the overflowing axes; excess width/height extends
right/down. Centering a temporary 640×480 window before resizing leaves the final
title bar above the screen; positioning after sizing fixes that root cause without
silently shrinking the application. Regression tests verify unchanged frame/content
sizes, offset screens and off-screen saved positions.

## Native chrome regression coverage

The AppKit regression executable compares every inactive native button pixel with an
independent, identically styled `NSWindow` in the requested Aqua/Dark Aqua appearance.
Native control colors belong to the OS: a fixed white-background brightness cutoff
incorrectly rejected valid Aqua controls (0.959 versus the former 0.95 cutoff). The
reference comparison fixes the test oracle, without changing production chrome or
loosening its contrast threshold. A negative control verifies that the two native
appearances actually paint differently, so blank captures or ignored appearance changes
cannot pass. Both transition directions and a repeated transition are covered, as are
oversized runtime frames retaining their requested origin and size. The window acceptance target
also checks reactive appearance updates and watcher removal. Component tests
keep theme bindings alive after the one-shot mount hook is consumed. These fix
the native appearance mismatch and drag-release constraint at their source;
buttons remain AppKit controls rather than custom-painted substitutes.

## GPU ownership

One host owns the device, queue, CAMetalLayer, persistent RGBA8Unorm target and frame
receipts. Tileink imports that same queue, so rendering, readback and presentation
remain ordered. The host uses a small fullscreen shader to convert the target to
BGRA8Unorm without blending or color grading. Tileink kernels use offline Metal
sources; only this host presentation shader compiles at initialization. Persistent
Metal binary archive caching is not implemented.
The imported persistent target requires `ShaderRead`, `ShaderWrite`, and `RenderTarget`
usage: Tileink's fine stage binds it as a Metal color attachment. Missing
`RenderTarget` caused gallery startup to fail when the first frame was submitted;
declaring the full usage set at allocation fixes the root cause.

Frame acquisition admits a resource slot and leases the persistent target; it does
not acquire a Core Animation drawable. Tileink prepares and submits its rendering
first, then the host requests a drawable so GPU execution can overlap drawable
backpressure. Dropping an aborted lease leaves acquisition and resizing legal.
The host retains the rendering receipt before requesting a drawable or allocating
presentation commands. A drawable timeout defers UI acknowledgment but keeps the
unpresented GPU work alive and counted against the slot bound, including across
target growth and shutdown. Retirement checks rendering completion and, when it
exists, the presentation command's completion. Pending damage is committed only
when presentation succeeds. This addresses the serialized display-wait root cause,
rather than disabling VSync or dropping submitted GPU ownership. This follows
Apple's [late drawable acquisition guidance](https://developer.apple.com/library/archive/documentation/3DDrawing/Conceptual/MTLBestPracticesGuide/Drawables.html).
The layer uses `presentsWithTransaction` so pixels and AppKit geometry commit together. Presentation commits its command buffer, waits until scheduled, then
calls the drawable's `present` on the UI thread; `presentDrawable` on the command
buffer would bypass that transaction. Normal frames do not wait for GPU completion;
only slot pressure, explicit readback and shutdown do. This fixes resize stretching
at the native repaint and compositor boundaries rather than scaling UI geometry.
The native regression test verifies each resize paints at the new backing size
without an outer event-pump tick, including independent width/height changes.
Unconfirmed GPU work retains its owners on terminal errors. Target capacity survives
shrinks, and command buffers retain old resources when growth replaces an allocation.

The layer defaults to alpha-capable output. `EventCtx::bind_native_opaque_content`
lets an application declare that every pixel of its complete presented viewport is
opaque. Bind the declaration to the same reactive source as the full-viewport
background; a translucent theme must revoke it. The binding uses a weak window
reference and does not change rendered alpha, offscreen capture or scene opacity.
The host applies changes immediately before drawable presentation in the same
Core Animation transaction as the new pixels. Abandoned or deferred frames must
not relabel the previously presented image. This removes unnecessary compositor
blending for genuinely opaque output; NSWindow opacity alone is insufficient.
Other backends currently return a no-op binding. Native regression coverage checks
default transparency, both transitions, aborted acquisition and independent alpha
capture through target growth/shrink.

CAMetalLayer supports two or three drawables, independently of the configured frame
slot count. Auto/VSync enable display synchronization; Immediate disables it. Explicit
Mailbox is rejected. Drawable unavailability defers the frame and does not commit
retained history. Configuration failure remains a terminal barrier shared with the
other native backends.

## Logical size APIs

`WindowConfig.width/height` and `min_width/min_height` retain physical-pixel semantics.
Use `logical_size: Some((width, height))` for an authored layout size; it must be
positive and cannot be combined with physical width/height. Conversion happens after
creating the hidden native window, when its backing scale is known.

Automation `resize` and `screenshot` also remain physical. `resize_logical` and
`screenshot_logical` convert on the UI thread using the current scale; screenshot
endpoints are rounded together to preserve adjacent region boundaries. Returned
sizes and images are physical. Invalid, zero or overflowing logical regions are
rejected. Gallery uses the logical APIs because semantic bounds are layout points;
this fixes its Retina viewport and crop mismatch without changing existing APIs.

The macOS release run also exposed nanosecond errors in Toggle/SplitPane duration
scaling: converting a Duration to f32 seconds lost precision before applying the
progress fraction. Scaling in f64 preserves the duration and keeps the existing
exact-duration regression tests portable; this changes the calculation, not the
expected results.

## Validation

Run release-mode library and component tests with the `metal` feature, then run the main-thread window acceptance target with Metal validation enabled. Check resize, capture, presentation, IME, and shutdown on the target hardware. Native VoiceOver, persistent Metal binary archives, and multi-monitor DPI transitions require separate hardware validation.

## Native Help menu

`EventCtx::bind_native_help_menu` presents application commands in the system Help menu.
Keep its binding alive to synchronize labels, enabled state, and checked state. Register the
commands at the application root first: AppKit emits command IDs and the regular command
router still enforces focus and modal boundaries. The API and binding type are available only on
macOS; another platform cannot receive a fabricated successful empty binding. Each window
owns its native menu; becoming key publishes it, inactive updates do not replace another
window's active menu, and window teardown removes its menu. This fixes title-bar Help living
inside custom chrome rather than the macOS system menu. Native label/checked/enabled binding
and Unicode ID translation are covered by existing native acceptance/input tests.

### Directional drawing cursors

`NwResize`/`SeResize`/`NwseResize` and `NeResize`/`SwResize`/`NeswResize` map to
separate native diagonal resize cursors. macOS 15+ uses AppKit's public frame-resize
cursor API; earlier macOS versions draw the corresponding scale-independent double
arrow. This fixes a platform mapping omission: the chart already supplied the correct
corner handle, but the backend reduced its cursor to the ordinary arrow. Axial resize,
replay selection and locked drawing semantics are unchanged.
