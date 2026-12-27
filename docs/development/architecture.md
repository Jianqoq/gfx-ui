# Architecture and Rendering

Core invariants for crate boundaries, frame transactions, and retained rendering.

Vulkan frame-slot admission polls copy, presentation, and Tileink rendering completion before
retiring a slot. A busy slot returns `FrameAttempt::Deferred`; WSI image acquisition also uses a
zero timeout. Both paths preserve pending resources and redraw demand for the scheduler's retry.
Ordinary frame admission must not wait for GPU/display progress on the window event thread:
Windows invokes painting inside its modal title-bar move loop, so a GPU wait stalls window
positioning too. Explicit reconfiguration, capture, and teardown still honor their completion
waits. Copy completion alone does not prove presentation or an unpresented rendering submission
has completed. This fixes the blocking admission root cause, without changing swapchain extent,
image count, or presentation mode.

DX12 follows the same admission contract: poll the host copy fence and any Tileink rendering
receipt before reusing a CPU frame slot. A removed device is an error, not a busy frame.
`Present` uses `DXGI_PRESENT_DO_NOT_WAIT`; `DXGI_ERROR_WAS_STILL_DRAWING` defers without
acknowledging UI damage. The copy has already been submitted, so its fence must still be signaled
and its resources retained even when DXGI does not accept the presentation. Deferred presentation
does not imply that the DXGI back-buffer index advanced. Allocation changes and teardown keep
their explicit drain requirements. These rules fix the same event-thread blocking root cause as Vulkan.

Native DX12 defaults to three swapchain buffers and three CPU/GPU resource slots. Its host fence
is signaled after `Present`, so a two-slot ring can revisit a slot whose presentation is still
pending and defer another refresh interval. The third slot permits bounded overlap without
blocking the event thread. An explicit `max_frames_in_flight` or buffer-count preference remains
unchanged; other backends retain their existing defaults. This fixes default pipeline starvation,
not GPU execution time. Regression coverage holds two host fences pending, verifies third-frame
admission with defaults, and verifies deferral with an explicit two-slot bound.
DX12 Auto uses interval-zero flip presentation to discard superseded queued frames without tearing.
Explicit VSync uses interval one. Only explicit Immediate
enables tearing and requires device support. Swapchain creation and resizing preserve the original
tearing capability flag independently of the per-present policy. Explicit Mailbox remains unsupported.

Native DX12 presents through DirectComposition into the same top-level HWND, with
`WS_EX_NOREDIRECTIONBITMAP`. The foreground visual uses an identity mapping and a source size
equal to the full swapchain capacity. Composition requires `DXGI_SCALING_STRETCH` in its descriptor;
the visual's natural pixel bounds, rather than the HWND extent, determine the displayed image size.
Do not reduce the source rectangle with `SetSourceSize`: that stretches foreground UI pixels.
The swapchain and host render target retain geometric capacity; logical viewport changes within it
do not drain frames or call `ResizeBuffers`. Growth or greater-than-threefold excess retires frame
slots and releases command-list references before replacing allocations. Host copies initialize
the entire destination with the current opaque background and copy only the logical viewport.

A separate one-texel solid background visual covers all supported client extents, including growth
past the old foreground capacity before a new frame is ready. It shares the device, queue and host
frame fence; it needs a clear/present only when its RGB color changes. Applications bind that color
through `EventCtx::bind_native_resize_background`; alpha is ignored and the default is black.
The binding retains the window weakly and other backends provide a no-op binding. GPU rendering still
owns scene painting. The complete composition tree, background swapchain and copy resources remain
alive until host retirement proves completion. See [DX12 presentation](dx12-presentation.md) for
ownership, background retry semantics, actual-desktop regression commands and performance evidence.

DX12 begins configuration by marking a pending join, allowing CPU-only layout to
overlap the preceding frame's GPU/display progress. `finish_configuration` publishes the logical
viewport before recording or acquisition, draining old frame slots only when allocation capacity
changes. A resize within capacity updates the existing target and composition bounds without
retiring the old frame slots.
A finish call without a pending begin only checks the failure latch: the renderer's
entry cleanup barrier must not start the next resize early.
The same join completes pending work after a caught layout panic. This changes
when retirement waits occur, not their completion or resource-ownership requirements.

Vulkan format enumeration reuses worker-owned, initialized output storage. Each configuration
still fetches the current formats from the driver; it never reuses prior capability values. A
warm query supplies the retained storage directly, avoiding a redundant count-only call that
can repeat expensive display discovery. `VK_INCOMPLETE` grows storage and retries; only the
freshly returned count is exposed after success. Empty results and errors cannot publish stale
formats. This removes duplicate native work without changing format preference, presentation
mode, image count, extent, or configuration ownership.

Native Vulkan surface capability queries run on one persistent worker, overlapping
CPU-only layout between `begin_configuration` and `finish_configuration`. The join remains a
mandatory barrier before recording, acquiring or presenting window work. Old swapchains stay
pinned by the host and in-flight frame slots throughout configuration. Host teardown joins the worker
before releasing that ownership; configuration errors and worker panics latch a terminal failure.
A fixed native extent that overtook the worker request is a typed `Deferred(Outdated)` preflight
result, not a configuration error. A zero fixed extent defers as `Occluded` until native exposure.
Both outcomes occur before swapchain creation/retirement and preserve the old chain, target and
history identity. The post-layout join propagates them before recording/acquiring/submitting;
a fresh viewport can configure successfully. Genuine query/allocation/creation failures keep the
terminal barrier. This fixes maximize/resize races permanently disabling painting and hit geometry.
Device/platform ownership uses `Arc` across the worker boundary, while Tileink context and target
state remain on the UI thread. Swapchain extent always equals the requested client extent.
This removes the native backend's serialized capability-query/layout work; it does not cache
capability values or change pixel mapping. Creation and destruction remain on the HWND thread:
Win32 Vulkan WSI calls can synchronously SendMessage, so waiting for them off-thread can deadlock.
Performance review measures the real application frame interval and separately observes the
remaining query join, swapchain creation, and target update on the UI thread. The overlapping
worker interval must not be added again to the frame tail. Current native diagnostics expose
actual rendering statistics; backend phase timing adapters have been removed.

