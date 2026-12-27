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

## Debugging UI Freezes and Errors

When the UI hangs or stops responding, enable logging to see which widget failed.

### Enable logging

Call `env_logger` at application startup:

```rust
let _ = env_logger::try_init();
```

Run with a filter, for example:

```bash
RUST_LOG=error cargo run --release -p gfx_components --example modal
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

Linking `gfx_components` registers the built-in component window; no Cargo feature is required.
`AppRunner` starts with no inspector host, session, or attached target. Call
`AppRunner::open_devtools_on_start` for startup visibility, or send
`DevtoolsCommand::{Open, Close, Toggle}` through the ordinary application message sender from the
menu item, button, command palette, or shortcut the application chooses. There is intentionally no
framework-wide F12 binding. Applications that want one lifecycle shortcut to work in both their
own windows and the focused Devtools window can configure it with `AppRunner::devtools_shortcut`.
`gfx_ui` alone contains only the core runtime; requesting `Open` without a linked registered
component window reports an activation-time configuration error. Applications that never open
Devtools do not require that registration.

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
activating a row inside Elements preserves the user's current scroll position. Both panes use the
public `ScrollArea` implementation.
Its Layout editor writes typed Taffy overrides through the shared `DevtoolsSession`. The Style tab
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
counts. It has no stage timing producer, native sampling/readback or cache-save adapters backed by
empty implementations. Animation/caret clocks and native refresh deadlines drive behavior and
remain independent of diagnostic reporting.

## Generated-crate release checks

Codegen tests that compile generated crates must share the outer Cargo target directory and
serialize their nested Cargo checks. A fixture-local `target` directory forces Cargo to rebuild
tileink, gfx_ui, and gfx_components for every generated crate even though their inputs are
identical. Cargo fingerprints already invalidate the shared artifacts when Tileink shader sources,
Rust source, features, toolchain, or profile changes, so a second shader-output cache would be both
redundant and easier to invalidate incorrectly. Respect an explicit `CARGO_TARGET_DIR`; otherwise
derive the active release target from the running test executable so Cargo `--target-dir` and
configuration-file overrides still reuse the artifacts that built the outer test.

## Component automation

Gallery's `GFX_UI_GALLERY_CASE=column-reorder` selects its focused native column regression. Only
absence leaves normal mode selection in effect; unknown, empty and non-Unicode explicit values
fail startup instead of silently opening another mode. The case parser is shared with its unit
coverage, so tests do not mutate the process environment.

Component examples retain their semantic regression scenarios. Resize actions complete only after
the requested native size has been configured and a frame has successfully presented. For example:

```powershell
$env:GFX_UI_AUTOMATION_TEST='1'
cargo run --release -p gfx_components --example virtual_list_box
$env:GFX_UI_VIRTUAL_LIST_HEIGHT_MODE='measured' # fixed | precomputed | measured
cargo run --release -p gfx_components --example virtual_list
$env:GFX_UI_DATA_GRID_HEIGHT_MODE='measured' # fixed | precomputed | measured
cargo run --release -p gfx_components --example data_grid
```

VirtualList random-accesses a far item and asserts bounded viewport semantics. Measured mode also
narrows the window to verify width-epoch invalidation and scroll anchoring. VirtualListBox checks
logical selection, recycled hover bindings, keyboard navigation, and typeahead outside the pool.
DataGrid checks source-identity selection across sorting, two-axis recycling, column reorder,
shared column widths, and frozen-pane alignment. These scenarios do not collect latency samples.

Keep retained clipping at the DataGrid body boundary and header scrolling pane. Standard body rows
must avoid one scrolling clip layer per row: paint scrolling cells, cover the frozen extent with
the opaque row-over-surface composite, then paint frozen cells. If that composite is not fully
opaque, fall back to a real row pane clip for correctness. A clip node on every header and body cell
multiplies retained topology by the visible row/column product during random access.
Standard body cells keep an `Empty` layout/hit-test/semantic root plus their `Text`. Their fill and
right border are pushed directly by `DataGridStrip::render`, using each cell's own current colors,
instead of creating a retained `Rect` widget per visible row/column pair. Scrolling rectangles are
clamped to their pane; scrolling text relies on its exact per-draw cell bound plus the frozen-pane
occlusion (or transparent-surface clip fallback). Frozen cell rectangles are emitted afterward.
Cell fills stop before the row-owned bottom separator, and transparent fills and borders must not
emit no-op draws.
Fixed and precomputed cell labels use bounded `TextWrap::None` layout with `TextOverflow::Clip`:
Tileink intersects the individual text draw's pixel bounds with the text box, then enforces that
exact bound again in fine glyph composition. Coarse 16px tile rejection is only an optimization and
must never define clip semantics; otherwise the visible suffix changes when resize translates a
cell across a tile boundary. This hard-clips partial glyphs without clip geometry or layer commands.
Intrinsic measured mode opts into word wrapping because content height is its explicit contract.
The DataGrid resize automation guards the bounded modes' composition rule.

Reorder pointer projection is O(1): the active source index is pinned and the target index comes
from the live pooled-row binding. The controller performs O(N) uniqueness validation once on drop.
Stable target frames must not rewrite pooled-row or placeholder Taffy styles. Controller moves
mutate the bound vector in place after validation instead of cloning every application item.
`ReorderId` stores shared immutable strings so validation clones do not allocate another string.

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

Financial Chart places Background/Grid, stable 256-Bar Series leaves, Plot content, and Crosshair
inside one retained Plot clip; the main Canvas keeps Title outside it. Private X/Y/Corner Axis
components own separate local clips and static surface/label leaves, with interaction-badge leaves
only on X/Y. A horizontal pan with unchanged spacing and price domain must preserve each Series
painter identity and update only leaf transforms; a Crosshair sample replaces its Plot Crosshair and
the X/Y badge leaves, while unchanged Shape/Trade hover must not republish Axis scenes. A new data snapshot compares immutable series slices and replaces only changed 256-bar chunks.
Chunk boundaries use absolute logical indices so append, eviction and backfill preserve unchanged
interior painters. Line/area chunks include their preceding join point; secondary series use the
same UTC bounds and verify their primary time-to-index mapping.
Unchanged painters retain their common pan basis even when another chunk changes mid-drag.

The ordered old/new chunk vectors are merged once when reconciling a data snapshot. Reusable
scenes move into the new vector; immutable Arc identity can skip value comparisons only after
verifying the primary UTC-to-index mapping for the chunk (including a preceding line/area join).
Equal UTC values at different logical indices are not evidence of reusable geometry. New arrays
still need exact range comparisons; a generation number alone never authorizes reuse.
Visible extrema and secondary painters use contiguous UTC slices and a forward time-grid cursor,
with seeks only at gaps. This improves sequential access without duplicating OHLC storage or
introducing an independently invalidated index cache. See the
[FinancialChart cache-locality measurement](financial-chart-cache.md) for measured application
results and the distinction between component update time and whole-frame host time.
Time-grid changes invalidate affected index mappings; scale, theme, domain and size changes
invalidate series geometry. DPI changes still
re-record Canvas leaves through their renderer-metrics authority. Raw generation changes alone are
not evidence that historical paint changed. Do not remove the local Plot or
Axis clips merely to reduce layer count: buffered transforms or shaped text would otherwise paint
outside their component. Axis canvases use their component-local extents; a full-window Axis canvas
or shape/crosshair leaf merger changes allocation, clipping, text upload, and invalidation behavior.

Use external platform tools for phase attribution. Keep timing probes out of production source.

FinancialChart drawing/mark collision uses a model-owned BVH rather than rebuilding every shape
on pointer moves. See [collision indexing](financial-chart-collision.md) for camera and lazy-grid
invalidation and work-count regressions. Collision query work excludes
source IO, retained paint, native presentation and scheduling; do not translate it into FPS.


## Built-in inspector ownership

The default detached Devtools window, virtualized hierarchy and property editors live in
`gfx_ui::devtools`. Removing the former component library must not remove inspection or F12 in
consumer applications. `DevtoolsHost` uses the internal provider when no application override is
registered; multiple overrides remain an error. This fixes the provider dependency at its source.
Only inspector-used entry points remain in the private widget modules. Complete geometry/extent
mappings and their semantic regressions are retained; test-only builders and probes do not enter
production. Applications consume ordinary components from `gfx_ui_shadcn`.
