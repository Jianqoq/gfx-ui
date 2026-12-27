# Debugging and Performance

Diagnostics, widget tracing, runtime profiling, and semantic validation.

The test build context disables Taffy rounding like native windows, preserving fractional layout
until scene/renderer pixel alignment. This avoids a second, different rounding policy in headless
geometry assertions.

Component tests use `testing::semantic_snapshot` for one headless layout/finalization attempt.
Measured content can legitimately invalidate that attempt while refining extents; use
`testing::settled_semantic_snapshot` when the assertion requires its settled scene. It retries only
explicit layout control flow, shares the window's 64-attempt limit and immediately propagates
ordinary errors. Do not parse error strings or ignore failed attempts. These helpers do not dispatch
native hooks or validate GPU output; rendering and application acceptance still use the real
window/renderer harness.

## GPU backend in rust-analyzer

The library leaves backend selection to the application. VS Code uses
`rust-analyzer.cargo.features` in `.vscode/settings.json` to select `["dx12"]` for Windows.
Use `["vulkan"]` for Vulkan on Windows or `["metal"]` on macOS. Select exactly one backend.
An empty list removes every backend during conditional compilation, which produces missing
return values and fields in `native_gpu.rs`. Reload the rust-analyzer workspace after switching.

## Debugging UI Freezes and Errors

When the UI hangs or stops responding, enable logging to see which widget failed.

### Enable logging

Call `env_logger` at application startup:

```rust
let _ = env_logger::try_init();
```

From the application crate, run the executable with a log filter.

```bash
RUST_LOG=error cargo run --release
```

### Widget trace (required for full tree path)

Widget tracing is always compiled so Devtools can be activated at runtime. Mark traceable fields on
manual widget structs:

```rust
#[derive(WidgetTrace)]
pub struct MyList {
    #[widget_trace]
    pub rows: Vec<Box<Row>>,
}
```

`#[component]` children are traced automatically. Trace collection itself runs only for error
reporting or while a Devtools target is attached.

### Built-in Devtools

The inspector ships inside `gfx_ui` without a separate Cargo feature.
`AppRunner` starts with no inspector host, session, or attached target. Call
`AppRunner::open_devtools_on_start` for startup visibility, or send
`DevtoolsCommand::{Open, Close, Toggle}` through the ordinary application message sender from the
menu item, button, command palette, or shortcut the application chooses. There is intentionally no
framework-wide F12 binding. Applications that want one lifecycle shortcut to work in both their
own windows and the focused Devtools window can configure it with `AppRunner::devtools_shortcut`.

Applications can set the initial detached inspector client size with
`AppRunner::devtools_logical_size(width, height)`. Dimensions are positive logical pixels; display
scaling is applied by the normal window backend. Omission preserves the default window extent.
Every fresh open uses the configured extent, and manual resizing remains available.
When a logical extent is provided, the inspector factory leaves physical width/height at zero;
setting both violates the native window sizing contract and prevents Devtools from opening.

Closing the Devtools window deactivates inspection, restores current authored layout and primitive
style values, discards transient overrides, detaches every application target, and drops the host
and session. Reopening creates a fresh session and detached window. Each open window uses its own
cancellation scope, so closing it cannot cancel application tasks.

The closed frame and pointer paths perform no trace traversal, tree/geometry refresh, override-map
scan, or Devtools allocation; their routing retains only predictable `Option::None` checks. Runtime
opening requires one always-registered message channel and handler: runner construction pays those
fixed allocations once, and each application-message dispatch performs an empty channel drain plus
the lifecycle `Option` checks. `Rect` and `Text` each retain one optional sidecar pointer and
allocate it only after the first style edit. This dormant runtime path is the production baseline;
use the ordinary release build when measuring it.