Vulkan selects the presentation mode before querying capabilities2, so buffer-count and
mapping limits describe that mode. On an identity surface which supports maintenance1
`ONE_TO_ONE` and `MIN` gravity on both axes, swapchain creation explicitly requests that
pixel mapping. Requested image dimensions must also fit the mode's scaled-image limits.
Unsupported mapping keeps the default native path; neither path stretches application pixels
intentionally or changes the exact-extent allocation policy. This makes the compositor's resize
mapping explicit without retaining oversized presentation images. Native desktop regression
checks verify fixed pixel coordinates across an actual HWND resize and full newly presented
frames; render-target captures alone cannot validate compositor behavior. Win32 may fill newly
exposed pixels until the next present on either path.
See the [Vulkan mapping contract](https://docs.vulkan.org/refpages/latest/refpages/source/VkSwapchainPresentScalingCreateInfoKHR.html)
and [gravity semantics](https://docs.vulkan.org/refpages/latest/refpages/source/VkPresentGravityFlagBitsKHR.html).
`ONE_TO_ONE` guarantees pixel mapping, not cheap native allocation reuse. On the profiled
NVIDIA/Windows path, retaining a swapchain across changing HWND sizes caused graphics-allocation
destruction/creation and native presentation submission inside `vkQueuePresentKHR`. A stationary
size mismatch did not reproduce that cost; waiting for the copy fence or selecting Immediate did
not remove it. Explicit reconstruction moved work back into configuration. Do not equate an
unchanged Vulkan handle with unchanged driver resources, or optimize `Present` duration alone:
compare complete application frames, including the query/layout overlap and actual desktop pixels.


macOS uses a direct AppKit platform adapter with native Metal rendering. See [macOS and Metal](macos-metal.md) for queue ownership, main-thread event dispatch, drawable lifetime and logical-size invariants.

## Architecture Overview

| Crate | Responsibility |
|-------|----------------|
| `gfx_ui` | Core framework: element tree, `Widget` trait, layout (taffy), rendering, events, reactive `State` |
| `gfx_motion` | Independent, dependency-free animation algorithms, clock-injected playback, values and orchestration; no UI/OS dependency |
| `gfx_components` | Public component library, including the retained Terminal model/renderer; new `pub` APIs must be usable naturally by external consumers |
| `financial_chart_fixture` | Private, unpublished deterministic market-data fixture shared only by the Gallery and the public FinancialChart example |
| `indexed_market_simulation` | Private, UI-independent indexed random-walk kernel shared by chart demos and product-side simulated feeds |
| `gallery` | Native component-discovery application whose UI is composed only from public `gfx_ui` and `gfx_components` APIs; private fixtures may supply plain demo data |

**Dependency direction**: applications depend on `gfx_components`, which depends on `gfx_ui`;
`gfx_ui` depends on `gfx_motion`. The native `gfx_ui::motion` binding lives in the host so the
animation core cannot depend back on the UI. See [Motion](motion.md) for the migration contract.
Motion modifiers on one physical root retain independent logical/presentation IDs while forwarding
one Taffy identity. Layout projection uses the same transform-free native measurement as scroll;
authored placement and projection are distinct coordinate channels. Shared-layout groups are weak,
window-scoped resources. Lead changes and late measurements stabilize before paint through the
existing frame retry barrier, without advancing animation clocks or replaying command snapshots.
Runnable component demonstrations live in `gfx_components/examples`.
`financial_chart_fixture` and `indexed_market_simulation` have no UI dependency and are support
crates rather than public component APIs. Only Gallery and examples may depend on the fixture;
other simulated feeds may reuse the neutral indexed kernel without depending on demo-specific
OHLC or moving-average policy.

Built-in Devtools follows the same direction. `gfx_ui` owns only inspection state, target-window
input/overlay integration, typed overrides, and a type-erased detached-window host.
`gfx_components` link-registers the one concrete inspector window without a Cargo feature; its
title bar, independent ScrollAreas, property editor, and element VirtualTreeView remain ordinary
component-library composition. `AppRunner` discovers that registration on first activation and
attaches/routes the window only while it is open, while the application owns its lifecycle policy.
It may opt into startup visibility with `AppRunner::open_devtools_on_start` or send
`DevtoolsCommand::{Open, Close, Toggle}` from any application-defined menu, button, command palette,
or shortcut. The framework does not reserve a global hotkey. The core crate never depends back on
`gfx_components`.
Registering zero or more than one Devtools window is an activation-time configuration error rather
than an implicit fallback. Without activation, the runner creates no host/session and attaches no
target.

`gfx_components::terminal` depends only on the framework-facing component infrastructure and the
terminal emulation parser. It parses output on the UI thread, exposes a cloneable
byte-input/resize boundary, and paints contiguous style runs into one cached retained scene. It
must not own a platform shell or process. Application hosts own those resources and forward
process output through their application message loop; this keeps the
public component usable with a PTY, remote session, or deterministic test transport without
creating one widget per terminal cell. Parsing also owns terminal protocol responses:
device-status and cursor-position queries are recognized across arbitrary output chunk boundaries
and answered through the same byte-input boundary at the cursor position where the query occurred.
A host must not duplicate this handshake logic. Query detection uses the existing `vt100` parser's
CSI callbacks, so UTF-8 framing, control-string payloads, cancellation and numeric parameters share
one grammar with screen updates. A raw-byte shadow scanner previously sent unsolicited replies for
ordinary Unicode text and OSC/DCS data and failed to recognize valid zero-padded parameters.
Callback replies are buffered until the parser-state borrow ends, then sent through the host sink;
this fixes the underlying protocol framing rather than adding another scanning state machine. The retained terminal surface owns its text
interaction as well as its paint: it uses the Text cursor, captures keyboard input only while
focused, releases capture on blur, maps pointer drags to clamped grid-cell selections, and paints
that selection inside the same cached scene. `Ctrl+Shift+C`/`Ctrl+Insert` copy selected visible
cells, while `Ctrl+Shift+V`/`Shift+Insert` paste through the terminal input boundary; ordinary
`Ctrl+C` remains the terminal interrupt byte. Its retained cursor participates in the window's
shared caret timer and is painted only while the terminal owns focus and the current blink phase is
visible. Standard C0 aliases such as `Ctrl+Space`, `Ctrl+2` through `Ctrl+8`, and Meta-Control
combinations preserve their terminal byte sequences. Clipboard paste reads the parser's bracketed
paste mode and emits `CSI 200~`/`CSI 201~` only when the terminal requested it; IME commit remains
ordinary text input. Runtime `TerminalViewStyle` changes are shared with already-mounted pointer and wheel
handlers; paint, grid resize, selection coordinates, and scroll increments must never observe
different metric revisions. `setup_styles` and the fallible `view_style` setter reject invalid or
non-finite metrics before storing them; a rejected update preserves the current configuration.
Layout, pointer math and retained drawing share that validated configuration.

`TerminalModel::try_new` and `resize` reject zero rows/columns before creating/mutating a parser
or calling a backend. Viewport grid arithmetic uses f64 and rejects unrepresentable protocol
dimensions instead of saturating to `u16::MAX`. A positive usable viewport has at least one
possibly clipped cell; hidden or padding-only viewports preserve the previous transcript/grid.
These are explicit terminal semantics, rather than substitutes for malformed numeric input.
Grid counting widens content arithmetic but rounds the quotient to the native f32 layout domain
before flooring it. A full-cell viewport such as 100 columns at 7.8px therefore keeps all 100 cells,
while the immediately smaller representable viewport remains smaller. No arbitrary epsilon or
unit-sized tolerance changes that boundary; unrepresentable protocol dimensions still fail.

Changing `TerminalPalette` updates both the cached terminal content and the Rect surface that
supplies the default cell background. A
block cursor covers the complete occupied cell width and repaints its glyph with
`cursor_foreground`; painting only the cursor background beneath the normal foreground can make
the character unreadable. Session switches
invalidate paint without requiring another Taffy pass, so paint also synchronizes the selected
screen to the mounted viewport grid. Only an accepted resize commits the View's synchronized-grid
cache. A failed resize propagates through the normal frame error path, preserves the previous grid,
and remains retryable by the next layout/paint request even when the backend and desired size are
unchanged. Caching failed attempts previously hid transient failures permanently; this fixes the
success contract instead of suppressing repeated diagnostics. Replacing `TerminalInput` advances
the input generation and invalidates the mounted view, so the new backend receives the current grid
even when its dimensions did not change. Parser size and backend-size synchronization are separate
state: equality with the parser is an early exit only after the current input generation has
accepted that size.

`TerminalModel::set_input` takes an `Option<TerminalInput>`: `None` is a display-only session,
while `Some` owns both required byte and resize callbacks. There is no disconnected sink that
pretends writes succeeded. Display-only output and local grid resize remain valid; submitting
nonempty input or answering a VT query without a backend returns `NotConnected`. Empty submissions
perform no I/O and preserve selection/scrollback; they do not emit bracketed-paste markers or a
Meta Escape byte. Replacing or disconnecting the backend advances the input generation so mounted
views revisit grid synchronization.

`feed` and `set_wrap_mode` return query-reply errors instead of only logging them. Parsing, a flushed
word, the chosen wrap policy, and the revision are already committed when that error is returned;
hosts must handle the transport error without replaying those output bytes. The model does not retry
or duplicate failed replies. Keyboard, paste, IME and clipboard failures propagate through the
ordinary event error path. A rejected input preserves selection and scrollback; only a successful
submission clears selection and follows live output. Input transport and keyboard/IME policy are
separate from the View's caret/redraw hooks so this contract can be exercised without a native window.

`TerminalWrapMode::Cell` remains the default because an interactive VT stream owns exact cursor and
auto-wrap semantics. `TerminalWrapMode::Word` is an explicit flowed-output policy for line-oriented
logs: it buffers only the incomplete trailing word across `feed` calls, measures Unicode terminal
cell width while treating SGR/OSC sequences as zero-width, moves a fitting word before the parser
can split it, and falls back to ordinary cell wrapping for a word wider than the grid. The model
does not retain an unbounded raw transcript. A host that promises resize reflow owns a bounded
transcript and replays it after resizing, keeping process/session storage outside the component.

Application-message dispatch drains the finite queue snapshot present when each typed handler
begins. Messages produced concurrently or reentrantly remain for the next event-loop turn; the
dispatch cycle reopens the coalesced wake gate before taking snapshots, so deferred work is already
woken. Message channels are unbounded, so `send` is the sole delivery API; a redundant `try_send`
path has no distinct backpressure semantics. Missing registration reports `MessageTypeNotRegistered`
instead of dropping the message and returning success. A private typed channel registry derives
its keys from inserted channel types, eliminating recoverable mismatched-type branches.
Draining until a channel happens to become empty is invalid because a continuous producer
such as terminal output can otherwise prevent the UI thread from returning to input or rendering.

Application-owned `resource::AsyncResource<T>` uses that same typed message boundary, with one
background task per request. Background results publish state only through UI-thread `apply`. An opaque
owner identity and fresh request identity reject stale results without a global owner registry;
executor cancellation is checked again at acceptance to cover already-queued results. Selectors
retain state but not the request owner, so they do not prevent last-owner cancellation. This is
core application infrastructure, independent of component composition and the declarative
resource runtime. See [asynchronous resources](async-resources.md).

Each `WindowState` owns a fresh child cancellation scope of the executor passed to `Window::open`.
Its destructor cancels that scope before dropping UI/platform fields, covering close, direct
owner destruction and initialization/frame errors. Native input, accessibility, mounted/layout
callbacks, registered window tasks and automation all use this stored scope. Frame transactions
and visitors do not accept a caller-supplied executor that could bypass the ownership boundary.
Application message handlers keep the application executor, and Devtools uses the same ordinary
window invariant without constructing a separate root executor. See
[window task scopes](window-task-scopes.md).

The workspace `gallery` crate is the integrated visual catalog. It must remain an application
consumer: gallery-specific navigation, preview state, tokens, and automation belong in that crate,
not in either public library. Every gallery route must render a real, interactive specimen through
the public component API; focused standalone examples under `gfx_components/examples` may retain
deeper automation and stress scenarios, but must not replace the integrated gallery page with a
command placeholder. This boundary exists so visual discovery can grow without tailoring public
APIs to gallery internals. It is the intended architecture, not a temporary compatibility
workaround.

Gallery pages reserve their headings for the component name and description; they do not insert a
redundant `LIVE PREVIEW` label above the mounted specimen. The inspector presents behavior and
keyboard guidance without a separate integration card. Its shared source link resolves the active
component to the public repository and delegates activation to the operating system's default web
browser instead of copying a snippet to the clipboard.

### Rendering dependency ownership

The `dx12`, `vulkan`, and `metal` Cargo features are mutually exclusive. Exactly one must be enabled; the compiler rejects missing or conflicting selections, including conflicts introduced by Cargo feature unification. The `gfx_ui` and `gfx_components` libraries have no defaults, and applications forward one matching backend feature. Gallery defaults to Metal on macOS; Windows builds select `--no-default-features --features dx12` or `vulkan`. `RenderConfig` controls presentation rather than backend selection.

The build validator rejects unsupported native platforms before library compilation. Common native
render interfaces are unconditional; only backend-specific implementations need feature gates.
Examples and Gallery choose the supported platform's font explicitly, with no unreachable generic
font branch for an unsupported OS. These rules remove obsolete paths rather than emulate support.

Native Vulkan renders and copies on the first graphics/compute queue, and presents on the
second queue of that same family when available. A one-queue family uses its first queue for
both roles. Separating these submission roles improved paused resize on the profiled Windows
driver; distinct logical queues do not guarantee independent hardware engines or a speedup.
Vulkan presentation completion is not a barrier to later queue commands. The copy's
per-image semaphore still orders presentation, and presentation fences still gate resource
retirement. Both queues share the family, so exclusive swapchain images require no ownership
transfers. WSI calls remain on the HWND thread; this changes neither image/slot counts nor
exact-extent swapchain recreation.

Native Vulkan enables maintenance1 deferred swapchain image allocation and passes
the previous live handle as oldSwapchain. Each submitted frame slot pins its exact
swapchain and source allocation until both copy and presentation fences complete.
Resize does not drain the device or frame ring; slot reuse and shutdown wait only
for tracked work. Failed reconfiguration remains terminal because oldSwapchain may
already be retired even if new swapchain creation fails. Capabilities and extent
are queried fresh; images are copied only after acquisition.

Native Vulkan `PresentMode::Auto` prefers supported MAILBOX presentation, falling back to FIFO.
Both synchronize display updates; MAILBOX replaces a pending obsolete image with the newest one
instead of preserving a FIFO backlog. This addresses the observed driver-side swapchain creation
stalls during continuous resize. Explicit VSync remains FIFO, and explicit Immediate/Mailbox
still require their requested mode. No extent, image-count preference or frame-slot bound changes.
Accepted presentation intervals measure application progress, not physical scanout FPS: MAILBOX
can replace queued images before display. Pixel tests and validation must cover resize and
retirement independently of the performance measurements.

All backends share offscreen target capacity growth/release rules. Logical viewport
bounds remain exact: native rendering writes only that rectangle and host presentation
copies only those pixels. Native DX12 still waits for in-flight frames before
ResizeBuffers, but resets existing command lists and reuses target capacity.

### Application lifecycle

`App` owns both application initialization and window visitation. Its generic associated
`Args<'a>` type is the initialization boundary: `AppRunner::run(args)` creates the platform event
loop and async executor, then forwards `args` exactly once to `App::init`. Applications may pass
borrowed window/component configuration through this boundary without allocation or type erasure.
There is no separate initialization trait; keeping the lifecycle in one trait prevents runner
bounds and application implementations from drifting apart. `#[app(hierarchy: root, args: T)]`
generates that implementation: `T` is the user-declared runner argument type and initialization
forwards it only to the hierarchy's root window, so it must match that root widget's
`WidgetInit::Args`. Descendant windows receive their own arguments when the application explicitly
opens them.

### Frame transaction boundaries

The window `Gpu` owner is a struct containing the concrete host selected by the
mutually exclusive `dx12`, `vulkan`, or `metal` feature. Its methods are compiled
from the selected implementation; backend selection uses neither an enum nor
dynamic dispatch, and the host is stored inline. Native implementations share
their configuration and capture flow while keeping API-specific host ownership.
`Frame`, `CaptureTarget`, `Readback`, and `FrameRenderer` follow the same rule:
their concrete fields are selected at compile time, not by backend enum variants.
Tileink's `NativeTargetState.state` likewise exposes the feature-selected concrete
resource state directly when passing accepted outgoing state to the next frame.
Enums remain for actual choices within one build: immediate versus retained scenes,
and native window target/submission versus owned capture target/submission.

One window frame is coordinated by `FrameCoordinator`. Each renderer attempt returns
`FrameAttempt::Complete`, `FrameAttempt::Deferred(FrameDeferReason)`, or
`FrameAttempt::Retry(FrameRetryReason)`; only the coordinator owns the 64-attempt bound, animation
advancement, abort cleanup, and stalled-frame latch. Native redraws, automation renders, and
screenshots all enter through that same transaction. The renderer input is grouped in
`RendererFrame` and proceeds through layout/hooks, scene recording, GPU submission, and
presentation. Focus dispatch is a hard barrier between layout and recording.

Viewport and swapchain resize requests validate their physical extent before publishing any size
or DPI state, and coalesce until the next renderer attempt. That attempt begins configuration
immediately before CPU-only layout and joins it before recording, texture acquisition, or GPU
submission, including layout errors and retries. Native Vulkan overlaps only capability
queries with layout, then creates its swapchain on the HWND thread; DX12 configures inline
at the post-layout join, while Metal configures inline at begin
to preserve their native presentation contracts. Genuine configuration failure remains a terminal barrier for that
renderer on subsequent attempts; recoverable native-extent preflight deferrals use the frame protocol. Every rendering entry, including offscreen capture, retires any
configuration left by a caught layout panic and checks that failure barrier before GPU access.
No worker owns widget state or acquires/presents a surface texture.

`SurfaceSizes` owns a checked physical extent, derived logical extent, and positive finite DPR.
Its fields are private; `from_physical`/`from_native` return `Result`, and consumers use
`physical()`, `logical()`, and `scale_factor()`. Empty native clients remain empty and cannot enter
GPU configuration. Layout, input, native accessibility, and internal painters consume this same
contract without inventing a 1× scale or a one-pixel surface. Native geometry/DPI lookup errors
propagate through frame, event, or automation results. This fixes the invalid-state boundary,
rather than repairing contradictory dimensions independently at each consumer.

Native resize returns `Result<NativeResize>`: `Applied` carries the actual client extent, while
Win32 `Pending` carries the identity of a queued owner-thread sizing transaction. Native end and
successful presentation of its final client extent are separate acknowledgements; intermediate
`WM_SIZE` messages cannot complete that transaction. Failure cannot start an automation wait.
The renderer's existing presentation timestamp and viewport are the single source of the last
accepted extent; window state does not duplicate that acknowledgement. The initialized viewport
is a sizing sentinel until the first GPU presentation, while failures in later readback, hover or
accessibility publication cannot erase a presentation that already happened.
Native window and request identities use checked allocation: exhaustion is an error, never a
wrapped identifier that can accept a retired message. Initial native size presence crosses the AppKit
ABI explicitly; a provided zero extent is invalid. Public `WindowConfig` physical dimensions
must both be positive or both omitted as zero, and logical/physical authoring stays exclusive.
Renderer teardown joins the worker before releasing GPU resources and the native window. This
removes the serial configure/layout bottleneck rather than deferring an unacknowledged resize or
moving presentation off-thread. Persistent layout listeners stay in their owner registry during dispatch, including failures.
Each notification shares an immutable callback snapshot; registrations made during that notification
become eligible on the next one. Removing owner behavior invalidates old snapshots immediately,
including removal/re-registration at the same ElementId. No saved map or callback vector is restored
over live registrations. Mount and after-visible listeners mark each invocation before calling it
and retire only invoked records; unready and unreached listeners remain registered. After-visible
readiness requires committed position data and clean, visible ancestry, so a late registration does
not depend on another geometry change. High-level one-shot registration requests the next frame.
These changes fix callback loss/resurrection and one-shot readiness at the ownership boundary.

`Deferred` means surface preflight or acquisition produced no present (`Timeout`, `Occluded`, or `Outdated`),
not that the logical transaction completed. It preserves the reactive invalidation, aborts
recorded temporary state, and must not acknowledge a resize, complete a pending redraw epoch,
publish accessibility, or record FPS timing. Timeout retries use the frame scheduler;
occlusion waits for the next native expose instead of repeatedly invalidating an unavailable
surface. Outdated acquisition reconfigures the current surface and then uses the frame scheduler;
it is a recoverable native-surface transition rather than a widget error.

The Windows refresh scheduler caches the current display mode per window's monitor identity.
Resize and move check the owning monitor without enumerating its display settings again while that
identity is unchanged. `WM_DISPLAYCHANGE` advances a native invalidation generation and refreshes the
scheduler even without a resize, including inside a native modal loop. The generation avoids taking
the query's cache lock from a reentrant Win32 callback. A monitor change or generation change forces
a new query. Failed/invalid queries return an error without caching invented timing; a later valid
query can recover. Win32's hardware-default mode flags 0/1 and an unavailable AppKit screen rate
are not frequencies. The scheduler requires a finite positive rate with a representable nonzero
interval, and retains only the interval rather than a second mutable frequency value.
`EnumDisplaySettingsW` receives the selected monitor's device name, never the implicit primary
display. This removes redundant driver calls during resize and fixes scheduling on secondary displays.

Win32 creation requires per-monitor V2 awareness, accepting an embedding host that already
provides it. A V1 retry would change the shared coordinate contract and has been removed.
Native callbacks queue typed `NativeFailure` events instead of unwinding through the ABI or
using zero-initialized failed query output. The original error chain survives dispatch. Each
WNDPROC call retains its `WindowDispatch` Arc: an inline resize callback may close the window
before the same native callback sends its paired redraw. These repair native error and lifetime
ownership at their source. Caption subclass installation, client/DPI/monitor queries, DPI sizing,
keyboard-state reads, and IMM operations follow this boundary. IMM's no-context/not-ready states
remain genuine absences; malformed text/counts/cursor boundaries and other IMM failures are errors.
Context release still runs after a failed IMM operation and preserves both causes.

Window dragging uses only the OS move-loop request. The unused per-pointer coordinate emulation,
its public start/move/end helpers, retained origin coordinates, and redundant dragging flag have
been removed. Scene owns one cancelable pending native request; pointer/capture/focus cleanup
retires that request through the same state. This removes the obsolete implementation rather
than keeping an alternate window-position algorithm behind the native path.

The native loop accepts at most one queued user event before draining the platform events it
produced. A resize action can synchronously emit `WM_SIZE`, move, surface, and redraw consequences;
processing another user action first would repeatedly mutate the HWND against stale UI state.
While `DefWindowProc` owns its nested move/size loop, the event proxy additionally posts a wake to
the active controller HWND because that native loop does not dispatch the normal thread-only wake.
The modal wake processes at most one queued application event, then runs the ordinary idle
scheduler. Refresh-paced redraw, animation, and caret work share one application-wide earliest
deadline. While the native loop is active, a dedicated worker waits on a high-resolution one-shot
waitable timer and posts one typed deadline wake to its controller HWND. It arms 1 ms early to cover
worker-to-window dispatch latency; only that typed wake applies the matching frame-deadline
headroom. There is no periodic resize polling and no frame is produced without reactive, animation,
caret, drag, or resize work. Exiting move/size cancels the pending deadline and stale HWND wakes are
ignored.
Both Windows event-loop paths create high-resolution timers through the same factory with a
null name pointer. Windows rejects an empty timer name with an invalid-parameter error when the
high-resolution flag is set. Correcting the name fixes native creation without changing pacing
or introducing polling.
High-resolution creation is required; native creation/setup/wait/reset/cancel/shutdown failures
preserve their cause at the event boundary. A native API regression checks creation and verifies
that the ordinary and modal timers are independent auto-reset objects. See Microsoft's
[timer creation contract](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw).
Within a drained batch, a native redraw is rendered only when reactive work or a viewport/swapchain
resize is pending. An explicit public redraw is always new work. Stale native paint events with no
such evidence are acknowledged without presenting a duplicate frame. Native paint requests carry a
monotonic epoch through `WM_PAINT` and the platform event into the frame trace. A successful frame
clears only a still-pending epoch that existed when its transaction began, so it can supersede an
older queued paint without erasing a new request raised during layout or recording.

Surface-deferred automation remains runner-owned pending work. The original action and completion
stay at the head of a per-window FIFO until a successful scheduled presentation; semantic actions
must not inspect the previous snapshot, screenshots must not return old pixels, and later actions
must not overtake the deferred action. A deferred `RenderFrame` is completed by that successful
presentation itself, while actions that require an output are resumed afterward.

Once layout and focus have stabilized, the recording barrier consumes the shared reactive redraw
bit raised while preparing that frame. Components may reapply derived styles during layout, so
carrying that preparation bit past the barrier would turn an otherwise static window into a
refresh-rate redraw loop. Invalidations raised while recording are preserved through commit because
they may affect content that was already recorded and therefore require a following frame.
The Scene also maintains an exact count of submitted dynamic batches that have not entered a safe
phase. The barrier preserves redraw while this count is non-zero: a completion or pre-layout
callback submitted after the current snapshot began is deliberately ineligible until the next
snapshot and must not lose its only scheduled frame. Draining a batch or dropping its host retires
that count exactly once.
Each successful submission also advances a checked Scene generation. Together, generation and
pending count form the pending-work stamp. FrameCoordinator clears the redraw it is servicing before
each attempt; if a terminal error prevents traversal from reaching a queued host, its abort exit
reasserts redraw only once for each distinct stamp. Consuming one of several hosts changes the
count, while consuming and replacing a batch in a completion callback changes the generation, so
both forms of progress receive one further attempt. The same permanent error against an unchanged
queue receives no second automatic wake and cannot create a native redraw/log hot loop. Complete or
deferred transactions clear the guard. This applies to native frames, automation screenshots, and
the shared offscreen-capture transaction. Submission-generation overflow rejects atomically before
IDs or counts enter the queue. The bounded `FrameDidNotStabilize` exit remains intentionally
different: it keeps the stalled latch and consumes the signal.

`Widget::render`, portal passes, drag previews and their erased dynamic adapters use
`Recording<T> = ControlFlow<RecordingStop, T>`. `Continue` completes recording;
`Break(Retry(reason))` stops expected preparation work and `Break(Error(error))` retains an actual
failure. Ordinary fallible paint operations enter this protocol with `RecordingResultExt::recording`.
Parent traversals propagate the stop immediately with `?`; presentation scopes restore their state
for both stops. The renderer maps this outcome directly into `FrameAttempt` before coordination.
There is no retry variant in `AppError` and no compatibility converter for an older render signature.
This replaces the actual mixed retry/error protocol while preserving the coordinator's explicit
stabilization bound and stalled-frame latch.

Binding delays are deadlines, not continuous visual work. Delayed animations remain logically
running for automation idleness, but the window event loop sleeps until the earliest delay expires;
only animations past their delay request refresh-paced frames. Cancelling a delayed animation must
remove both its running count and its pending wake deadline.
Cancelling a reusable `gfx_ui::motion::binding` binding clears its elapsed/repeat/direction timeline while preserving
the caller-owned displayed value. Retargeting code can then install keyframes from that value and
start at time zero without inheriting a previous reverse or pause offset.
Those bindings now delegate time control to `gfx_motion::Playback`; they preserve the existing
freeze-on-cancel contract. Direct Motion cancellation rewinds, and driver `retire` freezes output
while releasing resources. Both paths share one frame timestamp and one native idle schedule.

### Dynamic widget ownership and mutation transactions

Runtime-heterogeneous widgets remain owned by an explicit `DynSlot` or `DynChildren` host inside the
ordinary window tree. Static generated hierarchies remain supported and are not silently converted
to dynamic dispatch. Dynamic public APIs are generic over concrete widget types; a sealed internal
adapter erases storage and traversal only after type-checked construction. Applications cannot
implement that adapter, obtain raw framework vtables, or traverse a live widget tree directly.

A host handle submits explicit identity-based mutations. The framework applies them only at a
controlled UI-thread safe point before a traversal can observe the result. `DynMutationTicket`
completion means that mutation or its atomic mutation batch committed or failed; presentation
requires the ordinary frame/automation completion boundary. One batch is ordered and all-or-none,
so layout, rendering, hit testing, semantics, Devtools, and event dispatch cannot observe a partial
tree within that host. A nested host submission made while preparing a candidate is a separate
transaction after the safe-phase snapshot and is deferred; nested-host atomicity is not
whole-subtree atomic visibility. Queued factories and setup callbacks must own their captured
inputs and be `'static`; borrowed `WidgetInit::Args` are valid only for synchronous construction and
are never retained in the queue.
Queue handles, batches, and tickets are UI-thread-local, while their cloneable
`DynMutationError` summaries are `Send + Sync`. A successful structural commit reasserts redraw
before post-commit cleanup so a routed cleanup failure cannot strand the published topology.
Submission increments the Scene's pending-batch count and safe-phase dequeue decrements it; batches
stamped with the current snapshot remain counted so the recording barrier preserves the next-frame
wake-up instead of leaving their tickets permanently `Pending`.

Candidate preparation is pure with respect to the committed application. Factories/setup closures
may configure only the unpublished candidate and framework resources owned by its candidate Element
IDs. They must not capture and mutate committed widgets, use unrelated Element IDs, change shared
application/native state or the global keymap, perform I/O, or publish external effects. The
low-level parts of `BuildContext` outside candidate ownership are non-rollback escape hatches, not
transactional APIs. External effects belong after a `Committed` ticket. Rejection preserves the old
topology and candidate-owned framework stores; it cannot undo side effects from a closure that
violates this contract.

`DynChildren::foreground_child` is an opt-in presentation binding. One live child paints last and
hits first; structural layout order, semantics, Tab order, identity and the sparse portal pass stay
unchanged. Missing/foreign/retired IDs restore authored paint order. Changes request redraw without
layout invalidation or rebuilding child content. Hosts without the binding keep the original direct
render loop. Rebinding/removal retires even callbacks copied by a previous source notification.

`child_order_snapshot` is a separate opt-in read-only projection of authoritative committed child
IDs. It publishes after structural commit and before child preparation, never on a queued
reservation, rejected candidate, or foreground change; retirement publishes an empty list. This lets
external native containers apply first/last-child styles in the initial layout without maintaining a
second structural graph or allowing a one-frame unstyled insertion. Unobserved hosts allocate no
projection/list. Observers consume the supplied snapshot and may publish model/style cells; they
must not borrow or mutate live widgets from inside the callback.

The host owns a real Element/Taffy root and each mounted concrete `Widget::root()` is its direct
layout child. The internal adapter introduces no extra layout or semantic node, while the host root
remains the real ancestor for visibility, transforms, clipping, hit paths, and bubbling. Successful
removal uses the normal lifecycle exactly once so layout caches, retained content, focus, pointer
capture, drag/drop, commands, animation registrations, event hooks, tracing, and accessibility all
retire through the same paths as static children.
Layout liveness is tracked by an authoritative `LayoutTree` membership set; stale Taffy SlotMap keys
must never be probed to infer whether removal is safe. The raw Taffy table is private; immutable
`LayoutNode` borrows share one liveness check, and all mutations preserve acyclic, bidirectional
parent/child relations. Candidate commit validates ownership and mounted roots against that same
tree instead of maintaining a second ancestry graph or unreachable topology-restoration paths.
Dynamic retirement snapshots the current
live subtree before concrete teardown, unions it with original-only candidate IDs, and cleans the
reverse order. This covers both already-consumed initial removals and descendants added after mount,
even when concrete teardown fails partway through.

Dynamic hosts are overflow-visible by default. `DynSlot::clip_children(true)` and
`DynChildren::clip_children(true)` make the real host root own one rectangular retained clip for the
ordinary child pass; they do not insert a wrapper. The root renders before that clip, non-finite or
empty host extents suppress the clipped child pass, and clip closure remains failure-total when
child rendering fails. A finite collapsed host transform has an empty ordinary clip. Non-finite
geometry or an unrepresentable noncollapsed inverse is an `InvalidTransform` frame error, matching
static clips. Ordinary hit testing first intersects an inherited clip, then requires
the host box and passes the host clip to descendants. The same setting publishes
`semantic_clips_children(true)`. Portal passes and a child replayed as a frontmost drag preview
escape the host clip, matching generated static component semantics.

### Offscreen widget capture

`Window::capture_widget` renders a complete widget tree without presenting a native window. A
capture builds independent Taffy, Scene, event, command, animation, Tileink renderer, text-context,
and glyph-raster-cache state at the requested logical extent. It shares the owning window's font system, creates an independent native renderer, records an immediate scene into a temporary RGBA texture, reads it back, and then releases all capture-only state.

The visible root, its layout and transforms, its retained scene, and the native surface are never
changed. Capture recording itself may prepare cached widget scenes and glyphs, so it must never use
the live renderer, Tileink text context, or Swash cache even if the final destination is a separate
texture. No capture tree, renderer, or GPU target exists between requests, so the feature has no
steady-state frame or memory cost. Product code must not emulate full-content capture by moving the
visible tree and stitching window screenshots.

---

## Documentation website

The documentation site's theme is a persisted browser preference. Only an absent stored value
selects the system theme; malformed values and storage/media access failures are explicit read
errors with a retry action. A write publishes to theme subscribers only after storage accepts it.
Failed writes report the error and preserve the previously persisted theme, never a volatile
replacement. External-store snapshots cache actual reads for React's stable snapshot contract.

## Retained Rendering

Native target replacement validates its next history identity before allocating, resizing a
swapchain or publishing extent/resource state. The final u64 identity is valid; exhaustion is a
terminal configuration error, never a panic or wrapped identity. Reconfiguration within retained
capacity does not consume a new identity. This preserves both resource ownership and identity
uniqueness at the allocation boundary.

Vulkan diagnostic callback text is copied during the native call. The descriptor subscribes only
to general, validation, and performance errors; their text is non-null UTF-8 under the Vulkan
contract. Address-binding events are not subscribed, so their optional-text path is not part of this
capture. The messenger/instance are destroyed before their Arc-owned
capture state. Lock poison is a terminal validation error reported by the host check; the callback
neither recovers guarded data nor unwinds through FFI, and returns the specified `VK_FALSE`.

Windows with `WindowFlags::RETAIN` use one persistent Tileink `RetainedScene`. A cached widget
scene is installed under its stable `ElementId` and only content, position, hierarchy, or painter
order changes are committed. Hidden or removed widgets disappear automatically when they are not
recorded by the next successful UI traversal.

The first successfully presented frame after a native viewport extent or scale change records a
normal immediate `Canvas`. A resize already invalidates the complete output, so updating Tileink's
persistent materializer for a surface state that another resize may immediately replace is wasted
work. The retained graph is left untouched during that transition frame. The first frame presented
at an unchanged viewport outside the native size/move gesture resumes retained recording and
reconciles the complete authoritative widget traversal, including content, hierarchy, visibility, and the final surface size. Failed,
retried, timed-out, or occluded frames do not advance the last-presented viewport marker.
Transition frames use a dedicated Tileink renderer and text context. Immediate scene uploads must
not overwrite the partial GPU-buffer state owned by the retained renderer that resumes afterward.
The rendering mode owns its complete resources: immediate windows keep one renderer, text context
and Canvas; retained windows additionally own the transition renderer, text context and Canvas
alongside their persistent graph. The Canvas remains in its mode across retries, deferred
presentation and retained submissions, and is reset with `Canvas::reset_for_surface` before
recording. This retains vector capacity without transferring optional scene state between stages.
Recorded source and the last successful GPU submission carry separate source identities.
A new recording cannot relabel the statistics of earlier submitted GPU work.
Offscreen capture uses its own immediate Canvas and mutable caches through the shared recording
routine; it never temporarily changes the window mode or FPS/profile settings. These ownership
rules fix the invalid resource combinations at their source rather than recovering from missing
resources during submission.

The native renderer supplies incremental work/transfer/output statistics but has no stage-timing
producer. The diagnostic panel reports that limitation explicitly; there is no sampling clock,
timestamp readback state, empty polling method, or placeholder stage table. Native shader/cache
ownership remains in Tileink; the UI has no constant-zero pipeline epoch or empty cache-save call.
Metal's required native close runs before renderer fields are released. These changes remove the
obsolete backend adapter paths rather than simulating supported profiling through default data.

Widget `CachedScene` rebuilds follow the same allocation rule without violating retained
immutability. Rebuilds with infallible paint callbacks reset their current Canvas in place only while its `Rc` is
uniquely owned; a shared Canvas is live retained state and must be replaced transactionally.
Fallible SVG/icon recording uses a separate reusable builder Canvas so an error preserves the last
valid leaf. Successful replacement recovers a uniquely owned previous Canvas as the next builder
instead of allocating on every dirty frame.
Canvas extent conversion preserves logical zero and rejects non-finite, negative or overflowing
sizes before resetting a canvas or invoking a painter. Appending requires a prepared cache at the
current renderer scale; an empty prepared leaf contributes no paint, while a missing/stale
recording is an error. This fixes silent geometry substitution and omitted cache contributions.
Icon lines and triangles use Tileink's fixed-vertex pixel fitter; the same edge shifts and stroke
phase rules serve paths and typed primitives. Circles/stars fit width directly. This removes
temporary path allocation and impossible topology recovery while preserving glyph geometry.

Primitive classification and distance math preserve coordinate scale. Positive short lines, dash
gaps, arc sweeps and rounded corners are not replaced by fixed logical-pixel thresholds. A near-full
arc keeps its gap until its sweep reaches `TAU`; at the center of a wide butt arc, its radial cap
segments define the wedge boundary. CPU classification and native Metal/HLSL use the same rules.
Callout paint/clip/hit geometry has no minimum tail size. A tail that collapses at projected
coordinate precision has a segment boundary, not an invented positive-area triangle. Shared SDF
length/normal calculations handle squared-length underflow/overflow while retaining the ordinary
path. These fix the numerical geometry rather than repairing test-specific pixel outputs.
Empty SDF candidates use positive infinity as the distance-union identity, so an arbitrary "far"
constant cannot become the nearest surface at large scales. Star ray intersections compute their
bounded edge fraction before multiplying by the edge span, avoiding intermediate underflow or
overflow that would reverse the inside/outside classification.
`CanvasLayersView` extends that rule to ordered application-authored sub-scenes. Every layer and
shared clip has a non-zero identity unique within its widget. Replacing only layer transforms must
reuse the existing `Rc<Canvas>` leaves; changing painter identity, logical size, or renderer scale
rebuilds only affected leaves. A clip identity may cover one contiguous layer run and may not
collide with a leaf identity, preserving deterministic retained hierarchy reconciliation.
Layer painter identity is committed only after its replacement Canvas records successfully. This
is the root-cause rule that keeps a failed painter retryable while `CachedScene` preserves the last
valid leaf; installing identity before recording would make the failed candidate look current.
`FinancialChart` builds on this seam with a main Canvas containing stable Background, retained
256-Bar Series chunks, Plot content, Crosshair, and Title leaves. Background, Series, Plot content,
and Crosshair form one contiguous run under a shared stable Plot clip; Title follows outside it.
Private X/Y/Corner `ChartAxis` components each own a second `CanvasLayersView`: one cached
surface/label leaf and, for X/Y, one interaction-badge leaf share that Axis component's local
rectangular clip; Corner omits the empty interaction leaf. This preserves the authored geometry of current Shapes and future arbitrary Paths without
allowing Plot content or Axis labels to cross component boundaries. Retained chunk orchestration lives in
`financial_chart/component/retained.rs`, with series cache invalidation in `retained/series.rs`.
The series cache keeps immutable window authority and reuses unchanged chunk painters across data
snapshots, append, eviction and backfill using absolute logical chunk boundaries. Line/area joins and secondary UTC slices participate in comparison; the common pan
basis is preserved when a forming chunk changes during drag. This root fix prevents a forming-bar
update from discarding every history painter while preserving full geometry/style invalidation;
projection, hit testing, and Shape mutation live in `financial_chart/component/interaction.rs`;
private Axis composition lives in `financial_chart/component/axis.rs`; the component root retains
reactive publication and framework event wiring. This separation keeps renderer-cache changes
independent from financial interaction semantics.
`FinancialChart<Title = Empty>` accepts a caller-owned title widget. A non-Empty slot exclusively
replaces the built-in retained Title painter; its layout does not change Plot or Axis geometry.
The clipped host follows measured Plot width and remains above the X-axis. Applications own
slot typography, padding and contents. `title_data()` publishes typed SymbolTitle and exact
inspected OHLC and its previous resident close even before drawable geometry exists. Previous close is absent at the resident boundary; callers never substitute the inspected open or invent missing history. Both title modes use the same snapped UTC
bar, falling back to the latest bar in gaps or without inspection. Publications release source
borrows and the visual refresh guard before notifying callers and follow model replacement; callers never reconstruct inspection from logical offsets. The custom slot remains in the semantic
tree while private Canvas and Axis subtrees remain excluded.
Passive `PriceLine` references bind through `FinancialChartModel::price_lines`. They draw
inside Plot content beneath the title, do not participate in autoscaling, shape history or hit
testing, and never replace the window's independent Current Price. Finite prices and dash metrics
are validated at construction; one-physical-pixel strokes, dash lengths, gaps and phases follow
renderer DPI. Pixel centers are recomputed from current geometry and kept within Plot edges.
Line changes replace only Plot content; stable candles/background/title caches remain reusable.
Model replacement without the optional reference source clears it and detaches prior watchers.
This is the root-level rendering seam for host Bid/Ask or other passive price references, avoiding
host Canvas overlays that would paint across the title or chart axes.

The background painter key includes only data generation/range, projection, theme/style, and time
formatter identity. Crosshair changes replace the clipped Crosshair and the two relevant Axis
badge painters. Title also changes when the inspected Bar changes; its key includes that Bar's time,
and its painter retains the Crosshair time. Vertical-only motion and moves over missing Bars that
resolve to the same fallback Bar reuse Title. Shape/Trade hover and selection replace Plot content;
title-only changes replace Title. Orthogonal viewport changes must not rebuild unrelated Axis
labels: X-axis identity excludes
the Price Domain, while Y-axis identity excludes horizontal index/spacing. None of those samples may
replace the background or retained Series painters. Crosshair-badge identity still includes the
complete projection because each badge is visible only while both Crosshair coordinates remain
inside the Plot; this interaction dependency must not be weakened to the owning Axis alone. Layer-specific
snapshots must not retain unrelated Shape or Trade collections; constructing a new stable closure
for an interaction sample defeats retained identity even when its recording is byte-for-byte
unchanged.
Typed Crosshair presentation state belongs to this same interaction boundary. A specialized guide
such as `ReplayStart` may first mask its future-side Plot region and then paint a full-height solid
accent line plus a constant-physical-size marker, but it must reuse the current Crosshair value,
Plot clip, and retained layer. It must not introduce a component-hierarchy overlay or another
pointer target.
Themeable SVG assets use authored `fill="currentColor"` / `stroke="currentColor"` and bind
`Svg::current_color` to a semantic `Color` token. The parsed SVG tree and cached scene are rebuilt
only when that token changes; ordinary frames reuse the cache. Authored non-`currentColor` paints
remain unchanged, so multicolor brand assets are not flattened by the theme binding.

Canvas scenes that need raster-aware text measurement use `CanvasScene::with_text`. Its callback
borrows the current recording target's font system and `TextContext`, which is also used by that
same target's subsequent atlas preparation. `CanvasView` and `CanvasLayersView` must both forward
those exact resources, including retained resize-transition targets. Do not create a second text
context inside the callback merely to measure visible glyph bounds: that duplicates cold glyph
rasterization and can use different font IDs or raster options. The retained Canvas keeps only
positioned glyph keys, not borrowed resources; ordinary frame reuse and layer transforms do not
rerun the callback. Plain `CanvasScene::new` remains suitable for scenes without text services.

Intrinsic text measurement lives in `layout::measure::TextMeasureContext` and returns Taffy's
`Size` directly. The layout tree stores that concrete context and retires its shared text buffer
with the node or candidate transaction. A one-variant measurement enum and utils adapter added
no runtime alternatives; removing them puts the actual layout responsibility in one module.

Size-only `Text` rebuilds borrow the authoritative reactive string directly. After an editable
buffer mutation, the buffer remains authoritative across later size-only rebuilds even after its
one-shot dirty flag is consumed; only a subsequent content-property change returns authority to
the property. Reconstruct text from Cosmic Text's line buffer only while it is authoritative,
because rebuilding that contiguous string for every visible label turns a viewport resize into
per-label allocation churn. Tileink layout must consume that same retained Cosmic Text buffer;
allocating and shaping a second buffer during paint duplicates the dominant part of text
recording. A size-only change may preserve the recorded text Canvas only when the buffer contains
exactly one unwrapped, left-aligned, visibly overflowing, solid-colored logical line: synchronize
and shape the retained buffer for interaction authority, but do not replace identical draw data.
Explicit line breaks remain height-dependent because Cosmic Text filters layout runs to the buffer
bounds. Wrapping, non-left alignment, clipping, gradients, and scale changes remain size-dependent
and rebuild the scene.

The renderer recycles the frame recorder's vectors and hash tables after every successful commit.
This keeps persistent rendering allocation-stable at large node counts; do not replace the frame
recorder with per-frame snapshot containers.

The retained recorder keeps the implicit root outside the open-layer stack. Closing the wrong
layer is rejected before flushing direct drawing or changing the stack, so the caller can correct
the operation without corrupting the frame. The root and synthetic direct segments reserve the
`u64::MAX` owner namespace; widget-owned scene/layer IDs cannot use it. Exhausted segment IDs are
reported before the current Canvas is moved. These rules fix ownership corruption at its source.

`Brush` is the paint model for gradient surfaces, including the ColorPicker hue bar. Shared
`ColorStop` and `GradientStops` describe its stops; the obsolete gradient enum and unused CPU
texture-baking path have been removed. Authored checkerboard cell sizes must be finite and
positive, with invalid reactive values reported through rendering errors.

The recorder also keeps lightweight Canvas identity/position and layer revision tables. Unchanged
nodes remain in the complete painter-order stream but are omitted from the transaction payload, so
an order-only change does not clone or resubmit unrelated widget content.

Retained node insertion and reinsertion remain incremental. Tileink resolves the logical state in
any pending frame delta before comparing a rebuilt frame, so an ID removed by an overlay and later
reused is treated as a new output even when its immutable base entry still exists. The adapter must
not compensate with a full-output invalidation; that would hide incorrect retained damage and make
transient portals unnecessarily repaint the complete window.

Hierarchy commits must preserve every desired descendant when an obsolete retained layer is
removed. Insert any new parent layers first, reparent surviving cached nodes out of obsolete
subtrees, and only then remove those subtrees. Transform/content updates may run while the old
parents are still live. Reversing this order lets `remove_subtree` delete a node that the same
transaction later tries to transform or reparent, producing `RetainedSceneError::MissingNode`.

Rect and Callout subtree alpha use native retained `OpacityGroup` layers, with a matching
immediate `push_opacity_group` fallback. These composite the complete subtree once without an
implicit geometry clip. A layout box, even expanded for the surface's own ring and shadows,
cannot bound overflowing child controls, text, icons or nested effect output. Tileink derives the
work domain from actual descendant paint and caches one source surface without allocating a
mask. Explicit clipping remains the responsibility of `Clippable`. Path-masked Tileink opacity
continues to serve callers that intentionally author a mask.

At full alpha an ordinary Rect opacity scope is pass-through. At lower alpha it uses its stable
retained layer identity; returning to full alpha reparents cached descendants before the obsolete
layer is removed. Ordinary Rect layer revisions depend on alpha alone, while a delegated backdrop
also includes its radius, sampling extent, transform and blur. Backdrop sampling keeps its own
authored boundary and does not crop foreground overflow. Callout keeps its opacity-group identity
at full alpha and revisions depend only on alpha. Child painting and transforms carry their own
retained revisions; changing layout must not reintroduce a layout-sized opacity mask.

Clip and opacity boundaries must use `Clippable` / `Opacitable`. These traits create real retained
layer nodes, so cached descendants remain independently updateable. Do not open a raw layer on
`RenderCtx::scene` across `render_widget` calls; direct Canvas commands may be used between cached
widgets, but a visual boundary spanning children needs retained identity.

The native backend acceptance regression compares RGB and alpha against an ungrouped reference
through nested zero/intermediate/full alpha and Rect layer removal. It covers real cached Text/Svg,
explicit clipping, surface shadows/rings, transformed Retina coordinates and overflowing children
owned by both a short Rect and a short Callout. It first failed on clipped pixels at intermediate
Rect alpha and even full Callout alpha. The unbounded group fixes the compositing cause rather
than compensating with larger component layout or different colors.

Cached scenes must rebuild when `CachedScene::is_ready_for` reports a scale mismatch. This permits
an atomic remove/resize/reinsert transaction during a DPI change without resetting renderer
history.

Layout-only `Rect` widgets with a fully transparent solid background record no draw and keep their
`CachedScene` ready without storing an empty retained leaf. Transparent geometry must not add
retained topology or submission work.

A `Rect` whose active background and border resolve to the same `Brush` records one rounded fill
while retaining its authored border widths for layout. Recording the coincident border separately
would apply the same antialiased outer-edge coverage twice and make small high-contrast corners
look faceted; the redundant paint and its image-resource synchronization are therefore omitted.
Different brushes retain the ordinary fill plus border-ring composition.

Procedural checkerboards use Tileink's analytic `Sdf::Checkerboard`: one base rectangle and one
alternating-cell coverage draw. Widget code must not expand the pattern into per-cell retained
draws, because draw count must remain constant as the surface grows.

A native window owns one logical GPU viewport and one top-level HWND. Resize validates the extent before publishing layout,
DPI, render-target, and presentation state together. Vulkan and Metal configure the surface
to the physical client extent. DX12 retains allocation capacity while clipping its unscaled output
to the client, as described above. The monitor-sized child presenter and the separate surface
strategy were removed at their source, eliminating the split resize lifecycle and the child-window composition
route rather than hiding it behind a default. The `dx12`, `vulkan`, and `metal` features select their native implementations at compile time.

When a surface format or usage requires an offscreen target, that format-conversion texture
retains capacity across ordinary resize (geometric growth, releasing greater-than-threefold excess).
The fullscreen blit samples the live source extent, so spare capacity never stretches stale pixels
into the client. It does not preallocate a display-sized swapchain.

Win32 `WM_SIZE` emits a viewport event followed by its paired redraw. When the native update region
is nonempty, synchronous `UpdateWindow` supplies that redraw through the normal `WM_PAINT` path:
damage and the existing framework token are acknowledged before rendering. Otherwise `WM_SIZE`
emits its explicit native redraw. This fixes duplicate same-size presentations at their source:
presenting first left the resize damage pending, so the following exposure painted it again.
The frame is still requested before `WM_SIZE` returns; it is not throttled or deferred until the
gesture ends. Damage or a new framework token raised during rendering remains pending for the next
paint. Genuine later exposure, deferred GPU acquisition, and stalled-frame policy are unchanged.
Native tests cover resize coalescing, a resize without damage, and invalidation during the resize
frame, alongside the independent exposure tests below. Queuing the viewport must not also invalidate
the presentation HWND. Programmatic and automation `SetWindowPos` size changes
synchronously produce the same `WM_SIZE` pair and reuse it; only a constrained no-op with no native
size notification requests its own paint. Framework paint invalidation carries a coalesced request
token in `WindowDispatch`.
`WM_PAINT` snapshots `GetUpdateRect` before `BeginPaint` validates the native update region,
then consumes a pending framework token once. Composition HWNDs may return an empty `rcPaint`
while User32 still owns nonempty update-region damage; relying on that paint rectangle alone
lost native redraws under DX12. The native exposure regressions run under both Windows backends.
A nonempty region emits `RedrawSource::NativeExposure`, even when a framework token was pending.
An empty paint delivers only an unconsumed framework epoch, otherwise it emits nothing. Native exposure is a presentation demand even if no model or viewport changed. It does
not count as a new model invalidation and cannot revive a stalled frame transaction. Framework
tokens are consumed once and coalesce with native damage into one event. A framework epoch must
not mask actual exposure.

A retained GPU render target is not proof that the Windows composition surface owns every pixel.
During a maximized custom-caption drag restore, Windows can initially place the client top above
the monitor. Its later move onto the desktop exposes the missing strip through `WM_PAINT`, with
no application epoch. Previously both the native translator and frame admission discarded that
work, leaving a black strip until an unrelated application update. Honoring actual exposure fixes
that ownership error without timers, continuous redraw, or changing Vulkan clipping policy.
Regression tests exercise a native exposed strip without an epoch, framework-token coalescing,
empty paints, presentation of an unchanged retained scene, and stalled-frame admission.
Pixel verification must capture the actual desktop after the maximized caption drag restore:
GPU target readback cannot see a missing DWM strip, and requesting an automation screenshot
presents another frame that can conceal the defect.

### Window portal pass

A window records normal widget content first and then portal descendants owned by static
`#[portal]` fields or dynamic hosts. Both paths use the same authoritative Element/Taffy tree and
stable element IDs; dynamic adapter storage remains local to its host rather than becoming a window
widget registry, another native window, or another swapchain. Portal subtrees therefore retain
normal build/layout/drop and retained-scene identity while escaping logical-owner clip and opacity
layers for painting.

Root input performs the matching reverse-painter portal hit-test before normal hit testing. A hit
portal retains its logical layout ancestors in the hit path, so event bubbling, modal focus scopes,
semantics, and lifecycle ownership do not fork into a second tree. Only window-root entry points
may call `render_tree` / `hit_test_tree`; nested components call the normal methods so portals are
not painted early. At the window root, the Scene's live direct-owner registry gates both portal
entry points: when its owner count is zero, root portal rendering and reverse hit testing are skipped
entirely. When it is nonzero, generated traversal prunes statically portal-free branches and each
dynamic host visits only its sparse ordered index of portal-capable children; neither path scans
ordinary portal-free dynamic children.

Every direct ownership source participates in the root count. `#[component]` registers a direct
`#[portal]` only after the generated build and hierarchy linking succeed. A manual direct owner must
do the same through `BuildContext::register_portal_owner`; a manual owner whose direct ownership is
runtime-variable unregisters only when that ownership ends. A dynamic host is a propagation path,
not a direct owner: it permanently indexes statically portal-capable children but does not register
itself merely because that index is nonempty. Counts are reference-counted per ElementId because a
composite and its concrete root child may share that ID while independently owning portals. Normal
element removal retires all registrations for that ID, including failed candidate cleanup, so a
stale owner cannot keep the second root pass alive.

Win32 pointer capture is acquired only when the HWND does not already own it. Reacquiring
the same owner can deliver `WM_CAPTURECHANGED` and cancel a live multi-button transaction.
The native capture regression verifies that adding a second pressed button preserves the first
button and releases capture only after the final release.

### Native resize renderer continuity

Once a retained window has presented a viewport transition through its dedicated immediate
renderer, subsequent paints inside the same native size/move gesture keep that renderer even when
their size is unchanged. A same-size paint between `WM_SIZE` messages is not evidence that resizing
has finished. The first ordinary frame after the gesture reconciles the persistent retained graph.
A move starting from reconciled retained content keeps retained recording. Consecutive native
gestures may inherit an outstanding resize reconciliation until an ordinary frame runs.
Programmatic resize still resumes retained recording on its first size-stable frame. This fixes repeated retained scene
materialization and paint-blob upload during medium-speed Replay resizing, without adding redraws,
delaying application updates, suppressing effects, or changing frame-time accounting.

Stable and transition renderers share widget paint invalidation, so each image registration and
same-key replacement is published to both image tables before the widget becomes clean. Both
registries reference the same decoded pixels. This fixes custom icons disappearing during resize
and stale replacements when returning to stable rendering. Unchanged resize frames do not decode,
clone image buffers, or resynchronize every widget; captures still own an independent image table.

## In-memory raster paints

Image decode diagnostics include the authored filesystem path using display formatting.
Debug-escaped `Option<Path>` output does not contain a literal Windows path. Decode failures
remain cached and are reported to every destination rather than becoming transparent paint.

`ImageBrush::from_rgba8` and `from_premultiplied_rgba8` accept validated, already decoded pixels.
They share pixels/identity across clones without temporary files or render-thread decoding.
`path()` is absent for memory-backed images. Portable `IconBrush::Pixels` keeps premultiplied
pixels, so alpha is not multiplied twice during round trips. Image readers can use
`replacing_rgba8` to reuse one renderer slot when changing content. The returned paint replaces
that slot; old/new versions must not be painted simultaneously. Memory paints republish their
current pixel handle into each recording destination, including captures. This bounds a reader's
retained image resources rather than allocating a renderer resource for every article opened.

### Financial chart axis text placement

Chart axis Canvas layers opt into physical-pixel translation fitting, including the bottom
linked time axis and scalar indicator price axes. Glyph masks are rasterized in local space;
a fractional retained world translation would filter them a second time and blur small labels.
Fitting changes only presentation, preserves layout/hit-test bounds and exact financial plot
coordinates, and does not invalidate indicator/data caches. DPI changes continue to rerasterize
through the existing Canvas cache scale key.

Axis label placement also rounds each text origin to the physical-pixel grid after centering
its glyph bounds. Snapping the Canvas alone did not prevent half-pixel baselines introduced
by text/axis height parity. The guide and badge retain their exact coordinates; ink may move
by at most half a physical pixel to stay crisp. This applies to ordinary ticks, crosshair
badges, countdowns and latest scalar values. `FinancialChartStyle::value_font_family` controls
all these labels; tabular digits keep numeric advances stable in proportional UI families.
The time-label layout cache includes this family so font changes remeasure text without
reloading market data or calculating indicators.

### Native font coverage ownership

The pinned Tileink text adapter uses DirectWrite for ordinary Windows glyph masks while the SDK
retains its shared shaping, line placement and glyph-cache flow. Color emoji and explicit outline
expansion keep their portable raster path. Tileink applies one correcting coverage transfer before
fractional interpolation and encoded premultiplied RGBA composition, including intermediate opacity
groups. Widgets must not add another LCD smoothing pass, gamma correction, baseline offset or weight
adjustment to compensate for text clarity. This fixes the raster/compositing boundary rather than
changing component typography. See Tileink's `docs/native/ui-text-metrics.md` for native font-resource
ownership, the coverage contract and failed-first opacity/motion regressions.



### Default UI text clarity and mask ownership

WindowConfig now enables physical-pixel paint alignment by default. Taffy, semantic/hit bounds,
line metrics and animation coordinates stay exact; data canvases remain opted out, and an explicit
pixel_align:false or per-element pixel_snap:false still requests unfitted paint. Native acceptance
windows must not disable this policy merely to compare browser layout boxes: fitting never rounded
those boxes. With alignment disabled, a cached antialiased run recorded at its local origin was
bilinearly sampled again after a half-device-pixel widget translation. This fixes the configuration
root cause of soft resting UI text without modifying Taffy or rounding glyph advances.

RenderConfig::text declares the glyph-mask policy once. Windows UI defaults to DirectWrite grayscale
masks: RGBA composition, popup opacity/transform layers and captured images do not guarantee a physical
RGB/BGR stripe arrangement. Low-level Tileink defaults and explicitly selected RGB/BGR policies remain
available. This changes mask selection, not requested font weight, coverage transfer, layout or shaping.
Stable and resize DrawingResources receive the same declared options; independent captures copy the
live window's options into their isolated TextContext. A per-window presentation override preserves
all other application rendering preferences.

The actual-GPU regression first found 482 colored edge pixels in neutral text; after changing only the
mask policy it still failed on the softened half-pixel copy. Both checks now pass at 1x/1.25x/2x on
light and dark backgrounds, with identical fitted glyph pixels and unchanged fractional layout bounds.
Separate resource checks preserve explicit non-default masks/compositing through both retained contexts.
No extra glyph smoothing, emboldening, font-family substitution or component offset is introduced.
Presentation components should gate pixel fitting during fractional motion and restore it when settled,
using the existing pixel_snap_scope policy rather than rebuilding or reshaping text every frame.


### Rectangle shadow stacks

`Rect::shadows` takes a static or live list of `RectShadowLayer` in CSS front-to-back order.
Recording visits it in reverse so the first authored layer remains in front. Every layer has its
own geometry and brush; the same outer-shadow knockout, radius, alpha and gradient semantics
apply independently. All geometry is validated before painting, including hidden or zero-strength
layers. Image-resource synchronization visits every active stack when its paint or renderer is
fresh. Single-shadow `shadow(geometry, brush)` retains its separate live geometry/color contract.
Replacing either mode retires the prior subscriptions. `clear_shadow` clears either mode, marks
paint/geometry dirty and explicitly requests a frame; removal cannot depend on another input.
The failed-first clear regression fixes that missing invalidation, rather than scheduling a
component-specific redraw.

Storage is one optional owner, allocated only for a configured shadow. The ordinary render path
borrows stack data and brushes without a per-frame Vec allocation or brush clone. Lists add no
layout, hit-test or independent retained nodes. Publications invalidate paint and validation,
not Taffy layout. Shadow paint retains its spread, offset, Gaussian support and antialias fringe.
The stable subtree `OpacityGroup` derives its work domain from all descendant paint, including
those shadows; it has no surface-shadow-sized mask. The native GPU acceptance checks independent
red/blue compositing order, the outer
knockout and single-layer-only regions at 1x/1.25x/2x DPI. Semantic tests cover empty and invalid
lists, replacement between scalar/list modes, cloned read ownership and actual teardown.


Private retained-frame acceptance constructors compile under the same platform gates as their
callers: tests on Windows, or the opt-in native-window harness on macOS. Enabling the harness
feature in an ordinary Windows library build must not retain a dead acceptance-only constructor.
The strict all-target Clippy run with dx12/native-window-tests exposed and guards this gate.