The inspector uses the window's system font database through cosmic-text. It requests
`Family::SansSerif` for interface text and `Family::Monospace` for code, paths, IDs and values.
Generic families avoid requiring specific installed fonts or embedding fonts in the library.
Text metrics can vary across hosts. Its fixed custom title bar exposes native minimize, maximize/restore, and
close controls; the remainder is split vertically into independently scrollable Elements and
Properties panes. Inspection is continuous rather than represented by a transient toolbar mode.
The Elements pane composes the public `VirtualTreeView` and projects the complete preorder widget
trace into expandable rows; it is not a formatted multiline Text approximation. Tree row
activation selects that traced element through the shared session. `VirtualTreeView` owns
hierarchy projection, expansion and row semantics while its internal `VirtualList` materializes
only a viewport-sized recycled row pool. Pointer movement reuses the last structural trace and
rebuilds it only when the `LayoutTree` topology generation changes or hit testing discovers an
unknown element identity. Each successful frame also folds the traced hierarchy into an
allocation-free structural fingerprint, so traced-vector reorder and reparent operations that do
not alter layout topology still refresh the Elements tree while the pointer is stationary. This
keeps ordinary pointer motion independent of hierarchy size without leaving structure stale; frame
finalization also reconciles selected/hovered metadata and geometry. Trace-row identity combines
the layout element identity with a stable per-element trace ordinal because a component and its
concrete root may intentionally share one `ElementId`, while their paths can change after reorder
or reparent operations. Layout elements that remain in the trace but publish no frame position stay
selectable with zero overlay bounds; missing paint geometry is not evidence that the
trace row was detached. Selecting an element on the inspected application surface expands its
ancestor path in Elements and places the complete selected row at the bottom of that viewport;
activating a row inside Elements preserves the user's current scroll position. Both panes and the
dropdowns share the private vertical `ScrollArea`. A single overlay bar preserves the full
content width and owns scrolling. The tree anchors logical rows because recycled widgets can
change identity. Ordinary content anchors visible descendants after scrolling.

The Layout editor writes typed Taffy overrides through the shared `DevtoolsSession`. The Style tab
uses a primitive-owned property schema: `Rect` currently publishes opacity and four independent
corner radii, while `Text` publishes font size, line height, and letter spacing. Unsupported rows
are omitted instead of disabled, so adding another primitive adapter extends the schema without a
widget-type branch in the inspector UI. The inspected window consumes both override kinds during
its ordinary frame transaction; editing never walks or mutates a foreign widget tree from the
inspector window. Style targets use the same `(window, element, trace ordinal)` identity as the
Elements tree, which keeps a component row distinct from its concrete root when they share an
`ElementId`.
Devtools preserves the inspected window's configured retained/immediate renderer mode. Its outlines
use the same retained-safe frame-overlay path as performance chrome rather than selecting a
different renderer. Layout edits are a transient layer: each layout attempt first restores the
latest authored style, lets the widget tree publish reactive changes, then reapplies active
overrides. Clearing an override therefore reveals the current application value rather than the
value captured when editing began.
Primitive style edits follow the same transient rule with separate override slots inside the
primitive. They never replace a `VariableCell`/`StateCell` binding. Text metric edits invalidate
measurement and layout; Rect opacity and radius edits invalidate paint, clipping, effects, and hit
geometry. Successful frames refresh the selected style snapshot through an allocation-free typed
trace traversal, so an external state update remains live in the inspector even when hierarchy and
layout topology do not change.

### Inspector value and identity contracts

Layout readings preserve their meaning through `DevtoolsLayoutReading`: explicit declarations keep
exact values and units, automatic sizes/margins may expose the completed layout's used pixel value,
and automatic declarations, empty grid templates and non-scalar declarations remain distinct.
The editor displays `auto` or `none` as placeholders in an empty numeric draft, so the first typed
digit can create a new declaration without deleting a keyword; it never seeds
missing values with zero. Unsupported enum values have no selected option, while an active selection
can still choose an explicit supported override. Numeric text round-trips its `f32` value instead of silently rounding the next edit, and missing/out-of-range unit indices
are rejected rather than replaced with pixels. Input's ordinary validation callback displays
rejected edits while preserving the previous override.

`DevtoolsComputedStyle::from_layout` reads actual Taffy layout/style data. Its empty `Default`
snapshot represents unavailable readings, not a fabricated default style. Transient numeric edits
are validated and converted to concrete Taffy operations at the input boundary; frame application
has no invalid-unit cases or repeated conversion. Shorthands form the base layer and independent
side/axis edits win in either insertion order.

Hidden and structural rows refresh style independently of paint geometry. A removed layout node
clears a selection; a trace that still refers to that node is an inspection error. Errors propagate
through the ordinary event/frame path instead of retaining an old style or fabricating a snapshot.
Override retirement uses the authoritative live-node set, since the renderer consumes removal
batches. A removed trace row never selects another row by type or by shared layout ID. Matching
rows keep their trace key, widget type and source while their component paths may change.

Clearing overrides retires their desired values immediately. A primitive reset remains pending even
if another edit arrives before a frame, so the next application replaces the cleared layer rather
than resurrecting its previous properties. Style adapters run from immutable, shared snapshots
without borrowing the session registry. Callback edits copy on write and belong to the next frame;
only the exact applied snapshot can be acknowledged or retired. Target removal batches selection,
hover and tree publication so observers cannot edit the just-retired target through stale selection
state. Numeric fields refresh only when their selected trace or their own reading changes;
unrelated geometry/style updates preserve intermediate spelling and pending unit choices.

These are root-cause fixes for misleading inspector values, stale selections and stale SlotMap
access, rather than temporary recovery paths. Devtools separates schema, readings, validated
operations, session ownership, window adaptation, tree projection and primitive traversal into
focused modules; tests use the same behavior boundaries.

### What gets logged

On render or event-hook failure, the framework logs:

```
widget error: ... (element ElementId(...))
```

When the element can be resolved through the trace hierarchy:

```
widget error: ... at my_app::root::AppRoot.root.content.field
```

Event hooks (`on_layout_update`, `on_pos_update`, `on_visible`, etc.) log the hook name and element id when they fail, for example:

```
on_layout_update failed for element ElementId(...): ...
```

### Common freeze causes

| Symptom | Likely cause | Where to look |
|---------|--------------|---------------|
| `FrameDidNotStabilize` | Layout loop (`inset_*` updated inside `on_layout_update`) | Layout → `x` / `y` vs `inset` |
| Hang, no error log | Derived binding calls `set` inside `bind_cell` | State → Derived binding rules |
| Error with trace path | Bug in that widget's hook or render | Logged trace path |
| Repeated frame retry reasons | Usually converges; otherwise inspect dirty flags before the 64-attempt guard | `before_compute_layout` |
| `transform must be finite and invertible` | A retained scale reached zero or a sampled value became non-finite | Test the transform at hidden and first-animation endpoints |

If an error occurs but no widget path appears, ensure a manual root implements `WidgetTraceCollect`
and all relevant manual hierarchy fields use `#[widget_trace]`.

## Runtime diagnostics and validation

Performance timing instrumentation is absent: there are no benchmark targets, phase clocks,
FPS counters/overlays, or automation duration samples. Frame transactions carry only their
semantic result: a successful present, a surface deferral, or an explicit stabilization retry.
Automation reports preserve step/action identity, ordering, outcomes and failure artifacts;
timeouts still bound execution, but reports contain no elapsed-time fields.

The explicitly enabled native diagnostics panel shows incremental work, tile, output and transfer
counts. Only when enabled, each renderer keeps one Tileink CPU profile. The overlay borrows
the last successfully submitted renderer's frame, including resize transitions, so counts
and timings cannot refer to different frames. It reports materialization, preparation,
encoding and submission in microseconds, plus actual scroll copies when present. These
exclude presentation and GPU execution. Collection never waits for GPU readback.
Animation/caret clocks and native refresh deadlines drive behavior and
remain independent of diagnostic reporting.

## Inspector and window checks

Run the inspector tests with the platform's renderer feature. On Windows the DX12 suite
also has two desktop tests for child clipping and border styles. Run those with an interactive
desktop.

Vulkan unit tests request `VK_LAYER_KHRONOS_validation` explicitly. Install the x64 layer
from the Vulkan SDK where the Windows loader can discover its manifest. A local installation
can use the [per-user explicit layer registry](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderLayerInterface.md#windows-layer-discovery)
for non-elevated tests. Keep the manifest and its DLL together outside Cargo target directories.
A shell-only `VK_LAYER_PATH` override expires with that shell and replaces normal layer discovery.
The tests must continue to fail if validation is unavailable.

Run one desktop backend at a time with normal test concurrency. The Windows Vulkan tests
require no overlay flags or layer path overrides.

```powershell
cargo test --locked --release --workspace --features vulkan,native-window-tests
```

`testing::prepare_vulkan_test_process` sets `DISABLE_RTSS_LAYER=1` and `DISABLE_GAMEPP_LAYER=1`
once in each Windows Vulkan test process. Unit tests do this before `ash::Entry::load` in
`Device::new`. Standalone window tests call it from `main` because they link the ordinary
library. Keep these opt-outs for the whole test process. A later instance can initialize
while another thread is creating a swapchain or tearing down a device. The renderer never
changes an application's environment, even when compiled with `native-window-tests`.

Windows wait chains confirmed a lock inversion with RivaTuner Statistics Server (RTSS).
Swapchain creation held an overlay mutex while waiting for the Vulkan loader's critical
section. Concurrent device or instance lifecycle work held that critical section and waited
for the mutex inside RTSS. The manifest opt-out removes this deadlock path from tests.
A separate stall with only GamePP enabled involved NVIDIA driver and Windows DLL loader
waits. Excluding GamePP isolates that environment without attributing the stall to GamePP.

If a new hang occurs, compare the loaded modules and thread wait chains before rerunning
with `-- --test-threads=1` for diagnosis. Keep the default regression run parallel.

For the native frame regression, honor temporary frame deferrals while previous presents retire.
After injecting a configuration error, acquisition must report the latched failure immediately.

```powershell
cargo test --release --features dx12 --lib devtools::
cargo test --release --features dx12,native-window-tests --test native_declared_child_clip --test native_border_styles
```

Animation-manager delays do not justify rendering unchanged frames. The idle visitor schedules one
native wake at the earliest delay boundary and enters continuous refresh pacing only when an
animation begins changing its visual value. `wait_until_idle` still treats the delay as pending work
so automation cannot capture a supposedly settled frame before a deferred transition starts.

## Performance invariants

On a live viewport transition, compare dirty and changed tile counts before
introducing sparse retained materialization. If both cover the viewport and every frame reports a
full redraw, responsive layout has changed the output itself; a sparse planner cannot recover
unchanged pixels. Keep the immediate transition path unless an A/B run demonstrates lower
submission duration and tail latency. Materializing a retained graph merely to rediscover
full-viewport damage adds spatial-index, chunk, and plan-rebuild work.

Text resize work has separate reuse boundaries. A framework that already owns a Cosmic Text buffer
should pass it to Tileink's `TextContext::layout_buffer`, rather than constructing and shaping a
second buffer. Within gfx_ui, an exactly single-line, unwrapped, left-aligned, visibly overflowing,
solid-color run also keeps its recorded `CachedScene` across size-only frames. The retained buffer
is still resized and shaped so editing and hit testing remain authoritative.

Tileink's immediate text renderer also reconciles prepared glyph/run arrays across flat Canvas
frames. Unchanged cache keys retain their raster image IDs while position-only changes update
coordinates in place; newly encountered keys append images. Reconciliation produces contiguous
glyph/run dirty ranges for the GPU text uploader. The capacity cache independently diffs flat
Canvas draw records, because clip, bounds, or transform changes can affect glyph tile capacity even
when glyph keys do not. A tile-grid size change still rebuilds capacity because its output domain
changed.

Raster-option changes and `TextContext::clear_glyph_caches` invalidate the prepared atlas
generation, and retained image bytes are bounded before rebuilding from the live frame. Device
recreation starts with a new renderer and therefore an empty prepared cache. Brush, transform, and
clip remain owned by ordinary scene records and do not invalidate glyph bitmaps.

A native resize-stall fix must prove that an application event posts an HWND wake during a
size/move transaction and retains the thread-only path otherwise. The live-update path remains
event-driven: queued events, animation/caret deadlines, or redraw work may arm a one-shot modal
wake, while an idle held border must not poll or render. Native-held and programmatic resize
exercise different event-loop paths and need separate semantic coverage.

Use external platform tools for phase attribution. Keep timing probes out of production source.

## Built-in inspector ownership

The detached inspector, virtualized hierarchy and property editors live in `gfx_ui::devtools`.
The host uses the built-in window unless the application registers one override. Multiple
overrides remain an error. Tests that need a mock window inject it locally so other tests
exercise the built-in provider.

The inspector is the sole consumer of these private controls. The tree has fixed-height rows
and takes its width from the scroll viewport. Layout, anchoring and accessible index scrolling
share the same row geometry. Preserve the leading row and its intra-row offset on height
changes, giving explicit navigation priority. Only visible rows and a one-row buffer on each
side require widgets. A recycled row must lose its logical identity on removal.

The property editor uses plain text fields and single-label enum and unit options. Bind each
option directly to the Select palette. Keep tests on those production paths. The former gallery
used variable-height rows, reorder previews and other control modes with no inspector callers.
Applications consume ordinary components from `gfx_ui_shadcn`.
