# Components and Code Organization

Conventions for implementing native widgets. General components live in the independent
`gfx_ui_shadcn` crate. `gfx_components` and its component gallery are retired; Devtools is built
into the renderer with private controls, not a replacement public component library.
References to `gfx_components` below describe historical designs. The archived examples
are in [docs-site](../../docs-site/README.md).

## Creating Widgets

### Using the `#[component]` macro

Declare component structure and child hierarchy with `#[component(hierarchy: ...)]`. The macro auto-generates `Widget` trait implementations (`build`, `before_compute_layout`, etc.).

```rust
#[component(
    hierarchy: bg {
        label
        icon
    }
)]
pub struct MyWidget {
    #[child]
    pub bg: Rect,
    #[child]
    pub label: Text,
    #[child]
    pub icon: Icon,

    #[default(StateCell::new(false))]
    disabled: StateCell<bool>,
}
```

- `#[child]`: child widget, linked via `add_child` during `build`.
- `#[portal]` / `#[portal(N)]`: a concrete child that keeps this static owner and layout parent but
  is painted and hit-tested in the window portal pass; `N` orders sibling portals.
- `#[view_transform]`: explicitly propagates a field's local affine through its child view,
  preserving Taffy layout while rendering, hit testing, and semantics share the composed transform.
- `#[default(...)]`: field default, evaluated once in declaration order. The initializer may use
  `build_ctx` for window-owned resources such as `build_ctx.error_reporter()`.
- `hierarchy`: describes the DOM tree structure; controls hit test and traversal order.
- `initialize: method`: optional fallible component initialization after all children and ownership
  links exist, before construction commits. Use `fn method(&mut self, ctx: &mut BuildContext) ->
  Result<()>` to register model/resource cleanup with `ctx.on_unmount(self.id(), ...)`. It runs
  once even when the application omits event setup. Failure rolls back the hierarchy and drains
  registered cleanup through the normal construction transaction.
- `prepare: method`: optional `fn method(&mut self, ctx: &mut BuildContext) -> Result<()>` before
  each child layout traversal. It installs requested model consumers before they can be laid out
  or presented, including hidden owners. Failures propagate and keep the request pending.
- `after_prepare: method`: optional fallible `fn method(&mut self, ctx: &BuildContext) -> Result<()>`
  after all descendant preparation and committed dynamic mutations, before layout. Reconcile
  structural membership, semantic state and roving focus in that same pass, including hidden
  owners. It receives read-only tree access; install consumers or change layout/structure in
  `prepare` instead. Errors abort the pass, and it never runs after a failed child traversal.
- `BuildContext::on_layout_inputs_prepared` registers an owner-scoped structural observer.
  This runs after the full root traversal and committed dynamic children. It can publish reactive
  layout inputs from the real tree and return true to retry preparation before Taffy or paint sees
  stale properties. Stable observers return false. Use it when a later sibling host can change a
  selector that an earlier owner consumed. Registrations retire with their native owner, including
  rollback. The observer receives shared context and keeps tree mutation and layout computation in
  the normal preparation path.
- `teardown_events: method`: optional infallible `fn method(&mut self)` before generated native
  event teardown. It resets component-owned registration state without ending live model/source
  ownership. Every child still receives the normal failure-total event cleanup.

Register cleanup for node-owned checked computations during construction, including palette and
feedback outputs on pooled rows and nested controls. Removing input events does not end the node's
lifetime; actual removal clears the computation and its error even when application state retains
the widget or an output handle. Attach each shared scrollbar visual to its scrollbar node, and
each dynamic segment overlay to its slot surface. Hidden pooled slots remain live.

External component libraries that mutate a retained model without installing native events call
BuildContext::validate_owner(id) before replacing that model/configuration. It checks liveness and
the same dynamic candidate ownership as on_unmount, without registering a dummy resource or dirtying
layout. The component still compares its retained LayoutTreeScope with the current window before
passing a numeric ID. Committed owners remain readable while a candidate is built, but candidate
configuration must not retire or replace their callbacks. This exposes the existing transaction
contract; the regression which motivated it was a failed external Form factory clearing committed
submit handlers before rejection. Normal configuration and current-candidate owners remain valid.

Generated component hit testing follows authored clipping. A hierarchy node without `#[clip]` or
a declared surface child clip tests visible descendants even outside its own box, then appends the
node to a successful child's event path. The component root is structural, not an implicit input
clip. `Rect::clip_children(true)` declares a padding-box boundary that forwards through Widget root
aliases; generated ordinary static children and DynChildren/DynSlot's owned children use the same
resolved/fitted Rect geometry. A `#[clip]` annotation remains an unconditional explicit boundary.
Inherited clips constrain descendants as well; the border/background itself remains hittable.
Manual composites must preserve this distinction rather than rejecting every overflowing child.
A DynChildren host can combine a typed static prefix with its normal runtime children in the
same layout row. Use mounted_children_visible for an optional runtime section when the static
prefix stays visible. This supplies inherited visibility during normal descendant preparation
and preserves each mounted widget's own visible declaration, identity and event registrations.

Generated root aliases delegate to the wrapped widget even outside its root rectangle: the wrapped
widget can own overflow-visible runtime children that are absent from the generated hierarchy.
Only the inherited clip is forwarded on that fallback. A field's explicit/declared external-child
clip surrounds generated children after the wrapped widget's own render; the wrapped widget must
enforce its private child clip itself. This fixes root aliases dropping otherwise valid dynamic
child hits, rather than adding input-group-specific padding or invisible hit targets.
Portals and child-source drag previews retain their independent escape passes.

Generated transparent root aliases join their privately owned direct children with externally
authored siblings before painting or reverse hit testing. The committed native child list supplies
equal-layer source order across that ownership seam; ordinary paint_layer and explicit overlay
planes use one shared projection. This fixes source-appended component internals (for example
Progress Track) painting or hitting behind caller content merely because Rust fields belong to
different structs. It does not change Taffy, layout, semantic ownership or focus order.

Explicit root clip/opacity groups, declared child clips and manually implemented composites remain
atomic presentation boundaries. Do not split those groups per sibling: antialiased clip/opacity
composition would change. Portals retain their separate window pass. Source-order snapshots are
prepared after layout and scoped to the actual tree; no layout tree is queried from recording.
Only root-alias compositions allocate this sparse cache. Unchanged source IDs and peer metadata
reuse the shared paint/hit permutation, including after unrelated topology edits. Metadata changes
invalidate only that projection; they do not request layout, reshape text or recalculate content.
Generated child bodies appear once, with field-level closure captures keeping macro output linear.

Both `Widget::contains_point` and `Clippable::get_clip_region` are fallible. Generated components
delegate the former and propagate clip construction errors with the same `errors::Result` used by
`hit_test`. Do not restore an infallible adapter that turns invalid data into a hit, miss or empty
clip. This fixes error propagation at the interface rather than adding a component-local workaround.

### Complex subtrees

`#[component]` implements the trace hierarchy automatically. A window root implemented manually
with `Widget` must also derive `WidgetTrace`; runtime Devtools makes `WidgetTraceCollect` part of the
window-root contract even while Devtools is closed. Mark every manually owned child field that
belongs in the inspected hierarchy with `#[widget_trace]`, including children stored in
`Vec<Box<T>>`, `Option<T>`, or other supported containers:

```rust
#[derive(WidgetTrace)]
struct ManualRoot {
    #[widget_trace]
    rows: Vec<Box<Row>>,
    // ...the fields required by the manual Widget implementation
}
```

### `Widget` lifecycle

1. **`build`**: construct the widget and link children (equivalent to `new`).
2. **`before_compute_layout`**: flush taffy styles to the layout engine; check `is_common_dirty`, then call `remove_common_dirty` after applying.
3. **`after_compute_layout`**: post-layout processing.

When a parent manually lays out a child produced by `#[component]`, call the child's
`after_compute_layout` first, then read `child.get_base().get_child_origin()` and `get_size()` for
geometry attached to that composite root (focus rings, indicators, overlays, etc.). The generated
composite return value propagates the caller origin for hierarchy traversal; it is not the root
element's measured position. Primitive elements do return their own position, so do not treat the
two return paths as interchangeable. `get_global_pos()` is the painted origin and includes
framework interaction motion; feeding it back into a child `SceneCtx` applies shared drag motion
again at every hierarchy depth.
The renderer keeps painted and layout-space global-position caches only for live layout nodes.
`LayoutTree::remove` records successful removals, and the next layout transaction purges both
caches without scanning the whole tree; removal paths must continue to go through that API.
Visibility listeners are snapshotted before `before_compute_layout`, where dynamic containers may
remove their nodes and handlers. The post-reconciliation visibility diff must confirm that a
listener still exists before reading its Taffy node; a removed SlotMap key is not a valid hidden
node and must never be queried. This is a renderer transaction invariant, not a responsibility that
each dynamic container may work around by deferring removal.
4. **`render`**: draw.

Manual rendering returns `gfx_ui::build::Recording`, using `Continue(())` for completion and
`Break(RecordingStop::Retry(reason))` when layout preparation must be repeated. Child rendering
uses the same `ControlFlow` contract, so `ctx.render_widget(child)?` stops the parent immediately.
For a genuinely fallible paint operation, import `RecordingResultExt` and use `.recording()?` to
preserve its actual `AppError`; expected retries must not be converted into application errors.

The macro handles most boilerplate in day-to-day work; follow this order when implementing manually.
Manual composite widgets must also propagate `Widget::HAS_PORTALS`, `render_portals`, and
`hit_test_portals` through every concrete/generic child collection. Generic `T` and
`Vec<Box<T>>` remain the statically dispatched path; runtime-heterogeneous ownership uses the
explicit dynamic hosts below rather than exposing a raw widget vtable.
Generated `#[portal]` fields register their direct owner automatically. A manually implemented
widget that directly paints a portal must call `BuildContext::register_portal_owner` once after its
subtree and hierarchy build successfully. Merely propagating a portal-capable child type is not
direct ownership and must not register the ancestor. A manual owner with runtime-variable direct
ownership balances register/unregister at that ownership transition; ordinary element removal
provides the final idempotent cleanup. Dynamic propagation hosts keep a sparse index of every
statically portal-capable child, including an empty nested host, and never register themselves just
because that capability index is nonempty.
Manual dynamic-child containers must likewise recurse `render_drag_preview` so a deferred child is
found in the frontmost pass. Their hit testing must honor `BoxHitTestResult::ignores_subtree` before
visiting children. Omitting either half makes an automatic drag preview disappear or shield the
drop target beneath it.
Manual child painting must go through `RenderCtx::render_widget`; child portal painting must use
`RenderCtx::render_widget_portals`. These entry points omit the dragged source from both ordinary
passes before `render_drag_preview` replays it once at the front. Directly invoking a child's
`render` or `render_portals` bypasses that ownership rule and duplicates its presentation.
They must also recurse `bind_interaction_transform` through existing children and apply the stored
binding to children mounted later. Motion is bound once to each concrete draw leaf; descendant
layout origins exclude that framework-owned motion so the same offset cannot accumulate by depth.

Window configuration is staged by the infallible `Window::new`. Native creation and GPU
configuration fail when the window opens. The native window path initializes the boxed builder
and renderer synchronously without an executor. The public `UIBuilder::new` still starts work
when polled. `UIBuilder` owns its font system and renderer directly, so consuming it assembles
the UI without optional-resource recovery or another error boundary. Explicit font-file requests
return IO errors with their path and source intact.
`Window::with_text_locale` supplies the document language before the window shapes any text.
Without an override, the window uses the system language. The bootstrap translates regional
Japanese, Korean and Traditional Chinese tags to the exact keys accepted by the official
Cosmic Text fallback tables. It preserves the loaded fonts, font IDs and generic-family
mappings. The locale belongs to the window font system and also applies to its Portals.
Application event and teardown context must preserve structured source errors rather than
formatting them into a new root error.

ActionMenu publishes submenu parent links in every build profile. Validate all links before
installing any parent: a cyclic submenu group must not partly change dismissal ownership.

Generated and manual `Widget::build` implementations use `BuildContext::construct` to own all
layout allocations until construction succeeds. The allocation log is append-only during nested
scopes and reused afterward; successful construction does not copy the tree. A failed scope cleans
only its allocations, traversing live child-before-parent topology and also retiring already-removed
owner stores. Completed nested builds belong to their enclosing scope. This works inside dynamic
candidate preparation without opening another candidate transaction or weakening its isolation.
Construction and unmount panics become build errors, and cleanup preserves each original cause.
Setup callbacks configure new widgets before publication; this does not undo external application
state or arbitrary mutations of committed widgets. Pool growth and setup/link failures use the same
ownership boundary, so an earlier completed child cannot leak when a later constructor fails.
Static ListBox/Dropdown item setup, Tabs/SegmentedControl pool growth, virtualized row/cell pools,
Dock pane pairs, and dynamic focus-ring links all establish ownership before fallible setup/linking.
Pool growth publishes its complete set only after every new entry succeeds; failure keeps the
existing entries and discards all new allocations and their owner-scoped registrations.
Cleanup continues until all allocations and unmount work belonging to the failed scope are retired.
It has no arbitrary generation cap that could discard finite callback work. Unmount callbacks,
like other application callbacks, must terminate and produce a finite amount of owned work.

Component hierarchy names are resolved to declared child metadata once before code generation.
Default state initialization follows declaration order, so a value can depend on an earlier
default state field. Conditional private state fields carry their `cfg`/`cfg_attr` guards into both
initialization and constructor members. Platform-only state therefore allocates nothing on other
platforms; no parallel dummy field or compatibility initializer is needed. This fixes the former
hash-map iteration order and mismatched field/initializer presence in generated construction.
Every child field appears exactly once in the ownership tree; undeclared names, ordinary state
fields in the hierarchy, duplicated children, and unowned child fields are compile-time errors.
Rendering, clipping, portal, hit-test, and lifecycle generation use that resolved hierarchy directly
and cannot invent metadata for a missing field. These generators return tokens directly; only
parsing and ownership validation return macro errors.

The conditional-state constructor regression intentionally retains empty `cfg` predicates and nested
`cfg_attr` cases. Its local `non_minimal_cfg` expectation preserves that syntax coverage while
production Clippy rules remain enabled.

Widget teardown is failure-total. Each `drop_animations`, `drop_events`, and `drop_widget` traversal
visits every owned entry in its existing order even after an earlier failure; generated components
use children-first postorder. Collect failures with the framework's hidden `TeardownErrors` helper:
one failure returns its original `AppError`, while multiple failures remain inspectable in traversal
order and retain the first as their error source. `BuildContext::remove` validates candidate
ownership before doing anything; after that authorization succeeds, a layout-removal error cannot
skip unmount callbacks or Scene, event, animation, and command-store cleanup. This is the root-cause
lifecycle invariant that prevents one faulty child or stale layout node from leaking later siblings.
`LayoutTree` keeps an authoritative O(1) live-node set beside the ordered renderer removal batch;
never probe a possibly stale SlotMap key through Taffy. Creation inserts into the live set, and both
normal removal and successful candidate rollback remove from it. `retire_element` authorizes first,
then skips Taffy removal for a non-live ID while still running unmount callbacks and clearing every
Scene, event, animation, and command store.

A dynamic mounted child's candidate allocation list is only its original ownership snapshot:
runtime reconciliation may remove, reparent, or add descendants. Before any fallible concrete
teardown, dynamic retirement walks the currently live root subtree iteratively in topology preorder,
then appends original-only IDs. Failure-total fallback visits that union in reverse, preserving
child-before-parent cleanup for the current topology while safely clearing stale original stores.
If the root is already absent, retirement falls back to the original snapshot.

### Macro input boundaries

Function-like `component_fn!` and `app_fn!` inputs require exactly one corresponding
`#[component(...)]` or `#[app(...)]` attribute. Missing, malformed or duplicate attributes produce
their direct compile diagnostic; they never silently skip generation or emit an unimplemented
struct. Arguments become required parser fields so generation has no defensive empty-output branch.

### Imperative dynamic mounting

Use `DynSlot` for one optional runtime child and `DynChildren` for an ordered runtime collection.
They are imperative hosts, not a declarative render tree: gfx_ui does not rerun a render function,
infer keys, or reconcile desired and previous virtual trees. Applications explicitly mount, insert,
move, replace, remove, or clear children through a dynamic host handle. `DynChildId` identifies one
mounted lifetime independently of its current position; an index is never component identity.

Public mounting methods remain generic over a concrete `Widget` and accept an owned, typed,
`'static` factory/setup closure. The host stores that widget behind a sealed internal adapter which
external crates cannot implement or invoke directly; no public API accepts or returns raw
`Box<dyn Widget>`. Because a request may wait for the framework's UI-thread mutation phase, it
returns a `DynMutationTicket`. Ticket completion reports mutation success or failure, not that a
frame containing the result has presented. Borrowed `WidgetInit::Args` cannot outlive the call and
therefore cannot be queued; callers must move owned inputs into the typed closure.

Handles, batches, and tickets are UI-thread-local because they retain the host queue through `Rc`.
`DynMutationError` is instead a cloneable `Send + Sync` summary so ordinary error propagation may
carry it through `anyhow::Error`, application messages, or worker-owned diagnostics without exposing
the live host.

Treat queued factory/setup execution as candidate-pure. It may configure only the unpublished
widget and framework resources owned by that widget's candidate Element IDs. Do not capture a
committed widget, target unrelated Element IDs, modify shared application/native state or the global
keymap, perform I/O, or publish any external effect. Low-level `BuildContext` fields outside
candidate ownership are non-rollback escape hatches. Wait for a `Committed` ticket before publishing
external effects. Rejection restores the old host topology and candidate-owned framework stores; it
does not promise to undo effects from a closure that breaks this rule.

An atomic mutation batch validates and prepares its ordered operations, factories, setup, and
hierarchy before one UI-thread commit. A pre-commit failure destroys unpublished candidates and
leaves the old host state unchanged. Commit publishes the complete new collection at once;
retirement and cleanup of old entries afterward are failure-total, report errors through affected
tickets, and never roll the host back or expose a partial tree. Direct off-thread tree access and
partially committed batches are forbidden.

`DynMutationBatch` keeps reservation order for ticket results and a separate batch-local membership
index. Tentative-ID validation and the guard against replacing or removing a batch's own reservation
must remain expected O(1); scanning the ordered reservation vector would make a batch of N inserts
plus N moves O(N²).

That atomicity stops at the owning host. If a candidate's initializer submits a batch to a nested
`DynSlot` or `DynChildren`, the nested submission is an independent transaction created after the
current safe-phase snapshot, so it is deferred to a later safe-phase snapshot. On the normal
single-attempt path, a chain made dynamic at every component edge can therefore become visible one
host level per presented frame; frame retries may consume another snapshot before the final
presentation. Keep fixed candidate internals statically owned when the whole subtree must appear in
one frame; use dynamic hosts at the runtime-variable boundaries. Do not describe per-host batch
atomicity as atomic visibility for an independently submitted nested dynamic subtree.

`DynSlot` reserves at most one new mounted lifetime per batch across both `set` and `replace`
operations. A second new-child operation is rejected synchronously before submission, and dropping
that rejected batch invalidates its first tentative ID. Every successful structural commit
reasserts the host redraw signal before cleanup; a cleanup error may abort the current frame but
cannot strand already-published topology without another frame.

The owning Scene counts queued batches exactly. A batch submitted from a completion callback or a
pre-layout hook after the frame's safe-phase snapshot starts is intentionally deferred; it remains
counted through the recording boundary so the scheduler preserves a following redraw. Safe-phase
dequeue and host destruction each retire their queued batches once. Do not replace this with the
generic preparation redraw bit, which the recording boundary consumes for an otherwise idle frame.
Successful submission advances a checked generation; `(generation, pending batch count)` is the
Scene's pending-work stamp. When a terminal attempt error occurs before a queued host is reached,
the coordinator restores redraw once for a new stamp. Queue consumption changes the count and a new
submission changes the generation, so real progress receives another chance while an unchanged
permanent error cannot form a redraw/log hot loop. Generation overflow rejects the submission
before IDs, queue state, count, or redraw change. A bounded non-convergence error remains stalled;
pending batches do not bypass that protection.

Both hosts own a real Element/Taffy root. A mounted concrete widget's own `Widget::root()` is a
direct layout child of that host root; the adapter does not manufacture another layout, hit-test,
semantic, or retained-scene node. The host root remains the visibility, transform, clipping,
interaction, and event-bubbling ancestor. Dynamic traversal must preserve the same build, layout,
render, portal, hit-test, drag-preview, interaction-transform, tracing, semantics, unmount, command,
focus, capture, and animation cleanup behavior as the statically dispatched path.

Both hosts default to overflow-visible composition. Call `clip_children(true)` when ordinary
mounted content must be constrained to the host's surface silhouette. The host now owns a neutral,
transparent Rect at the same root ID; `surface()`/`surface_mut()` style that actual root without a
wrapper. The surface is the single clip-policy authority, including settings made directly through
`surface_mut()`. Its resolved/fitted padding-box geometry is shared by retained clipping and hit
testing. Ordinary owned and external static child passes use distinct retained IDs on that same
root, avoiding collisions when a component composes both. Hosts with no owned children create no
empty owned clip scope. This uses a retained clip
owned by the existing host root, clips hit testing through the same box, and publishes the root's
semantic child-clipping flag; it never adds a wrapper node. A valid zero extent skips the ordinary
clipped pass. Negative/non-finite extents report errors, and invalid transforms fail with
`InvalidTransform`, as they do for static clips. Transform inversion uses the shared numeric
contract; no arbitrary determinant epsilon rejects small invertible scales. Portals still escape
logical-owner clipping, and a mounted child used as the drag
source is replayed unclipped in the framework's frontmost preview pass. Toggling the setting requests
redraw so retained paint and the next semantic snapshot change together.

At mount time the host records whether the concrete child can own portals. Portal render and hit
passes keep ordinary painter order but visit only the sparse ordered portal-capable set. The host is
only a propagation path; direct `#[portal]` or manual owners inside mounted children maintain the
Scene owner count, whose zero state skips the root pass without scanning any host. Reordering a
child changes order without remounting it, while replacement creates a new mounted lifetime even
when it occupies the same position.

Primitive controls that install their own invariant handlers during `build` must not be set up a
second time by a composite owner. `ScrollBar` owns its drag, wheel-delta, and semantic-scroll
algorithms. Composite viewports route wheel and semantic scrolling once through
`ScrollBar::install_scroll_target`. Source-owned native component libraries may compose their
own clipping/translation around this primitive; they must not reproduce offset/sensitivity
algorithms or install duplicate targets for one axis.

A composite with a live modifier or scroll chaining policy can call
`ScrollBar::pass_scroll_input_to_ancestor` to retain native rail gestures while its existing
ancestor handles wheel and semantic deltas through the shared controller. The physical endpoint
hit surfaces can attach hover state without replacing their built-in activation handlers.
Classic platform chrome may round proportional thumb length before calculating travel and supply
a measured page increment. Paint, hit testing and drag calculations use that same rounded length.
The default scrollbar aligns its paint with the outside edge of its pointer strip.
`center_paint(true)` centers the background, thumb and arrow paint inside that strip for
classic metrics. Hit bounds and scroll travel keep their full size.

`ScrollBar::set_press_motion` opts in to a Motion step on primary-button down and a
delayed constant-velocity hold. It reuses the scrollbar's line/page distances and
inverts the same committed thumb geometry. Track scrolling pauses after the committed
sample that brings the thumb under the pointer.
The native button observer retires the hold on release, and a quick release allows
the initial step to finish. Movement outside the pressed part pauses automatic
scrolling. Returning resumes it without spending the motion suppressed while paused.
Changing the measured range, hiding the bar, or claiming the position through its
controller retires animated presses. Discrete semantic activation remains immediate.

`ScrollController::logical_offset` and `watch_logical_offset` expose the exact committed content
position, with no pixel flooring or elastic displacement. Position-sensitive logic (anchor
preservation, half-pixel intent thresholds, visibility) uses this path. `offset` remains a painted
projection and `watch_offset` retains pixel-aligned notifications. This fixes the missing precise
read/observation capability rather than compensating inside transcript widgets or changing
rendering quantization. Precise observers deduplicate repeated values, retire with their watch
handle, and do not themselves schedule paint frames. Metrics/clamping and invalid-value behavior
remain owned by the scrollbar; logical observation must not create another scrolling algorithm.

`Icon` has one drawing path: `draws(impl Into<VarArg<IconDrawList>>)`. The list is both the runtime
reactive value. Top-level entries represent Canvas draws, while Kurbo-compatible path segments are
nested only in `FillPath` and `StrokePath`. Never flatten path segments and Canvas draws into one
command stream; doing so invents mutable path state that Tileink does not have. Every draw owns a
`IconBrush`; brushes support solid, image, linear, radial, sweep, and four-corner paint, matching
every `gfx_ui::Brush` variant. There is no inherited/current-color side channel, closure-backed draw
call, source switch, or parallel wrapper. More general dynamic Canvas rendering belongs in a
dedicated Canvas/Scene component rather than an Icon. Lists are validated before painting and
compiled into the cached icon scene only when the list, size, DPI, uniform ancestor scale,
pixel-fitting policy, or view box changes;
ordinary frames do not interpret commands. `IconDrawList::default()` is intentionally empty for
absent runtime indicators. Invalid commands, brushes, consumed view boxes or layout dimensions
report a frame error before emitting partial geometry; they never become a silent empty icon.
An empty list or a valid zero layout extent remains an empty paint operation. Triangle validation
classifies both source and f32-representable vertices with widened determinants, preserving
positive tiny or large geometry without an absolute area cutoff. Source collinearity cannot turn
into a valid runtime sliver, and quantization cannot silently collapse accepted geometry.
Draw geometry and Brush coordinates are both resolved in the local view-box extent before that
Canvas is transformed to the widget; using the final widget extent for a Brush scales gradients
twice whenever the view box and widget sizes differ.
`Widget::pixel_snap(value_or_state)` is the shared per-element paint policy. Icon defaults to
enabled; Rect, Text, Circle, Triangle, Callout, Checkerboard, CanvasView, CanvasLayersView and Svg
default to disabled. Composite widgets forward this call to their root only; child policies remain
independent. Empty has no paint to align. `ElementBase::paint_transform(id, dpi)` exposes the same
placement rule to custom primitives.

`Icon::pixel_snap(true)` is the default UI-glyph policy. `Svg::pixel_snap(true)` opts small SVG
glyphs into the same policy; general SVG artwork defaults to exact vector geometry. Fitting uses
Tileink's `PixelGrid` after view-box mapping and the complete uniform ancestor scale are known.
Stroke widths round to whole device pixels (at least one); horizontal/vertical centerlines use the
odd/even half-pixel phase, and filled axis edges fit to pixel boundaries. Curves and diagonals
retain antialiasing; cubic tangent handles follow adjusted endpoints. Rotated, skewed, or
nonuniform transforms retain exact geometry instead of distorting artwork to a grid.
Only the final paint origin rounds to device pixels. Layout, semantics, hit testing, animation
state and scroll offsets keep their original floating-point coordinates. This means an opted-in
icon moves in 0.5-logical-pixel steps at 2× DPI; callers requiring continuous subpixel paint use
`pixel_snap(false)`, as Sparkline does for its data and inspection overlay. Translation reuses
fitted glyph geometry. Surface primitives rebuild only when a changed grid
or rounded far edge changes their local paint geometry; adjacent surfaces must share that edge.
DPI or uniform-scale changes refit geometry. Surface primitives fit their painted
extents and positive border/stroke widths while preserving authored properties and rounded/curved
antialiasing. Rect and Callout paint clips use the same fitted geometry. Text aligns only its final
origin, preserving shaping and glyph advances; its selection paint follows the same delta. Canvas
views align only their root origin, preserving callback metrics, local layer transforms, plot data
and caches. Origin-only policy changes must not rerun a Canvas callback or reshape text.
Changing the policy requests redraw automatically, including the final frame after animations
stop. No forced refresh or layout invalidation is required. All primitive appends preserve the
full world affine, including ancestor zoom and interaction motion; using only the global origin
silently dropped scale/rotation in Icon, Text and Triangle. This fixes the root cause.
Triangle's positive layout dimensions remain geometry at subpixel scales: the SDF constructor
rejects an actually zero/nonfinite area, and rounded hit testing collapses an edge only when its
length is zero. Metal/HLSL preserve short segments and scale their arithmetic when squared
length or area leaves the float exponent range. Coverage uses the actual transformed normal
length. This removes scale-dependent geometry loss and hit/render disagreement at their roots.
The native backend acceptance suite checks analytic lines, stroked paths, SVG glyphs and the
axis edges of Rect, Callout, Checkerboard and Triangle
at 1×/1.25×/1.5×/2×/3× DPI, multiple zoom factors and fractional scroll positions, in both immediate
and retained rendering. It also toggles a CanvasView policy during zoom and scrolling, verifying
that exact callback metrics and its cached recording survive. Those modes use independent renderer
instances so immediate buffer uploads
do not invalidate the retained renderer's persistent state. This fixes the rendering root cause,
not the authored glyph files or layout positions.

`Icon::view_box` accepts either a fixed extent or a reactive `StateCell<Rect>`. Components whose
procedural geometry follows layout must bind the committed extent and rebuild their draw list in
that same coordinate system; leaving a fixed view box under a non-proportional layout resize
distorts strokes and analytic shapes.
`IconDrawCommand::{FillStar, StrokeStar}` compile directly to one analytic Tileink rounded-star
draw each. The command carries center, outer/inner radii, corner radius, rotation, and (for stroke)
width; it must not be approximated with a cached path or multiple wedges. Geometry validation
rejects non-finite values and an inner radius outside `0..outer_radius` before scene construction.

Image identity, path, decoded-pixel cache, renderer `ImageKey`, extend mode, and sampling mode all
belong to `Brush::Image`. Paint elements must not keep parallel image fields. An image resource is
decoded and registered only when its owning paint changes or the element is first initialized;
position, size, and other layout-only dirtiness reuse the existing key. Offscreen capture records
cached scenes into a fresh renderer resource store, so that recording mode republishes active image
resources without manufacturing new keys or decoding them again. `Icon` similarly caches the
runtime Brushes compiled from its draw list, so a size-only scene rebuild cannot decode or register
an image again. Hidden detached Rects and inactive optional paints (zero-width borders or absent
shadows) do not register image resources until they can emit a Canvas operation. This is a root
resource-lifecycle invariant, not a draw-time optimization.

`ImageFit::Cover` adjusts the image pattern's destination to preserve its aspect ratio and center
the crop. The painted shape remains the original rectangle with its own border radii.
Fit changes share the decoded pixels and renderer key. Changing the layout size recalculates
the paint bounds using cached dimensions.
Decoding failures stay cached in the immutable image resource but are returned to every recording
destination. A failed decode or invalid image rectangle must fail recording, never paint an
unregistered image or transparent replacement. Brush coordinates widen before multiplication and
addition; authored gradient geometry and resolved radial extents are validated before conversion.
Fallible Rect/Callout builds publish their cache only after the whole recording succeeds, and clear
paint dirtiness only after that commit. This fixes error suppression at its source.

### Inspector scrolling and virtual rows

Devtools uses a private `ScrollArea<Content>` for its panes and dropdowns. It owns the
clip, vertical offset, wheel and semantic input handlers, and one overlay `ScrollBarY`. The
overlay leaves the entire content width available. Constructing a second bar for a disabled
axis used to allocate unused elements and register another input target on each viewport.
Text inputs still own their own horizontal scrolling. Applications can compose the public
`ScrollBarX` and `ScrollBarY` primitives as needed.

`TreeView` is content-sized and owns hierarchy flattening, retained expansion state, row semantics,
and focus. It materializes every row in the expanded projection, so it is appropriate for bounded
navigation trees but not unbounded inspector or catalog data. It must not own a viewport clip,
translate rows for scrolling, or own scrollbar elements. A bounded tree is composed as
`ScrollArea<TreeView<Row, Item>>`; expansion state synchronously rebuilds the visible flat-row
projection and its full layout height. TreeView intentionally has no expand/collapse animation API.
Put viewport chrome and padding on `ScrollArea::viewport`, and row/content styling on the TreeView.

`VirtualTreeView` retains the same `TreeNode` and `TreeRowMeta` model while placing hierarchy
projection, expansion watches, semantic expansion state, and recycled row identity behind one
interface. Compose it as `ScrollArea<VirtualTreeView<Row, Item>>`, connect the controller once with
`VirtualTreeView::attach_scroll_area`, and bind rows with `items(...)?.bind_row(...)`. IDs must be unique across the complete tree,
including collapsed descendants; invalid initial binding returns an error. Later invalid sources
retain accepted rows and enter an explicit frame failure state until a valid source recovers.
A genuine empty source publishes an empty tree. One projection owner serializes replacements and
node edits, subscribing before initial publication to preserve reentrant source updates. Only the
viewport-sized `VirtualList` pool is materialized; collapsed descendants remain outside the flat
projection. Its `VirtualList` remains a private mechanism: callers style the exposed tree surface
with `surface_color` and never flatten the hierarchy, mutate the row pool, or coordinate expansion
with the virtual list. External authoritative selection uses `VirtualTreeView::controller()` and
`reveal_node`. The controller expands the retained ancestor path and places the bottom of the
row at the viewport's bottom edge, clamped at the start of the list. It keeps the request until
the expanded rows have been measured. It returns `Result<bool>` to distinguish rejected
source/geometry from an unavailable view, target, or viewport. It retains the projection weakly,
so keeping a controller cannot retain a removed view's failure. `row_height` rejects invalid
heights and aggregate extent overflow before changing configuration.
Actual node removal retires the projection's source/node generations, detaches its observers,
and clears its frame failure even when application state retains the widget. A retained controller
then returns false, and the removed view rejects a new item binding. Register this cleanup during
construction; ordinary input-event teardown leaves the live projection intact.
The logical scroll request has priority over the
VirtualList source-change anchor in that same layout transaction, so revealing a collapsed target
cannot be reverted to the previously visible leading row.

Expansion edits now splice only the affected expanded subtree into a keyed contiguous projection.
Hidden node state changes publish nothing; their retained values are read when an ancestor expands.
Guide changes replace only descendants whose ancestor-guide column changed. Unaffected rows keep
their tokens, while shifted resident rows still rebind because the logical index is binder input.
Absolute `TreeRowMeta::top` and `row_height` are derived from the current index/height at binding
and reveal time, so a suffix shift never rewrites every cached row's geometry. Source-vector
replacement remains a full validation/rebuild. Retired node/source callbacks must not change a
new binding even when retained in an in-flight reactive dispatch snapshot.
The Devtools hierarchy also owns its session observers at node scope. Replacing its model retires
the old observer generation and selected/hovered derived bindings before connecting the new
session. Removal retires those observers and reveal errors independently of event setup. A queued
callback from a previous model cannot refresh the current hierarchy.
Row activation reads the current model session too; event setup takes no duplicate session that
could remain bound to the previous inspected target after model replacement.
Reveal checks model ownership both before expanding ancestors and after synchronous observers
return, so an operation retired during expansion cannot publish its late result into the new model.
Keyboard commands resolve under short immutable borrows, then release them before expansion:
expansion publishes synchronously and formerly panicked while the old projection was borrowed.
See [incremental tree projection](incremental-tree-projection.md) for application measurements.

`VirtualList` follows the same ownership boundary: it owns row pooling, logical extents, visible
range calculation, and logical-index anchoring, but it does not own clipping, content translation,
wheel routing, or scrollbar elements. A bounded virtual list is composed as
`ScrollArea<VirtualList<Row>>` and connected once with `VirtualList::attach_scroll_area`; the outer
area is the only scroll model. Attaching disables node-based `ScrollArea` anchoring because recycled
pool nodes do not retain logical item identity. Put viewport chrome on `ScrollArea::viewport` and
row/content styling on `VirtualList::bg`.

The default `ScrollAreaStyle` uses a round overlay. Hovering anywhere in the viewport or
scrolling vertically starts a delayed reveal. Fade-out waits for pointer exit and wheel idle.
Moving onto a thumb or dragging it keeps the overlay visible. Even at zero paint alpha the
thumb retains its hit surface. `setup_styles` validates all dimensions before changing the live
bar. Thicknesses must be finite and satisfy `0 <= resting_thickness <= hover_thickness <= hit_thickness`.

`ScrollArea::controller()` exposes the vertical controller, current offset and committed viewport.
`set_offset` rejects nonfinite offsets and clamps finite requests to the measured range.
List navigation uses `geometry::reveal_offset` to expose the nearest edge. It validates geometry
even when a collapsed viewport or already-visible target needs no movement.

After a positive vertical scroll, ordinary content records visible descendants near the top edge.
Relayout preserves the first surviving anchor, preferring a deeper node at the same edge. An
explicit offset change takes precedence. At the top, newly inserted leading content appears
immediately. Neither top-aligned nor virtualized content needs a descendant index. Taffy's
`content_box_x/y` include the node's parent-relative `layout.location`. Subtract that location
before adding the inset to global `SceneInfo` coordinates.

### Scrollbar geometry

`ScrollBar` exposes one full-rail `background`, a `thumb`, and two independently themeable SDF
triangle arrows. The background is always part of an active scrollbar; use a transparent brush
when it should not be painted. `show_endpoints(false)` is the default. Endpoint triangles use
non-painting `Empty` hit targets, so they never add per-endpoint background draws.
`endpoint_extent` reserves each endpoint's axis length and `endpoint_gap` reserves blank thumb
travel space beside it. Oversized endpoint metrics shrink to preserve an active thumb rail rather
than hiding a genuinely overflowing scrollbar. Background presses page by one viewport, endpoint
activation uses `line_step`, and thumb dragging must use the same reduced travel geometry. These
are one shared axis-neutral geometry contract, not separate vertical and horizontal approximations.
The content viewport passed to `set_viewport_size` exclusively defines max offset, page distance,
and thumb ratio. `set_rail_size` may independently extend the painted/hit-tested rail through a
composite widget's padding; later viewport updates must preserve that override until
`reset_rail_size` is called. Standalone scrollbars normally leave the rail unset so it follows the
viewport.

Measured owners replace viewport, content and optional rail together through `set_metrics`.
Validation precedes all writes and range clamping happens once against the complete new metrics;
this fixes offset loss when a growing viewport temporarily met the old content extent. Individual
size setters remain useful for independent updates and use the same checked transaction. They
return errors for nonfinite/negative dimensions on either axis. Only valid zero extents or a
non-overflowing content range produce an inactive bar. Authored minimum thumb, endpoint, gap, arrow,
line-step and cross-axis metrics reject invalid values even when the bar is inactive. Imperative
parameter changes request the frame that validates and places them. Finite oversize metrics retain
their normal sizing constraints. Geometry ratios and motion use f64 intermediates, avoiding f32
product overflow. Spring drag state keeps the raw displacement in both directions instead of
inverting a rounded asymptotic sample or returning a maximum-float sentinel. These replace the
root invalid-input and transient-range paths rather than adding a temporary adapter.

The inspector commits viewport, content and padding-box rail dimensions together through
`set_metrics`. Invalid dimensions fail the frame. The overlay extends through the padding
while the content viewport determines the scroll range.

### Archived dock and split pane design

Dock event setup validates finite, nonnegative arrow/page increments before replacing policy
or installing motion. Zero is an inert increment; large finite increments reach the normal range
endpoint. Keyboard input uses the accepted values directly instead of repairing invalid steps.
Border reservations use checked f64 subtraction before clipping exhausted padding space to zero.
Overflow tolerates relative f32 layout-rounding residue at the actual scale; it has no one-unit
absolute floor that would hide overflow when a small local layout is transformed.

`gfx_components::split_pane::SplitPane<First, Second>` owns two clipped, statically typed pane
slots and one semantic `Splitter` divider. Its model value is the first pane's normalized share of
the usable main-axis extent after subtracting the live divider extent. Pointer, keyboard,
controller, and semantic `set_value` paths must all use the same constraint resolver. Non-collapsed
values honor both pixel minimums; if the current viewport cannot satisfy their sum, both minimums
degrade proportionally instead of producing negative space. Finite minima are summed in f64 so
their f32 sum cannot overflow and discard a pane; the positive over-budget total needs no zero
recovery branch. Exact `0` and `1` remain explicit
collapse endpoints. Direct dragging is synchronous and derives every sample from pointer-down
geometry plus total displacement. Keyboard, semantic, collapse/restore, and controller moves use
the configured interruptible `MotionPolicy`; an external model write is authoritative and
retires samples from an older animation. Collapse and restore animation transactions alone may
traverse below a pane minimum so they do not stick at the minimum and jump on the final frame; the
bypass is cleared by completion, interruption, external state, and direct drag. A root or divider
resize may update the bound first-pane `flex_basis` from a guarded post-layout hook, and no-op
geometry must not trigger another layout.

The model stores the requested target; animation samples update a separate presentation state.
Commands commit one target rather than writing every animation sample back to application state.
An enclosing `batch` keeps its pending command until source notifications settle, so the component
does not mistake its own deferred target notification for an external interruption. Ordinary
source normalization remains authoritative, and native change callbacks receive the committed,
constrained value. Reentrant replacement/removal stops the previous transaction before notification.
One reactive geometry/presentation snapshot supplies both the displayed semantic value and the
first-pane basis; a no-op geometry sample causes no further layout invalidation.

Styles, keyboard increments, initial model bindings, controller requests, and live axis extents
have checked numeric boundaries. Nonfinite values and negative dimensions/increments return
errors rather than becoming zero. Divider thickness cannot exceed its hit extent. Nonfinite
reactive model writes retain the accepted presentation and reject frame preparation until recovery
or owner retirement. Finite out-of-range fractions still clip to the component range. A real zero
usable extent has no pointer-derived target and preserves the requested share; it never forces a
collapse. Constraint arithmetic uses f64, including the exact-full-minimum budget, and only exact
fraction endpoints collapse. Tiny positive pane shares and animation distances remain meaningful.

Controllers resolve the current model through weak node/widget ownership. Replacing a model
detaches the previous fraction and availability sources; omitting availability creates fresh enabled
state. `fraction`, `set_fraction`, `animate_to`, `collapse_first`, `collapse_second`, and `restore`
return checked results, and animation commands require no `EventCtx`: the normal manager-owned
`NumberMotion` queues the transition. Replacing the motion configuration retires old
samples and settles the current target. Completion of an older track cannot finish a transition
queued reentrantly by its final sample. Actual node removal and widget destruction retire source,
animation, palette, geometry projection, and checked-error ownership independently of event setup.
These changes replace the stale-source and sample-authority mechanisms at their root.

---

## ElementSetup

Every widget should implement `ElementSetup`, splitting initialization across four hooks. `setup` calls them in a fixed order:

```
setup_styles → setup_model → setup_theme → setup_events
```

```rust
impl ElementSetup for MyWidget {
    type StyleArgs<'a> = MyStyle;
    type ThemeArgs<'a> = &'a MyTheme;
    type ModelArgs<'a> = MyModel<'a>;
    type EventArgs<'a> = MyEvent<'a>;

    fn setup_styles(...) { /* layout, size, radius, static styles */ }
    fn setup_model(...)  { /* text content, data bindings, visible bindings */ }
    fn setup_theme(...)  { /* bind palette → stateful theme tokens */ }
    fn setup_events(...) { /* click, keyboard, animation, etc. */ }
}
```

### Separation of concerns (required)

| Hook | Put here | Do not put here |
|------|----------|-----------------|
| `setup_styles` | flex direction, gap, padding, size, radius, border width, font size | event registration, theme color bindings |
| `setup_model` | text assignment, `.visible(&state)`, `.text(&derived)`, `.color(&brush_state)` | layout properties |
| `setup_theme` | palette → stateful token bindings (`bind_brush`, `bind_cell`, etc.) | events, layout |
| `setup_events` | `on_activated`, `on_clicked`, `on_pos_update`, keyboard handlers | styles, theme bindings |

**Do not register events in `setup_styles`. Do not set styles in `setup_events`** unless explicitly approved.

Static geometry defaults, including a component's standalone corner radius, belong in
`setup_styles`. An application-owned reactive corner-radius token is paint-only geometry and may be
bound in `setup_theme`; it must not write taffy layout or register events.

External component crates use `gfx_ui::testing::with_build_context` for deterministic unit tests
that must build and inspect a real generated widget hierarchy. Framework-private registries remain
encapsulated; do not duplicate an incomplete `BuildContext` fixture in each component crate.

### Args type design

- Use `()` for hooks that need no arguments.
- Borrow external state with `&'a StateCell<T>`, `&'a State<T>`, `&'a DerivedCell<T>`, etc.
- Group related style / model / event fields into structs (e.g. `RadioStyle`, `RadioModel`, `RadioEvents`) to keep signatures clear.

### Calling child setup

Chain child setup from a parent's `WidgetInit::init` or `setup_styles`:

```rust
self.radio.setup_styles(RadioStyle { ... })?;
self.radio.setup_model(RadioModel::new(outer_color, inner_color, checked))?;
self.radio.setup_events(ctx, RadioEvents::new(on_select))?;
```

Or call all at once:

```rust
self.radio.setup(ctx, style, theme, model, event)?;
```

### Helper functions (reuse)

Keep setup helpers **close to the widget** by default. When implementing a component, define private reuse functions on the same `impl` block that owns `ElementSetup` — not in a separate module upfront.

```rust
impl ElementSetup for FormControlsPage {
    fn setup_styles(...) { ... }
    fn setup_theme(...) { ... }
}

impl FormControlsPage {
    fn bind_brushes(&mut self, theme: &DerivedCell<AppTheme>) { ... }
    fn section_title(text: &mut Text, title: &str, brush: &Derived<Brush>) { ... }
}
```

Use these for logic shared across `setup_styles`, `setup_theme`, `setup_events`, or page-private sub-widgets in the same file.

**Extract to a shared module only when two or more widgets need the same logic.** Move helpers out when a second unrelated component would otherwise copy them:

| Scope | Where helpers live | Example |
|-------|-------------------|---------|
| One widget / one page | Private fns on the widget's `impl` | `ScrollArea::add_root_hit` |
| Multiple widgets | Shared module | `src/devtools/widgets/dropdown_panel.rs` → `wire_open_transition` |
| Library-wide | Shared module | `src/devtools/widgets/geometry.rs` |

Do not create a shared module for helpers used by a single widget "for organization" — that adds indirection without reuse. Do not duplicate the same helper in two widget files when one shared function would keep them aligned.

---

## File and Module Organization

### One component per file (required)

**Each component gets its own file.** A file contains one `Widget` / `#[component]` struct and its `ElementSetup` Args types, helpers, and `impl` blocks. Do not put multiple components in the same file.

```
src/devtools/widgets/
  dropdown_button.rs
  dropdown.rs
  input.rs
  scroll_area.rs
  select.rs
  virtual_list.rs
```

Selection displays derive from the same authoritative data used by their rows and declare both source and selection dependencies. A missing selection has
an explicit absent state; do not display another item's label or invent a catalog entry.

Shared logic that is not a widget (e.g. `bind_brush`, palette definitions) lives in separate modules (`theme.rs`, `bind.rs`), not mixed into component files.

### Archived component design notes

`curve_chart` is the reusable multi-series curve boundary. A validated series owns its stable legend
label, color, and finite strictly ordered points. The component owns committed-pixel projection,
nearest-line pointer hit testing, hover-only emphasis, hovered-series paint ordering, and
shared-timeline pointer/keyboard inspection. Curves have no persistent endpoint or sample markers;
only inspected samples receive circular focus points, whose radii remain logical pixels under
responsive non-uniform layout. Hosts may bind an optional typed X range; the component projects it
in the same committed-pixel domain as the series and paints a translucent interval with explicit
boundaries without changing point inspection. Hosts may bind the published hovered-series state into their own
paged, wrapped, or virtualized legend; legend layout and domain-specific copy stay outside the plot
component.

### When to split further

If a single component file grows too large, split **non-widget** helpers into a sibling module (e.g. `input/editor.rs` for buffer logic), not by cramming another component into the same file.
Input follows this rule: `input/commands.rs` declares the public editing commands,
`input/edit_controller.rs` owns editing transactions and availability, `input/history.rs` stores
undo snapshots, `input/editor.rs` contains display-buffer primitives, and
`input/interaction.rs` wires pointer, keyboard, IME, and semantic value events.
Glyph hit testing, cursor ranges, selection geometry, highlight paint, and selected-text extraction
belong to core `Text`; Input consumes its `TextSelectionHandle` and must not add an Input-local
selection module.
Input owns one private, fixed content viewport inside its outer Rect. Root border and padding define
that viewport; Text, Text-owned selection, and the caret move together behind its clip, while
horizontal and vertical scroll extents use the same viewport size. Editable Text is unwrapped and
non-shrinking because Input is a single-line control; authored overflow becomes horizontal scroll
content instead of a second visual line. The outer Rect clip remains a separate rounded inner-border
boundary. Do not replace the content viewport with `TextOverflow::Clip` or the outer Rect clip: the
former moves with the scrolled Text and excludes the caret, while the latter does not reserve
padding.
Input selection overflow delegates continuous motion to the shared core `EdgeAutoScroll`; Input
keeps only event wiring and post-layout Text hit testing. Do not introduce a second Input-local
selection or edge-velocity implementation.

`ColorPicker` owns one RGBA value across its saturation/value plane, hue and alpha bars, HEX input,
and preset swatches. Pointer drags emit continuous preview changes and exactly one committed value
on release; HEX submission and preset activation emit one change and one commit immediately.
`ColorPickerPalette` owns every theme-dependent surface, border, input selection, icon, and
interaction color. Applications bind one reactive palette through `ColorPicker::bind_palette`;
overriding only visible outer surfaces while leaving nested controls on component defaults is not a
valid theme integration.
The HEX footer keeps its editable value centered and exposes separate semantic increase/decrease
buttons that move hue by one percent in the arrow's visual direction while preserving saturation,
value, and alpha. Stepping equal RGB deltas is forbidden because it preserves hue and leaves the
hue thumb visually frozen. Preset swatches are fixed square controls and never shrink into
rectangles. The palette measures its own laid-out width, derives one shared square item size, and
reduces the visible preset count when the preferred set cannot fit; applications must not hard-code
a second responsive palette policy. Arrow, swatch, palette-add, and available eyedropper controls
share animated hover, press, and keyboard-focus feedback through
`color_picker/interaction_visual.rs`. The alpha
checkerboard uses the core `Checkerboard` element instead of materializing one icon command per
cell. SV, hue, and alpha indicators use responsive percentage anchors; they must not derive
positions from hidden-popover mount dimensions because those dimensions can be zero.
Hue and alpha thumbs center on the bar cross-axis with `(bar_width - thumb_width) / 2`; pinning
their left edge to the bar is invalid whenever an application configures a wider or narrower thumb.
Application-owned platform sampling and palette persistence attach through request callbacks rather
than adding native or storage dependencies to the public component. The eyedropper affordance is
hidden until an application installs `on_eyedropper_requested`; a visible but inert sampling button
is not allowed. Color-space conversion, formatting, and parsing stay in `color_picker/value.rs`;
interaction feedback stays in `color_picker/interaction_visual.rs`; bundled vector path conversion
stays in `color_picker/icons.rs`; the component file owns retained presentation and color-edit
transactions.

---

## Aligning Similar Components (required)

When two components solve the same or overlapping problem, **keep their logic and code aligned**. Do not maintain parallel implementations with divergent branches — bugs and behavior drift to only one side.

### What to align

- Data flow and state shape (same fields, same `State` types)
- Lifecycle hooks (`before_compute_layout`, `on_visible`, animation setup)
- Positioning, scrolling, pooling, and visibility rules
- `ElementSetup` structure and Args naming

### How to align

1. **Compose** — wrap the shared piece instead of reimplementing it.
   - `DynDropdown` uses `VirtualList` for row pooling and both dropdown variants use `ScrollArea`
     for viewport scrolling; neither duplicates those algorithms.
   - Static `Dropdown`'s retained content container owns its vertical row stack; option orientation
     must not depend on each consumer or on the surrounding viewport's flex direction.
2. **Share composition and functions** — extract the common implementation once.
   - `Dropdown<Trigger, Row>` and `DynDropdown<Trigger, Row>` both own their trigger and portal
     panel directly; neither exposes internal panel wiring through dynamic trait objects.
   - The private `dropdown_panel` module centralizes trigger activation, anchor positioning, and
     open/close transitions for both variants. It owns their accepted measurement snapshot and
     fixed viewport properties; widgets and menu navigation must not duplicate its height cells.
   - `scroll_bar::ScrollBarStyle` is the single thumb geometry/visibility contract for
     `ScrollArea`, `Dropdown`, `DynDropdown`, ListBox, Select, ComboBox, ActionMenu, DataGrid, and
     virtualized tree/list views. It separates `hit_thickness` from the painted
     `resting_thickness` and `hover_thickness`, so a compact rail can expand toward the content
     without moving its trailing edge or shrinking its pointer target. `thickness_transition`
     animates only the painted geometry; wheel-only activity keeps the resting thickness.
     `ScrollBarVisibility::OnHover`
     supports independent optional show and hide delays; leaving the thumb during the show delay
     cancels its reveal. `Always` remains the compatibility-preserving default. Higher-level
     component palettes own the thumb color because
     color remains a theme token rather than layout style. Generic dropdowns set a fixed color with
     `scroll_bar_color` or retain a reactive `StateCell<Color>` binding with
     `bind_scroll_bar_color`.
3. **Mirror structure** — `setup_styles`, `setup_events`, and animation callbacks should read the same way; differences should be minimal and documented (e.g. fixed `Vec` rows vs dynamic `VirtualList`).
4. **Fix both** — when changing behavior in one sibling component, update the other in the same change unless there is an explicit, documented reason not to.

### Anti-patterns

```rust
// BAD: copy-paste with slightly different conditionals
if use_virtual {
    // one scrolling algorithm
} else {
    // nearly the same algorithm, already diverging
}

// BAD: DynDropdown reimplements row pooling inline instead of using VirtualList

// GOOD: one scroll owner, with static or virtualized content
pub struct DynDropdown<Row> {
    pub list: Box<ScrollArea<VirtualList<Row>>>,
    // shared dropdown shell state (bg_x, bg_y, show, ...)
}
```

Before adding a second component, ask: can this be the same component with a parameter, a trait impl, or composition over an existing one? If two files must exist, shared logic belongs in a helper module or on the base type — not duplicated with `if` branches at call sites.

See `dropdown.rs`, `dropdown_panel.rs` and `virtual_list.rs` under `src/devtools/widgets/`.

### Popup motion

Dropdown, DynDropdown, Select, ComboBox and ActionMenu share `popup_motion`. Select, ComboBox and
ActionMenu default to 200 ms scale/fade on both entry and exit. Native rendering reproduces
[Ant Design's slide motion](https://github.com/ant-design/ant-design/blob/master/components/style/motion/slide.ts):
80% to 100% scale on the placement axis with 0 to 1 group opacity, enter
`cubic-bezier(0.23,1,0.32,1)` and exit `cubic-bezier(0.755,0.05,0.855,0.06)`. The origin stays
on the edge nearest the trigger after collision flipping; animation never changes intrinsic
height, row positions or the scroll viewport. Fractional paint stays unsnapped until settled.
Reversing an in-flight transition starts from its current sample, without resetting to an endpoint.
Logical close immediately disables the panel subtree and removes it from semantic snapshots;
presentation remains until the exit endpoint. Parent hiding and unmount cancel owned motion.
Hiding during an exit also retires presentation immediately, since the canceled completion cannot
do so later; reopening then performs fresh visibility and anchor setup. Background, text, icons
and option geometry share the surface view transform rather than scaling the Rect alone.
`Instant` and zero duration are synchronous and allocate no animation.

`PopoverEventArgs::transition(...)` opts custom selection/menu composites into the same motion.
Generic Popover defaults to no motion so calendars and independently animated configuration
surfaces keep their own presentation policy. Applications must remove their extra sliding/reveal
tracks when opting in. Tests cover entry/exit/reversal, instant/zero duration, unmount, resolved
origins, fixed layout, and closing subtree hit/focus/semantic exclusion.

### Selection surfaces built on Dropdown

Use the raw `Dropdown<Trigger, Row>` only when the application intentionally owns row activation
and keyboard policy. Use `ActionMenu<Trigger, Item>` for menu semantics, separator skipping,
Arrow/Home/End focus navigation, check items, mutually exclusive radio groups, and nested submenu
state. Use `Select<Row>` for non-editable single selection with a `DropdownButton` trigger,
active-descendant navigation, typeahead, and a reactive selected index. Use `ComboBox<Row>` for an
editable `Input` trigger with filtering, highlighted/selected state, Arrow navigation, Enter
commit, pointer focus preservation, and listbox semantics.

Both components compose the concrete generic Dropdown shell. They must not replace ordinary typed
composition with a dynamic host merely to avoid generics, expose the sealed adapter, move rows to a
window registry, or copy panel positioning and dismiss-scope behavior. A generic
ActionMenu trigger remains application-owned and is initialized through `trigger_mut()`, which
returns its `Box<Trigger>` because `ElementSetup` setup hooks use boxed receivers. ComboBox owns and
initializes its Input; applications style it through `input_mut()` and must not register Input setup
hooks a second time.

`ActionMenu<Trigger, ActionMenuRow>` is the product-ready path. `ActionMenuStyle` owns the standard
surface geometry, `ActionMenuPalette` owns every surface/row color, and `menu.rows()` creates typed
action, command, check, radio, and separator descriptors. `ActionMenuRows::command` binds its live
label, shortcut text, availability, checked indicator, and activation to one `gfx_ui::Command`.
`bind_corner_radii(surface, item)` replaces the static surface and standard-row radii with
application-owned reactive aliases. The menu retains shared aliases rather than snapshots, so
mounted rows and rows later created by `menu.rows()` update while the menu is either open or closed.
Custom `Item` implementations remain responsible for their own corner geometry.
The standard row minimum width excludes both panel padding and border on each side, so row hover
corners remain symmetric within a bordered menu. This fixes the panel-box width calculation rather
than relying on a borderless menu as a visual workaround.
A check or radio descriptor must use the same
`StateCell` for both its visual indicator and `ActionMenuItemKind`; the factory enforces that
relationship. Separators are compact rows containing a real one-pixel `Rect`, never text made from
box-drawing characters. Keep the generic `ActionMenu<Trigger, Item>` path for applications that
intentionally own all row visuals or need a row type that statically owns a nested submenu.

`Button` owns a single-line, shrinkable text label clipped to its available inner width. Its
initial line height is `font_size + 4`; reactive typography can replace both metrics. This fixes
long account/command labels painting outside fixed-width triggers while preserving the full
model label as the accessible name and leaving intrinsic-width buttons content-sized.

`Button::set_label_weight` lets applications express action hierarchy without accessing internal
Text nodes. Model rebinding preserves that authored weight and the complete accessible label.

`Button::bind_corner_radius` binds the button background and its focus-visible border geometry to
one reactive component token. A Button without this binding keeps its static `ButtonStyle`
default, preserving the standalone component contract.
`Button::set_label_vertical_offset` applies an explicit signed optical correction to the label's
relative position without changing the Button's flex box or sibling layout.
`ButtonModel::icon` and `ButtonModel::reactive_icon` present an application-provided SVG inside the
same Button interaction, availability, focus, and theme pipeline. Text-only and icon-only presentation hide the inactive child so it does not participate in layout.
`ButtonModel::icon_text` presents a leading SVG and visible label with a 4 px gap and the authored
horizontal padding. Both children belong to one semantic button and one interaction surface.
Rebinding between presentations resets the gap, padding and child visibility. This supplies proper
icon-and-label composition without replacing arrows with font glyphs or splitting one action into
separate hit targets. Icon buttons
must supply an independent fixed or reactive accessible name. SVG assets should use `currentColor`
so the shared foreground states remain authoritative. Icon-only presentation centers against the
complete Button hit target and does not inherit text horizontal padding; retaining that padding can
create negative flex space and offset icons inside compact square controls.

`ContextMenu<Target, Item>` is the pointer-positioned composition of the same ActionMenu. It opens
on secondary-pointer down at the event's window coordinate and on the ContextMenu key or Shift+F10
at the target's lower-left edge. Its point anchor uses the shared popup collision algorithm with a
zero trigger gap, so it flips and clamps at window edges. ContextMenu must remain a thin trigger
layer: rows, Command binding, menu semantics, focus navigation, nested submenus, dismissal, theme,
and portal ownership all come from ActionMenu rather than a parallel menu implementation.

`CommandPalette` composes `Modal`, `Input`, `VirtualList<ActionMenuRow>`, and the core scoped
`CommandCatalog`; it must not duplicate command routing, modal focus/dismissal, or row pooling.
Own the palette as a concrete `#[child] #[portal]` field in a viewport-sized component, call its
normal `ElementSetup` phases once, and register an application command whose handler calls
`CommandPaletteController::open`. Palette rows are mounted once and rebound from the filtered
command state; activation handlers must read `VirtualListRowBinding::index()` at dispatch time.
Rows present shortcuts from `CommandCatalogEntry`, so runtime Keymap overrides update the next
catalog snapshot without mutating command defaults. Standard ActionMenu surfaces that consume a
catalog use `ActionMenuRows::catalog_entry` for the same effective-shortcut presentation.
Closing the modal clears its catalog, filtered rows, highlight, and per-command presentation
watchers. The catalog must not outlive the modal session because a command handler may retain the
palette controller and otherwise form a strong reference cycle. Reopening installs observers for
the new routed snapshot, so a normally closed palette does no background filtering work.
`CommandPaletteStyle` owns geometry and `CommandPalettePalette` owns the complete light/dark color
contract. `bind_palette` keeps the mounted backdrop, panel, search field, scrollbar, and pooled rows
attached to a reactive application theme token. Applications may assign automation IDs through
`search_input_mut()` and `results_mut()`;
the component does not install globally unique IDs itself. Its single-line search Input centers its
text on the cross axis rather than inheriting Input's multiline-compatible start alignment.

`ShortcutRecorder` composes `Button` rather than duplicating its interaction and visual states.
While recording, its focused input target owns `Interaction::KEY_CAPTURE`, so Escape, Tab, Enter,
Space, and existing command shortcuts reach the recorder before framework routing. A complete key
press/release transaction remains captured after a successful edit; this includes a VirtualList
row refresh between key-down and key-up. The press's physical code owns release matching when
available, so modifier release cannot change a shifted logical character and strand capture.
Escape cancels, unmodified Backspace/Delete explicitly unbind, and rejected conflicts keep
recording active. Blur and row reuse always relinquish capture.

`KeybindingEditor` composes `Input`, `VirtualList<KeybindingEditorRow>`, `ShortcutRecorder`, and
`Button`. It receives the active routed `CommandCatalog` and window `KeymapProfile` through
`KeybindingEditorController::refresh` or `load_catalog`; it does not create a second command store.
`load_catalog` projects profile overrides onto the catalog's effective shortcuts in one linear
pass, so an explicit catalog built from Command defaults still presents the loaded window binding
while retaining those defaults for Reset.
`bind_palette` replaces the static setup palette with one reactive application token; the editor,
search field, scrollbars, mounted virtual rows, recorders, and Reset buttons must all follow that
token without rebuilding the command model.
Each virtual row uses two text lines: the command label, followed by one secondary row containing
the command ID and override status. Do not stack status as a third line; fixed-height virtual rows
would clip that metadata or collide with the divider at compact densities.
Pooled rows install handlers once and read reactive command identity when dispatched. Successful
record/reset operations update the window Keymap immediately, then call the optional profile
persistence callback with the complete deterministic profile. Persistence failure is presented in
the editor and does not roll back the valid in-memory binding. Search reuses the same command
metadata ranking as CommandPalette. Style and palette contracts live in the component's dedicated
theme module; filtering/model projection and row composition remain separate responsibilities. Its
single-line search Input uses the same centered cross-axis alignment as CommandPalette.

Use `ButtonModel::from_command` when a Button exposes the same reusable command. The button binds
the command's label and enabled state and invokes the same handler as shortcut and automation
routing. `ButtonModel::new(label).command(&command)` keeps an explicit visual label. Adding
`.enabled(&local_state)` combines that local constraint with command availability; neither source
can visually enable a command button while the other source is disabled.

`Select` defaults to the product-ready `Select<SelectRow>` specialization. `SelectStyle` owns
trigger, popup, row, and rounded scrollbar-thumb geometry; `SelectPalette` covers trigger
focus/hover/press/disabled state plus popup, scrollbar-thumb, and option states; and
`select.options()` creates descriptors whose value, visible label, typeahead text, and availability
remain distinct. A standard row fills the live panel content box and carries no authored pixel
minimum; snapshotting the setup-time panel width makes a later responsive contraction clip the
row's trailing rounded interaction surface. The selected index can be component-owned or a shared
`StateCell<Option<usize>>`. The placeholder remains a reactive `State<String>` after event setup;
`placeholder_state()` may update it without rebuilding the Select, and the selected label continues
to take precedence until selection is cleared. Focus stays on the trigger while the popup is open, so options use
active-descendant semantics and `on_activated_preserving_focus` rather than entering the Tab order.
Post-layout reveal requests are one-shot and originate only from opening or keyboard navigation;
pointer hover may update the active descendant but must preserve a partially visible row and the
current popup scroll offset.
Keep `Select<CustomRow>` for applications that intentionally own option rendering.

`ComboBox` defaults to the product-ready `ComboBox<ComboBoxRow>` specialization. `ComboBoxStyle`
owns input, popup, and row geometry; `ComboBoxPalette` covers input focus/disabled state plus popup
and option states; and `combo.options()` creates descriptors that share those reactive tokens.
Standard ComboBox rows follow the same live content-box width contract as Select rows; application
panel-width bindings must not leave an authored row minimum behind.
`item_with_model` keeps the committed value independent from the visible label, secondary label,
search text, and reactive availability. Descriptor presentation state is bound only after the final
item vector is assembled, so sorting or reordering descriptors cannot associate selection with the
wrong row. `ComboBoxRowModel::reactive_secondary` accepts application-owned supporting copy and
hides the secondary slot while that live string is empty; use it for capability reasons that change
with another field rather than rebuilding the option list. `ComboBoxController::reset` clears the
visible editor value, filter query, highlight,
selection, popup, and scroll offset as one programmatic transaction without invoking user-change
callbacks; applications must use it instead of clearing only the Input value and leaving a stale
filter behind. Keep `ComboBox<CustomRow>` for applications that intentionally own option rendering.

`ListBox` defaults to the product-ready `ListBox<ListBoxRow>` specialization. `ListBoxStyle` owns
the surface, row, and scrollbar geometry; `ListBoxPalette` owns surface, focus-border, scrollbar,
and option colors; and `list_box.options()` creates descriptors whose highlighted and selected
presentation follows the final descriptor order. This is especially important for multiple
selection because each standard row derives its indicator from the shared `State<Vec<usize>>`.

Both ListBox variants use one node-owned, replaceable selection binding. Replacing a model replaces
the entire selection input; omitted selection is fresh internal state. Mounted presentation reads
the current source through a stable invalidation edge, without retaining old state subscriptions or
mirroring the complete vector. Input retains the selection model it started with and stops later
highlight/notification/scroll work if application observers replace that model or retire the policy.
The stable invalidation edge is a declared derived dependency on the current selection. Within an
explicit batch, forwarding it through an ordinary watcher is incorrect: an earlier application
watcher could read the old row projection after the selection already changed. Source replacement retires the old
dependency before binding the new one; this fixes notification ordering at its producer.
Selection handlers receive the committed value after synchronous normalization, with no state
borrow held while application code runs.

Static ListBox event setup replaces the whole row collection. Prepare all rows, presentation and
native callbacks under construction ownership before changing the accepted rows or policy; a
preparation failure preserves the existing list. Commit retires old input before old row teardown,
then completes every teardown and propagates cleanup errors while keeping the new collection
installed. Root native handlers are registered once and resolve the current policy per dispatch.
Standard presentation bindings belong to row nodes, so event-only teardown preserves selection
updates; actual row removal clears their producers even when application code retains an output.
Node cleanup is registered during construction and also runs on destruction without event setup.
Removed lists reject model/style/theme/palette and scrollbar-source rebinding.

Replacing static rows invalidates the old measured-height cache. Until the new layout publishes
measurements, page navigation has no page target; ordinary directional navigation still works.
Ordinary navigation queues a reveal of the committed highlight. Consume it after current layout
publishes row geometry and scroll metrics, before projecting child positions; a zero viewport keeps
the request pending. Later pointer ownership or model replacement cancels it. This fixes early
input on newly installed rows without falling back to zero or retired geometry.
New rows also inherit the stored interaction transform, so rebuilding a collection during motion
cannot leave its incoming rows outside the parent's paint and hit-test coordinate space.

Keep `ListBox<CustomRow>` for application-defined presentation. It still owns the clipped viewport,
vertical scrollbar, focus root, active descendant, single/multiple selection policy, bounded
Arrow/Home/End/Page navigation, typeahead, and scroll-to-highlight behavior. Custom rows are
constructed from `ListBoxItem` setup tuples and must not implement a second keyboard-selection
policy; applications may override the surface palette or set/bind the generic scrollbar token.
Page navigation consumes measured row heights only when it has a live highlighted origin.
Non-finite or negative page geometry returns an event error before changing the highlight;
a zero-height viewport performs no page movement. Hidden zero-height rows retain their logical
indices. Distances accumulate in f64, removing both overflow and the old fabricated one-row page.
Use `VirtualList<Row>` when row count requires pooling. Virtualized ListBox selection should compose
that existing primitive rather than adding pooling branches to the static component.

`VirtualListBox` standard rows fill the live viewport with no construction-width minimum; resizing a percentage-width owner must also shrink row hover and hit regions.

`VirtualListBox` is that composition for large collections. Its `ScrollArea<VirtualList<Row>>`
owns scroll geometry and clipping while `VirtualList` owns pooling and extent-based index scrolling.
The public viewport ID owns the ListBox role, logical item count, index-scroll action and native
focus/input. The pooled content is structural. Composite focus/keyboard adapters belong to the
replaceable event policy, so DataGrid reconfiguration uses the ordinary ListBox installation and
does not clear or rebuild scroll chrome, or retain callbacks from an earlier model.
The ListBox layer then adds logical-index
selection, active-descendant focus, bounded keyboard navigation, typeahead, and standard
`ListBoxRow` presentation. `standard_items` is the product path; `VirtualListBoxEvents::from_data`
plus `mount_row` is the custom-row path. A pooled row owns one `VirtualListRowBinding` for its whole
lifetime. The binding changes before the row binder runs and is rolled back if that binder fails,
but this rolls back only logical identity. A binder returning `Err` must leave reusable widget
and application state unchanged; the framework cannot undo arbitrary binder/observer side effects.
This preserves the identity/retry contract without claiming content rollback.

Replacing `VirtualListBoxModel` replaces the complete selection input: omitted selection creates
fresh internal state. Mounted row presentation, selected semantics, active-descendant selection
and native input resolve the current model instead of capturing the state from event setup.
Each input transaction retains that model's lifetime and stops highlight, application notification
and activation work if a synchronous observer replaces it. Source remapping subscribes before
initial selection normalization, since normalization can invoke application observers that change
the item collection. Selection invalidation has one stable edge; it does not copy the entire
selection into a second presentation vector or accumulate subscriptions to retired models.
Native root handlers are installed once and resolve the current event policy on dispatch.
Event teardown retires policy/source callbacks while preserving the live selection subscription;
node removal and destruction also detach selection and theme producers, including when event
setup was omitted. Removed nodes reject setup and palette rebinding. These ownership boundaries
fix the old captured-state and missed-notification causes rather than deferring synchronization.

ListBox surface and nested scrollbar style requests are checked before mutation in both static
and virtual collections. Virtual rows also require the extent index's finite height of at least
one logical pixel; a zero-sized viewport is valid and distinct from an invalid row estimate.

`standard_items(...).label_font_metrics(size, line_height)` binds primary option labels to
application-owned `DerivedCell<f32>` metrics. Standard `ComboBoxRow` and `ListBoxRow` expose the
same direct `bind_label_font_metrics` contract. These bindings retain the complete derived owners
and override only primary-label typography; colors, selection, availability and feedback remain
under their existing authority. Omitting the binding preserves the configured row style. Applying
it during one-time row setup ensures newly materialized and recycled rows share the current metrics
without rebuilding the collection. This fixes fixed default option sizes diverging from themed
composite triggers.

`on_activation_message` observes every enabled option activation, including an already-selected
single-selection row; use selection handlers only when the application needs an actual selection
transition. An external editable composite may bind `active_descendant_target` to its focused Input
while keeping the ListBox's logical highlight and pooled-row semantics authoritative. Before the
composite moves the highlight, that target falls back to the selected row so opening a preselected
picker never publishes an empty active descendant.

Pool slots must install handlers only from their one-time mount callback. A handler reads
`VirtualListRowBinding::index()` when dispatched; it must never capture the index from a particular
bind. Presentation that must update on every rebind uses `VirtualListRowBinding::map`; the derived
cell follows framework-owned identity without allowing application code to mutate that identity.
Item binders update only reusable model/theme data. Re-registering events from a binder leaks
parallel handlers and lets an old logical item respond after recycling.

`ItemFeedback` is the palette-independent interaction controller for custom collection rows. It
combines explicit `ItemState` (`highlighted`, `selected`, `enabled`) with transient pointer,
keyboard-focus, and press progress, then emits `ItemVisualState` for application paint. It never
owns selection or business data. Pooled rows call `rebind` after logical identity changes; rebind
retires focus and press owned by the previous item, preserves a physically hovered enabled slot,
and clears hover when the new item is disabled.
The identity, availability and transient resets commit inside one explicit state batch. Visual
observers therefore see a complete replacement; a reentrant `rebind` owns the final state rather
than being overwritten by an older request's trailing interaction writes. Feedback transitions
finish at exact unit endpoints, including changes smaller than `f32::EPSILON`. A removed animation
trigger stays inert instead of manufacturing a synchronous endpoint update as a fallback.

`VirtualList::item_height` is the fixed-height fast path: extent, row offset, visible range, and
semantic index scrolling use O(1) arithmetic with no per-item height storage.
`VirtualList` requires its owning `ScrollAreaController` before event setup, reorder setup or
layout. Attachment validates the content identity; missing or mismatched ownership returns an
error before installing semantic actions. `ScrollAreaController::viewport()` returns `None` until
the first layout and `Some` for every published size, including zero. Only a published positive
viewport materializes rows. After layout, compare the committed viewport's buffered row range
(including reorder overscan) and resolved width against those actually prepared. Only a changed
range or width requests a bounded same-frame stabilization pass; a height-only resize with the
same rows must not invalidate the whole frame. Initial publication, collapse/reopen, clamped
scroll offsets and reentrant width updates follow this same comparison. Intrinsic measurement
corrections retain their independent retry, so provisional geometry never reaches presentation.

Item sources, width/invalidation subscriptions, incremental height journals and row identities
belong to the list node. Event-only teardown preserves them; node removal and widget destruction
retire them, including notifications already captured for dispatch. Row unmount retires its identity
before application cleanup, and a failed binder cannot restore identity after that retirement.
Configuration that installs subscriptions or publishes bound output rejects a removed node.
Authored fixed heights and measurement estimates validate at configuration; reactive widths and
resolved per-row heights validate during frame preparation. Invalid replacements preserve the
accepted policy instead of silently selecting another geometry source.

`VirtualList::item_height_by` enables arbitrary indexed heights and deliberately reruns its resolver
for all rows on source invalidation. The typed `VirtualListItems::item_height_by` builder instead
caches pure row/index-derived heights: keyed updates resolve only replaced rows, and structural
changes retain a cached height only when its complete input token and index still match. Ordinary
`State<Vec<T>>` retains full-invalidation semantics. External captured dependencies require
`watch_invalidate` or `invalidate_rows`; changing another row does not invalidate this row's height.
Resolvers must return finite heights of at least one logical pixel.

Internal typed-source and projection resolvers propagate missing row identities as errors rather
than encode them as `NaN`. Resolution, numeric validation, and index replacement commit together;
a failed resolution preserves both the prior cache and its geometry for a real retry. Pure public
height callbacks continue to return their authored numeric height.
Page navigation validates its live row and viewport, uses the requested direction's actual extents,
and performs no movement for a zero viewport. Invalid geometry is an error, not a one-row page.

Precomputed extents use a contiguous sum tree. Sparse height replacement, offsets and visible-range
lookup are O(log n); total height is O(1). Dense replacement rebuilds in O(n) when that is cheaper
than k point updates. Actual child sums are recomputed on replacement, so shrinking a huge row
recovers small neighbor heights that floating delta accumulation could permanently lose. This is
a root-cause numerical fix shared with measured extents. All row positioning,
keyboard ensure-visible behavior, Page navigation, scroll anchoring, and semantic
`scroll_to_index` must query this one extent index rather than repeat `index * height` arithmetic.
When an owning composite publishes the user-facing collection role, use
`VirtualList::forward_index_scroll_semantics` to expose the same indexed-scroll contract on that
semantic root; do not reconstruct the pooled body's row geometry in the wrapper.
When rebuilt extents move content above the viewport, retain the first visible logical row and its
intra-row offset, then apply the corrected scroll offset only after the scrollbar receives the new
content extent.

`VirtualList::bind_content_height` publishes the authoritative indexed content extent during layout,
including estimates after source resets and corrections after intrinsic measurement. Compact
viewport consumers bind their preferred height to that state and apply an independent maximum;
measurement corrections invalidate provisional frames before presentation, rather than relying
on native post-layout event delivery. Hidden layouts preserve valid estimates/corrections.

`VirtualList::measured_item_height` is the intrinsic-content path. Unmaterialized items use one
validated estimate; materialized rows retain `height: auto`, and their Taffy outer height (including
vertical margins) becomes a sparse correction over that estimate. A sparse sum tree keeps
point updates, prefix lookup, and offset-to-index search O(log n) without allocating one widget or
one correction per logical item up front. Measurement changes capture the current extent anchor,
update all visible rows as one batch, and request a renderer stabilization retry. The corrected
layout must complete before present, not appear as a second visible frame. A row-width change
invalidates every old correction because intrinsic text wrapping used a different constraint, then
applies the current visible measurements in the same transaction. Keyed content updates discard
only the replaced rows' corrections; unaffected offscreen measurements survive. Generic indexed
binders also discard a correction when its source or view index changes. Ordinary vector mutation,
source/binder replacement and explicit presentation invalidation reset all corrections. Fixed,
precomputed, and measured policies share one row pool and binding lifecycle.

`DataGrid<T>` is the product table built on that composition. `DataGridColumn<T>` owns a stable
column ID, header, reactive width, cell formatter, alignment, optional per-item cell background,
and optional comparator. Cell backgrounds are resolved only when a pooled visible cell binds, so
styling one column must not format or inspect every logical row. The grid
retains source indices as its public selection identity and stores a separate source-index
permutation for sorting; changing sort order must never transfer selection to another source row.
External selection is normalized for bounds, availability, uniqueness, and single/multiple mode.

The grid owns installed source and scroll subscriptions through its actual node lifetime.
Construction registers cleanup even when event setup is omitted; removing the node or dropping
the widget retires the installation, releases its subscriptions and theme bindings, and closes the
shared editor. Dropping native event handlers alone preserves the live model. Reinstalling events
retires the previous installation before its captured values are dropped; callbacks already copied
into a notification stop when their installation is retired. An unfinished installation also
releases its handles and failures. Horizontal width clamping and active-cell reveal have separate
error owners, so recovery of one operation cannot clear the other's failure. Invalid reactive
scroll extents retain the last accepted offset and report an error instead of repairing NaN or
infinite geometry. Selection normalization, row order, inverse positions, and projected selection
are published in one notification batch to keep the sorted projection coherent.

Replacing `DataGridModel` synchronously retires the previous installation and subscribes the new
source before initial normalization/publication. Omitted optional selection, active-cell and sort
sources start fresh component-owned state. Old application sources cannot change the new projection
or receive input. The component preparation hook automatically replaces native handlers, header/row
pools, shared-editor navigation and fixed/precomputed/measured height policy before child layout;
callers do not reinstall events. Source replacement preserves columns, visual column order and scroll
chrome. Column motion is one retained resource, and replacement must not accumulate editor events,
row animations or measurement watches. Omitting a height policy restores the fixed-height path.

The event policy has explicit unconfigured, pending and ready states. A failed mount retains its
actual request and rejects frame preparation until it can succeed; a corrected model never silently
restores an older policy. Replacing a row/column mount configuration clears old logical identities
and tears down resident nodes before remounting. Replacing only the future binder leaves existing
controls attached to obsolete native callbacks and measured layout. Drag acceptance, commit and
retirement share the installation lease, so an older drop cannot mutate the replacement's source.
Enabled predicates release internal borrows before application code. These changes replace stale
ownership and obsolete configuration at their root.

`Pagination` is an independent footer for any externally owned paged collection. Known-total mode
consumes a zero-based current page, total item count, and non-zero page size. Total/page-size changes
synchronously clamp the page and refresh the one-based range/page labels; user actions update the
external page before the callback and roll it back when that callback fails. Cursor mode instead
consumes one atomic `PaginationWindow`: its page index, zero-based item offset, returned item count,
loading state, and provider-authoritative Previous/Next availability. It renders only the known
page and visible range (`Page 2 · 13–24`) and never fabricates a total. A loading window disables
both actions and renders only `Loading page 2…`, so retained old rows cannot be described as the
incoming page. Cursor actions report the adjacent requested page without speculatively mutating the
window; the collection owner publishes the loading or accepted window from its actual request
transition. Boundary actions are no-ops in both modes. Pagination does not own item storage,
filtering, virtualization, or a page-size selector. Its default Mantine-style geometry is a 40 px footer
with 32 px square controls, 4 px button corners, and 8 px inter-control gaps; applications
may override those values through
`PaginationStyle`. Range, page, and navigation labels share a component-owned line height of
`font_size + 4`; style validation requires that line box plus the Button border fit inside
`button_height`. Inheriting the generic Text line height is invalid because compact navigation
labels would overflow their Button and no longer share a baseline with the footer copy.
Applications may customize the navigation icons through
`PaginationModel::navigation_icons`; the shared Buttons keep the same availability, focus,
activation, and rollback behavior, and each icon requires an independent accessible name.

Known-total pagination shows the first/last pages and neighboring pages using seven retained slots,
with noninteractive ellipses. This bounds refresh/layout work independently of the total page count.
Current pages publish selected semantics and use `selected_button`; other pages and arrows use
`button`. A single/empty page keeps its range but hides navigation. A narrow footer switches to
adjacent arrows with a compact page label; it never wraps controls. Native layout updates change
this mode only when the threshold is crossed. Cursor windows remain compact, including their
honest terminal range. Visibility, rather than layout-only `Display::None`, hides page slots and
compact-mode groups from rendering, keyboard focus and accessibility together (root-cause fix).
Default Previous/Next actions use named chevrons; applications may explicitly select text labels.
Direct page activation has the same callback/rollback contract as adjacent navigation, and never
permits random access in cursor mode.

`StarToggle` is the compact favorite control. One external checked state drives semantic checkbox
state and a 140 ms analytic fill/stroke crossfade; hover and press remain independent transitions.
`StarToggleEvents::checked` is a `MotionPolicy`; `Instant` disables motion while keeping checked
appearance synchronized. Only optional hover and press feedback can be omitted with `None`.
Its default 28 px target contains a 16 px rounded-star glyph. The public API is application-neutral:
it does not know row identity, favorites storage, watchlists, or trading data.

Column-preview replacement retires both its private native handlers and animation tracks before
reattaching them; model changes must not accumulate drop-target resources. Cell-navigation policy is
derived from the current model selection binding and current editable columns, so replacing editable
columns with read-only columns restores row interaction unless the model explicitly requests cells.
VirtualListBox initial selection normalization may synchronously retire its owner; installation then
returns an error before registering input or replacing the row constructor. These fix ownership at
the source rather than tolerating stale registrations.
DataGrid reconfiguration preserves the existing ScrollArea chrome and the scrollbars' constructor
handlers. Only the private list data/input registrations and row/column pools are replaced; recursively
dropping all body events would remove native wheel and drag algorithms that event setup does not
reinstall. The regression checks actual wheel registrations as well as real application scrolling.

An editor waiting for its next cell's layout keeps its draft when hiding the previous Input triggers
blur. Only a presented session commits on focus loss; the pending session resumes when its actual
cell geometry is available. This prevents rapid Enter navigation across a virtual viewport from
closing the replacement draft.
During this transition the live grid owns keyboard focus and routes Enter, Tab and Escape to the
same editing runtime. The logical session owns the grid's temporary Tab capture, clearing it on
commit, cancellation and retirement; presentation transfers focus back to Input normally.

`DataGridModel::cell_selection` opts into cell navigation with one application-owned
`StateCell<Option<DataGridCellSelection>>`. Both endpoints use source-row identity and stable
declaration-order column indices; an internal view-coordinate projection is rebuilt after row sorting,
source changes, and column reordering. Ranges, horizontal keyboard movement, and TSV serialization
follow the current visual column permutation while the public endpoints retain column identity.
The row permutation owns a source-to-view inverse index rebuilt only with source/sort changes;
per-keystroke endpoint resolution must use that O(1) lookup rather than scan every logical row.
Arrow/Home/End/Page movement, pointer selection, range extension, semantics, and direct cell
paint all read that one projection. A pointer press selects only cells in this mode; Enter/Space
retain explicit row selection without causing one click to mutate both models. Cell mode also
disables VirtualListBox row hover/focus highlighting and DataGridRow press feedback so active-cell
feedback cannot look like row selection. Disabled rows remain unselected even when they lie
between two enabled rectangular range endpoints. The active cell is exposed through
active-descendant only when its pooled row and column are live. Inactive column slots clear their
logical binding so a recycled offscreen cell cannot remain an accessibility target. Moving the
active endpoint uses the shared
vertical extent index and horizontal `ColumnWindow` to expose both axes without materializing
offscreen cells. Ctrl/Cmd+C serializes the visible-order rectangle as TSV through
`gfx_ui::clipboard`; embedded tabs and line breaks become spaces so the rectangular shape remains
stable, and disabled interior rows are omitted just as they are from paint and semantics. Omitting
`cell_selection` preserves the existing row-only VirtualListBox interaction.
Dragging from a body cell extends the same public anchor/active rectangle. Pointer-to-row lookup
uses the shared fixed/precomputed/measured extent index and pointer-to-column lookup uses the shared
`ColumnWindow`; it must not scan or depend on whichever pooled cell currently owns capture. Edge
samples adjust the existing scroll controllers before resolving the endpoint, so recycling cannot
change the stable source/column anchor. Row-header drags remain row reorder gestures and never
inherit a stale body-cell range transaction.

`DataGridColumn::editor` opts one column into editing through a `DataGridCellEditor` policy. The
grid owns exactly one frontmost `Input` overlay regardless of row or column count; F2 or a same-cell
double click moves it over the live pooled cell with a collapsed caret at the formatted value's end.
The optional live validator controls Input validation state, while final commit receives the stable
source-row index and draft. A rejection keeps the draft and focus. Enter/Shift+Enter commit and
advance vertically in the current editable column; Tab/Shift+Tab commit and advance through
editable cells in visual row-major order, wrapping across enabled rows and skipping read-only
columns. The grid starts the next logical edit transaction synchronously, preserving input and
the draft while a virtualized target awaits layout. The overlay stays hidden until the target's
committed geometry is available; it never starts at the previous cell's coordinates. Layout and
position hooks then present the same transaction without replacing its draft.
Commit and validation callbacks run without borrowing the editor's session slot. Each result
belongs to its original session identity: removing the editor or starting another session during
a callback discards the old result, including when both sessions address the same cell. Geometry
and palette publication stop after retirement. These ownership rules fix stale callbacks at their
source rather than hiding their errors or replacing the new draft.
Escape cancels, and blur attempts the same transactional commit. Scroll, sort, column
reorder, source replacement, or selection movement cancels an editor whose geometry/identity is no
longer authoritative. Commit
callbacks own application mutation so DataGrid never requires `T: Clone` or guesses how formatted
text maps back to a product model. Editable columns imply cell mode even when the application does
not retain the optional public selection state; Enter/Space on the grid itself keep their
row-activation contract, while F2 is the explicit keyboard edit gesture. While the editor is
visible, its border is the sole active-outline owner; the pooled cell suppresses its own outline so
differently inset strokes cannot overlap. Double-click activation immediately focuses the shared
Input, restarts the caret's visible blink phase, and switches the native pointer to the Text cursor
even though the editor was not part of the pointer event's original hit test. That activation
gesture is not forwarded as an Input click; only subsequent presses inside the active Input enter
its standard single-caret, double-word, and triple-line selection sequence.
When a pointer press moves from one edited cell to another, resolve the clicked source-row and
logical-column identity before committing the old draft. The commit callback may synchronously
re-sort the view, so re-reading its old view index afterward can select a different product row.

Each pooled cell retains one complete selected/active visual `DerivedCell`, because that value owns its
upstream row, column, availability, and selection bindings. Subscribing only to its output state
would drop those bindings with the mount callback and freeze the cell at its initial visual value.
Direct cell strokes use the same half-width inset geometry as `Rect`. An active cell omits its base
grid stroke and paints one 2px outline inside its bounds, so the highlight cannot blend with an
overlapping 1px separator. A horizontally clipped cell keeps only edges inherited from its source
bounds.

The spreadsheet coordinate gutter is structural, not part of the virtualized cell count. Its
top-left corner is blank, the product-header row is numbered `0`, body rows are numbered from `1`,
and visual column positions use Excel-style `A..Z, AA..` labels. A row-number press selects every
logical column in that view row; a column-letter activation selects that logical column from the
first through last enabled view row. These coordinate ranges preserve the current viewport instead
of interpreting their far endpoint as a body-cell reveal request. Their standard `RowResize` and
`ColResize` cursor icons are drag affordances: enabled row reordering starts only from the
row-number gutter, while column reordering starts only from the letter band. A non-reorderable row
gutter never advertises a resize cursor or move action. Column selection activation is installed
only when an application selection model or editable column opts into cell mode. Column order changes
stable declaration identities in `ColumnWindow`; pooled header and body strips consume the same
snapshot, so text, formatting, sorting, resizing, selection, and frozen-pane membership move together.
Re-resolving a stable cell selection after a column-order change preserves both scroll offsets.
Only an explicit navigation, focus, or selection transaction may reveal the active cell; a passive
structural sync must not scroll to an independently selected offscreen column.
Row and column order models share `ReorderOperation` for final-index adjustment and
`ReorderInteraction` for dynamic source/target resolution, midpoint placement, and drop commit.
Virtual rows add a vertical pool projection; columns add horizontal `ColumnWindow` geometry rather
than maintaining a second interaction state machine. Column drag owns one transaction-scoped
`ColumnReorderRuntime`: target feedback computes a non-authoritative `ColumnWindow` projection,
the DataGrid root paints that destination as a full-height stroke-only Rect, and only drop commits
the pending `ReorderOperation`. The preview Rect is itself a higher-priority drop target because it
can cover the header cell that originally produced the projection. Leaving every target,
cancellation, and failure clear the projection without changing column order.
Every materialized Header and body-cell fragment registers the same dynamically bound column target,
so the target and full-height preview remain valid at every visible vertical position. The letter
band is only the drag handle, not the only target surface. As with row reorder, an adjacent insertion
that would not change order still has a destination and visible preview; mutation and pointer
feedback are separate semantics. Header, body, and preview targets share horizontal edge
auto-scroll through the grid's normal scroll controller.
Horizontal scrolling during an active transaction recomputes both projected column geometry and
the preview Rect from the same window coordinate system; the reserved gap and its stroke must never
drift apart.
Coordinate letters and product headers use the same direct cell-Rect paint path as body cells, with
independent fill, border, hit-test, and hover regions. Their shared vertical edges are cell borders,
not separately rendered resize lines; resize handles remain transparent input geometry. Row `0`
has its own Rect below the blank corner cell, including their shared horizontal border. Body row
numbers are centered by their gutter cell so variable-height rows cannot move the text toward the
top edge.
The row-`0` Rect overlaps the coordinate split by one physical border width because ordinary Rect
strokes and direct cell-Rect strokes are both inset into their bounds; it owns both horizontal
edges, while the outer gutter owns only the vertical index divider.

Only visible body rows and the frozen, visible, and buffered columns are materialized. Header and
body strips share one `ColumnWindow`, whose prefix-width index produces the same logical column
placements for every pooled row. `DataGridEvents::frozen_columns` keeps leading columns in a fixed
pane; `column_buffer` controls only the scrolling pane's overscan. Both panes reuse bounded cell
pools, and frozen cells paint and hit-test above scrolling cells. Standard opaque DataGrid rows
replace each body-row rendering clip with an opaque frozen-pane occlusion pass; a transparent
surface falls back to the real pane clip. Header strips always retain their pane clip. A pool slot may only be
reused for a column with the same interaction capability (for example, sortable versus passive),
because one-time event registration is part of that slot's permanent behavior. Rebinding is a
transaction: publish the slot's new logical column identity only after its binder succeeds, so a
failed binder keeps the previous identity and is retried on the next layout pass.

Column resizing changes one width, rebuilds the shared prefix index, and updates the horizontal
content extent without rebuilding the row pool. The body's horizontal controller is the single
scroll owner; it updates the shared column window, never a second header scroll state. A focused or
actively resized header retains its logical column identity even when it moves outside the visible
window; focus and drag own independent retention references so ending one cannot recycle a slot
still used by the other. Repeated focus events caused by an input-modality change must update one
owned focus reference rather than incrementing it again. Retained offscreen columns belong only to
the header pool; body pools continue to materialize the visible and buffered window. Inactive
pooled cells must propagate `parent_visible = false` through their generated descendants,
otherwise stale headers and cells remain addressable through semantics after horizontal recycling.
Resize handles remain transparent hit targets identified by the `EwResize` cursor. The direct
header cell-Rect paint owns right and bottom borders; do not add a separate resize line.

Row accessible names contain all logical columns, including virtualized columns, but formatting
them is lazy and happens only when a semantic snapshot asks for the name. Ordinary row binding and
rendering format only active cell slots; eagerly formatting every logical column defeats horizontal
virtualization even when no widgets are created for those columns.

DataGrid exposes the same three height policies as VirtualList. Omitting a model policy retains
`DataGridStyle::row_height` as the fixed O(1) path. `DataGridModel::row_height_by` caches pure
source-derived heights by stable row token and maps them through the current sorted view permutation.
An unchanged permutation applies sparse journal updates in O(k log n); sorting remaps contiguous
cached heights without rerunning application resolvers. Insert/remove/move reconciles identities,
and a removed then reinserted key starts a fresh cache lifetime. Data-only grid heights and measured
corrections survive source-index and sort-position changes, but complete upstream projection tokens
remain dependencies when the grid itself consumes an indexed projection. `DataGrid::invalidate_rows`
and `watch_invalidate` cover external presentation inputs such as font metrics or application height
parameters; they rebind pooled rows and invalidate all heights. `measured_row_height`
uses its estimate for unmaterialized rows and corrects visible rows from the maximum Taffy content
height of the frozen, visible, and buffered cells. Measured cells use word wrapping and
`DataGridStyle::measured_row_vertical_padding`; fixed and precomputed cells preserve bounded
no-wrap layout.

Horizontally virtualized cells are progressively measured: a different body column entering the
buffered horizontal window, or any column width change, starts a new measurement epoch instead of
retaining corrections produced under different cell constraints. Position-only movement inside the
same column window does not invalidate row heights. Corrections batch before present and restore the
vertical extent anchor, so revealing or resizing a taller column cannot visibly jump the current
row. Grid semantic scrolling and keyboard navigation use the body's shared extent index, so sort,
selection, paint, and random-access geometry cannot disagree.

Measured rows are queried only after a source/measurement epoch change, dirty row layout, or row
constraint-width change. Paint-only redraws such as hover and Brush animation must not rescan active
rows or cells.

Dynamic cell strips must append their root to the hit-test result after a child cell hits. Unlike a
`#[component]` hierarchy, a manually traversed vector does not receive generated ancestor bubbling;
omitting the root makes a visible cell occlude its selectable row. The permanent DataGrid automation
scenario clicks through a cell and guards this invariant.

A strip's scrolling-pane hit region supplements rather than replaces the clip inherited from the
body viewport. Check both before dispatching to a scrolling cell; buffered rows outside the
vertical viewport must remain non-interactive even when opaque rendering uses frozen-pane
occlusion instead of a body-row clip layer.

The same rule applies one level above: `VirtualList` manually traverses pooled rows and must append
its viewport root after a row or row portal hits. Otherwise viewport-owned wheel handlers disappear
from the event path whenever the pointer is over actual content. Any new manual dynamic-child
container must preserve every logical ancestor needed by bubbling rather than forwarding only the
leaf hit.

### DockWorkspace

The pane pool stores the title and application panel together under one `DockPanelId`. Creation
publishes the complete owned pair only after mounting and title setup succeed, and removal retires
both members even when a teardown callback fails. A failed reconciliation remains dirty and forces
a complete retry; it must not mark an incomplete plan as current. This replaces the former parallel
title/panel maps and fixes their partial ownership and failed-update semantics at the source.
Drop-snap motion uses one exhaustive mode match. Its active position sample is the running state,
so completion and cancellation cannot diverge from an independent boolean. A missing animation
descriptor returns its start error; the drag handler finishes the already-committed presentation
before propagating it, rather than leaving the pane detached behind a snap that cannot advance.

`gfx_components::dock_workspace::DockWorkspace<Panel, Item>` maps a validated `DockLayout`
directly into a nested Taffy hierarchy. Each `DockPaneNode` leaf owns exactly one flat pane header
and panel; `DockSplitNode` branches own two child nodes and one semantic splitter. DockWorkspace has
no tab groups, active-tab state, merge placement, or center drop. Do not replace its hierarchy with
a flat pixel projection: live resize, event ancestry, hit testing, semantics, and panel portals must
all observe the same tree.

Split fractions partition the flex space remaining after the fixed divider: the two children use
grow weights `fraction` and `1 - fraction` with zero basis. A percentage basis on the first child is
not equivalent because it measures the full parent before the divider; it shifts every interior
fraction and makes the `1.0` endpoint overflow its container.

`DockPanelId` is application identity and `DockNodeId` is persistent layout identity. Every panel
appears at most once, split fractions are finite and normalized, and `next_node_id` exceeds every
live node ID. Deserialization goes through
`DockLayout::from_json` so these invariants are validated before state is published. A dock move is
transactional: remove the source, prune empty branches, insert at an edge, validate the candidate,
then commit it once. Failed allocation or validation must leave the original layout unchanged.

The workspace owns only slot geometry. After an application binder runs, panel roots are restored
to flexible auto-height sizing; retaining a panel's `height: 100%` would add the pane header on top
of a full-height child and let it cover a neighboring pane. A detached drag panel remains the same
widget instance and keeps application visibility and portal state; never clone it into a ghost or
toggle its user-owned `visible` property to implement docking.

Panel pools are bounded by the application item count. Chrome pools retain their historical
capacity for reuse, but that capacity is still bounded by the maximum panes and splits possible
for those items. Pooled event closures capture slot indices and resolve the current
`DockPanelId`/`DockNodeId` from shared bindings at dispatch time; they must not capture the identity
present when a slot was first built. Idempotent controller and interaction requests do not write
`State<DockLayout>`, avoiding a full plan/tree rebuild for an activation or fraction that already
matches.

Pane chrome is one continuous painted Rect surface. Its non-painting header has no raised drag
label, and the complete header (including empty space) is a drag handle. Hover changes only the
cursor to `Grab`; dragging changes it to `Grabbing`. Do not add a permanent border, grip, or
contrasting drag affordance merely to expose this interaction. A product may opt into one border
around the complete pane through `pane_border_width`, `pane_border_radius`, and `pane_border`;
each pane keeps all four configured corners, and the dragged pane and target stroke use the same
radius. Each structural split node remains an `Empty` layout element; its fixed divider is a
transparent `Rect` so it can own splitter semantics, pointer input, and two pane-facing borders
without painting a background.
Hover highlights only the border nearest the pointer using `drop_preview_stroke`; resize drag locks
that selected side and explicitly captures the split-axis cursor until release so hit testing a pane
under the captured pointer cannot make the cursor flicker.

Dragging owns internal presentation state which is never application layout state. The real
pane leaf is detached into the framework's frontmost drag-preview layer while a transparent structural placeholder
temporarily occupies its source leaf. The nearest source split collapses, then the source-removed
layout becomes the drag base so neighboring panes fill the space through ordinary Taffy layout.
The placeholder retains the pane's border-width box metrics while painting transparently, keeping
preview and reattached pane geometry identical on the completion frame.
The workspace root remains visible through split spacing. The divider's transparent fill must not
introduce empty chrome between rounded panes; only its hovered pane-facing border may paint.

The detached pane follows the pointer using the offset captured on mouse-down, because the first
`DragStarted` position may follow an arbitrarily large first move. Entering a pane edge immediately
shows an absolute stroke-only Rect at the insertion edge with zero main-axis extent; it does not
wait for `drop_candidate_dwell` or replace the source-detach layout. The stroke's physical border
box remains inside right/bottom workspace edges even when its logical extent is zero. When dwell
completes, a cloned source-removed layout inserts a collapsed edge split. That split, the stroke,
affected panes, and the detached pane size then advance on one progress value until the stroke and
pane exactly match the target slot. The center is intentionally not a drop region. A narrow true
workspace-edge band resolves to the nearest outer pane, but the broad pane `drop_edge_ratio` must
not turn the center of an outer pane into a workspace-edge drop.
Mouse-down stores the application panel identity together with its pointer offset. Drag start
consumes that snapshot only while the pooled header still represents the same panel. Rebinding the
slot cancels the old press rather than starting a drag for its new occupant; no default zero offset
is kept outside a real press/session.

Scene pointer capture remains owned by the source header for the complete gesture. Source-detach
may reduce the live pane plan and remove that header's pooled slot from layout, but the captured
header must remain lifecycle-visible until `DragEnded`. Hiding it as an unused pool slot invalidates
capture on the next real mouse move and snaps the detached pane back to its source.
If reactive application state removes the dragged pane from either the layout or item set, cancel
the internal drag before reconciling widget pools. A stale detached source must never be rebound
after its title or panel has been removed.
The source, authoritative layout, source-removed base, and frozen hit regions belong to one drag
session. Any external layout replacement invalidates that session, even when the source survives;
after an accepted drop the session records the committed destination until snap completion.
Missing committed workspace/pane geometry and failed size reads report errors after cancelling the
gesture. Frozen regions remain the hit-test authority during rearrangement; they never substitute
for a failed read of the current target geometry or a missing source-removed layout.
Drop-preview bounds and placement form one optional geometry value; the pane size is derived from
that geometry and the current divider style. Do not retain independently optional fields or a size
computed under an earlier style. A pending target missing from the current plan is a frame error,
never permission to keep its old geometry.

Leaving a displayed candidate reverses both its split and the detached pane size from their current
progress. Moving directly into another candidate must queue that destination until this rollback
reaches zero; resetting shared progress or replacing the target extent early causes the pane to
snap to its original size. A queued destination may be replaced as the pointer moves and starts its
own dwell/open transition after rollback, even if the pointer has stopped. Leaving every candidate
clears the queue. Releasing before dwell or during rollback cancels; releasing an active candidate
writes the external `State<DockLayout>` exactly once. The real pane then remains in the overlay and
animates from its pointer position to the final stroke bounds; only completion reattaches it to the
committed leaf and clears the preview. The workspace is non-interactive during this short snap so a
second drag cannot overwrite its state. An externally invalidated or
application-replaced candidate is discarded immediately. Completion switches from the final
preview to the equivalent committed layout without a geometry jump.
If `on_layout_changed` reports an error after the accepted layout was written, cleanup must happen
synchronously before propagating that error: reattach the real pane to the authoritative committed
layout instead of leaving it in an animation that the failed event might never advance.

Split-fraction samples are not structural rebuilds. When node IDs, axes, panes, and item slots are
unchanged, update only the affected Taffy basis, splitter value, and drag
binding. In particular, a rearrangement or divider animation must not rebuild panel widgets or
invoke the application `bind_panel` callback once per frame. Item, style, and palette changes mark
the full binding path explicitly. A full rebuild initializes every pooled pane surface and split
container before its second pass applies parent split weights; because the plan is pre-order,
resetting children during
that second pass would overwrite fractions already assigned by their parents and show a transient
equal-size layout.
Drag lifecycle changes also mark that full path explicitly. Do not infer a new drag from the
absence of a structural placeholder: after source collapse the pane is legitimately detached, and
the unchanged source-removed plan must continue reusing its existing pane bindings.

`on_layout_changed` receives an owned snapshot by reference after the accepted state write; never
hold the bound `State<DockLayout>` borrow while invoking application code. This keeps callbacks
free to persist, normalize, or replace that same state without a `RefCell` reentrancy panic. Drag
completion must clear the detached drag state and either commit or cancel the candidate before
propagating a mutation or callback error. If a callback replaces the accepted layout, cancel the now-obsolete
candidate instead of letting its remaining animation temporarily cover the authoritative state.

The workspace manually traverses pooled chrome and panels for hit testing. Test flat titles before
their header, then test the header itself so empty header pixels remain draggable. After any child
hit, append the workspace root (and the header for a title hit) to the result; returning only the
leaf silently removes logical ancestors from event bubbling.

Render panes in dock-tree order and clip each leaf around its header and panel;
otherwise content from a collapsing candidate pane can paint over its neighbors. Panel
portals use that same stable order, while portal and ordinary hit testing walk it in reverse so the
last painted overlapping surface receives input. Manual title and panel hit testing must also require
both the inherited clip and that leaf's local clip; rendering-only clipping leaves invisible
overflow interactive. Portals remain outside the leaf clip by design. A single pane has no valid
self-target.

---

## Reorderable component composition

Reorderable lists and boards compose `gfx_ui::drag_drop::DragDropContext<ReorderId>` with
`ReorderController<T>` instead of implementing private drag target scans. A row remains an ordinary
component surface: attach the source and target to that surface, bind `DropTarget::active` to its
feedback state, and derive layout from the controller's shared item state. Attach every stable item
to one `ReorderMotion`, then pass the returned `DragPreview` into `DragSource::preview`. The real source
component subtree follows the captured pointer while its layout slot remains reserved. Its normal
paint location is deferred into the frame's frontmost preview pass, and it stays there through the
landing animation so sibling painter order cannot cover it. When authoritative order changes,
`ReorderMotion` applies FLIP from the last painted position to the new layout position; neither
preview nor motion becomes a second order model.

Interaction motion uses a framework-owned affine composed before the widget's application affine.
It must never replace a user's reactive translate, scale, or rotation binding. Its animation frames
mark only position/render state; Taffy runs for the authoritative reorder, not for every FLIP sample.
Instant and zero-duration transitions allocate no animation. Motion registrations are weak so a
dynamically removed row cannot remain retained by a long-lived motion group. The last motion
handle also unregisters its stable-ID entry directly; weak values alone are insufficient because
their dead map keys would otherwise accumulate across dynamic row replacement.
Scrollable reorder surfaces capture their existing `ScrollController` in `DragAutoScroll` so
edge scrolling uses the same clamped `scroll_by` transaction as wheel and semantic scrolling.
Source and target registrations own element-unmount cleanup. Removing an active target clears its
feedback, stops its auto-scroll, and delivers one `Left` while leaving the source transaction alive
to discover another target. Replacing a descriptor for the same element reuses that one cleanup
registration rather than accumulating callbacks.

Pool-backed lists use `VirtualList::reorder` and attach the returned `VirtualReorder` once from
`mount_bound_row`. Source identity is resolved from `VirtualListRowBinding` when the transaction
starts and remains its stable payload; target identity is resolved for each target event. Neither
may be captured when the slot is mounted. Auto-scroll edge geometry belongs to
the list viewport (`DragAutoScroll::area`), not to whichever short row is the current drop target.
While the preview is live, VirtualList pins its physical source slot and reserves another pool slot
for newly visible content. Drag start creates a presentation-only projected order: the source row
is removed from normal list presentation immediately, remaining rows close its slot, and entering
a target reserves the source extent with a stroke-only placeholder. The application `State<Vec<T>>`
remains authoritative and is mutated only on drop. The placeholder is itself a drop target because
projecting the order can move the original target row away from a stationary pointer before
mouse-up. Pooled row motion is enabled only for this projection/landing interval; ordinary scroll
and resize layout changes must not animate. On a committed source reorder VirtualList resolves the
stable ID's new index and relocates that same widget into the active range, so edge scrolling cannot
replace the preview with another row and landing motion receives the authoritative layout position.
Motion tracking reads the dedicated layout-space global origin captured in the same scene traversal
before performing FLIP. It must not reconstruct that origin by subtracting a live motion offset from
a cached visual position: those samples can belong to different stabilization attempts and apply an
old drag translation twice. Non-source pooled rows compare parent-relative positions so an
ancestor viewport scroll is not mistaken for row movement. A pool binding change resets the slot's
layout baseline and invalidates unfinished samples from its previous logical row, while an active or
landing source retains its global baseline to compensate scroll and remain under the pointer. Motion
must sample both post-layout invalidation and position updates: a committed reorder can rebind a
non-source slot without changing its physical box, and leaving that new identity without a baseline
would make its next projected movement snap instead of FLIP.
Pointer-frequency projection must read the source index from the pinned drag and the target index
from the live pool binding in O(1). `ReorderController` collection identity validation is reserved
for the one commit transaction; invoking its O(N) lookup from `Over` makes fast drag latency scale
with the complete logical source. A redraw with the same projection must also preserve existing row
and placeholder Taffy styles rather than dirtying layout again.
`DataGridEvents::reorderable_by` composes the same adapter. VirtualList reorder requires its logical
indices to match the controller's source order; filtered or projected views need their own explicit
order model rather than a one-way index mapper. DataGrid disables row drag while a sort is active:
mutating source order behind a
sorted view would acknowledge a drop that has no visible ordering result.
Because DataGrid exposes source-index selection, an internal row move remaps every selected index
through the same `(previous_index, current_index)` transaction. The selected logical rows therefore
remain selected instead of transferring selection to whatever data enters their old positions.
DataGrid binds the drag preview's complete overlay lifetime, including landing motion, back into
the pooled row. Only that lifted row enables a strip-bounds clip, so buffered and partially visible
columns cannot paint outside the original viewport without adding a clip layer to ordinary rows.
The preview also paints its exposed top, leading, and trailing outline; normal rows continue
sharing their preceding separator and retain the cheaper clip-free opaque-row path.
DataGrid column drag is one composite presentation even though its virtualized cells live in
separate row subtrees. A stable zero-area anchor in the header cell is the one pinned drag source;
the matching Header and every materialized body strip are peers in the same frontmost companion
pass. Do not make the Header a separately rendered primary preview: that creates two rendering and
clip paths for one visual column. Normal paint defers both the direct cell Rect and text for that
column, then the lifted pass replays all pieces with the pin's one live motion transform. Drag start
also removes the source from presentation-only column geometry. Sibling columns use the same FLIP
semantics as row reorder: layout owns the new position while the old painted position animates to
it. Because one logical column is distributed across the Header and every visible row, DataGrid
uses one shared column-motion sample rather than allocating an animation per cell; all fragments
must therefore remain frame-synchronized, and retargeting must start from the current sampled
position. Drop computes the logical source's old and committed screen origins before the generic
preview starts landing, then rebases its live offset by `old - new`. The zero-area physical anchor
may be recycled during the same commit, so its later layout callback is not an authoritative source
landing baseline. Both preview-target and direct-target commits use this one landing transaction;
otherwise the committed slot plus the old pointer offset produces a visible first-frame jump.
Scroll, resize, and pool materialization are not column-reorder epochs and remain
synchronous. A reactive column-width rebuild must nevertheless republish the active projection's
derived x and width in the same transaction, so its full-height stroke cannot retain stale geometry.
Both authoritative and projected width prefixes are validated before that transaction publishes;
failure leaves widths, materialized columns, scroll, and preview geometry unchanged.
A live target inserts one source-width gap at the resolved final index; the full-height stroke
occupies that gap, while authoritative column order is written only on drop. Cancellation discards
both projections. The detached source remains
materialized solely for pointer capture and frontmost replay, including when extracting a frozen
column promotes the next projected column into the frozen region. Each row strip clips horizontally,
and VirtualList owns a separate source-viewport clip vertically. That outer clip must move with the
same companion transform as the lifted column: keeping it at the original viewport makes Header
float alone when the pointer moves vertically. Transforming the source clip lets the complete
visible data segment travel as one overlay while still excluding buffered rows that were outside
the source viewport. A strip clip used by the detached header or body cell must likewise compose
the same companion transform as its content. Companion cells paint the resolved row/surface color beneath their own
potentially transparent background so the target column cannot bleed through or leave text without
a lifted surface. The row-owned horizontal divider lies in the band immediately after each body
cell's semantic bounds. A detached column companion fills that external band with the row divider
color at its transformed position; it must not add an inset cell stroke, which leaves the real gap
transparent and creates a doubled edge. This remains O(visible rows), never materializes an
offscreen cell, and stays active through the shared landing animation.
`Widget::render_drag_preview_companions` is the framework traversal contract for such distributed
presentations; ordinary widgets keep its no-op default.

### Skeleton

`gfx_components::skeleton::Skeleton` is one non-semantic rounded placeholder shape. It owns only
its intrinsic height, reactive radius/paint surface, active state, and optional shimmer motion. It
does not own paragraph, list, card, avatar, or other content-layout presets. Applications build
those placeholders by arranging multiple Skeleton children with the ordinary flex, grid,
percentage-width, gap, and visibility primitives. Keeping that composition in the application
preserves the same explicit responsive hierarchy that the eventual content uses instead of adding
a second layout language inside Skeleton.

Each Skeleton owns at most one property animation. That animation advances a normalized phase and
derives one linear base/highlight/base Brush for the complete shape; it must never create one
animation per gradient stop or per application composition row. `SkeletonMotion::Static` registers
no animation. Shimmer uses a linear infinitely repeating timeline, and right-to-left motion mirrors
the same band geometry rather than maintaining a separate paint path.

Motion setup validates a finite band width in `(0, 1]` once. Sampling uses that exact width and the
private normalized linear phase; a valid narrow band must not grow to an epsilon/default width.

Infinite motion must retire whenever it cannot change visible pixels. A bound
`SkeletonModel::active` value cancels the timeline and restores phase zero when false. Effective
visibility does the same when the shape or one of its ancestors becomes hidden, then restarts from
zero only when the shape is visible and active again. Widget teardown removes the animation through
the Skeleton surface's normal owner-indexed `drop_animations` lifecycle. Hiding a Skeleton without
that cancellation is invalid because framework animation time intentionally continues independently
of widget visibility and would otherwise keep the window refresh-paced while drawing nothing.

### ProgressBar

`gfx_components::progress_bar::ProgressBar` is a read-only determinate indicator. Its public model
binds a finite normalized value and may bind one of four growth directions. Finite out-of-range
values clip to `0..=1`; nonfinite authored values return errors before replacing a binding, and
nonfinite reactive updates reject the frame through one `CheckedDerivedCell`. Recovery to the
same accepted value clears its failure. `set_value`, `thickness`, and `corner_radius` return
`Result`; invalid imperative values preserve existing bindings and geometry. Direction
changes update flex direction, semantic orientation, and main/cross-axis geometry from the same
reactive source.

`ProgressBarStyle::thickness` owns only the cross-axis track size; the parent owns the available
main-axis length. Style setup validates both thickness and radius as finite nonnegative values
before changing layout. The rounded track is the component's real `#[clip]` owner, so fill geometry at
very small values is clipped to the authored SDF radius instead of becoming a cap-sized vertical
line outside the track. Do not recreate the clip or minimum-fill approximation in applications.

Value transitions are explicitly selected through `ProgressBarEvents`. The default is
`MotionPolicy::Instant`; animated transitions are interruptible and retarget from the current
painted value. The bound model remains authoritative and reports the target value while animation
changes only the retained visual value. The fill retains pixel fitting throughout motion,
retargeting and completion. The logical model remains fractional; only paint is fitted.
Exact equality retires a completed transition; tiny nonzero changes still animate. Removed
animation triggers remain inert. Model cleanup is registered during construction and retires
source bindings/errors on unmount, including components that never installed event handlers.
Public setup, layout presentation, motion, and regression tests live in separate modules.

### Sparkline

`gfx_components::sparkline::Sparkline<Content>` is a public compact time-series component, not an
application-specific KPI widget. `SparklineSeries::try_new` accepts empty, single-point, and flat
series, rejects non-finite coordinates and non-increasing `x`, and never sorts, deduplicates, or
drops source points. Rendering may downsample into pixel buckets, but every bucket retains its
first, last, minimum, and maximum sample; pointer hit testing and the public active index always use
the original series.

`SparklineStyle` owns the preferred standalone size, padding, stroke and marker metrics,
interpolation, optional fill baseline, and the complete `TooltipStyleArgs` value in its `tooltip`
field. It does not expose the older Popover-only positioning seam. The committed positive layout size
becomes the plot and Icon view-box extent; a responsive width therefore remaps sample positions
instead of scaling a fixed rendered surface, while stroke widths and marker radii remain logical
pixels. Genuine zero transient measurements retain the last valid extent; negative or non-finite
measurements report an error. Linear
interpolation and no fill are the public defaults. Monotone interpolation must keep cubic control
points inside each segment's value range so authored extrema do not overshoot. Automatic Y domains
pad the observed range without forcing zero; an explicit `SparklineDomain` remains authoritative.
Its bounds stay private so every domain passes through the finite, strictly increasing constructor.
Projection uses the shared stable interval math, including a mathematical span larger than
`f64::MAX`. Automatic padding is never dropped or clipped: unrepresentable padded endpoints
return an error, while an explicit validated domain can still render the complete finite range.
A collapsed plot has no positions, stroke, marker or pointer target. `PlotBottom` and `Value(f64)` fill
baselines are separate because profit/loss charts need a meaningful zero transition while ordinary
trend charts do not.
Sparkline's portable `IconBrush` gradients use normalized view-box UV coordinates (`0..=1`), while
their stop offsets are derived from plot-space baselines. Supplying plot pixels as gradient
endpoints keeps the entire chart near the first stop and hides both area fades and below-baseline
color regions.

`SparklineModel` binds a reactive validated series and can bind an application-owned
`StateCell<Option<usize>>`. Marker paint, keyboard movement, pointer movement, and application
tooltip content share that one raw index. Replacing the series clears an out-of-range index before
painting. `SparklineInteractionMode::None` is visual-only and semantic-free;
pointer-only mode remains excluded from semantics, and `PointerAndKeyboard` requires a non-empty
localized accessible name before setup can succeed. The generic content child is the
application's tooltip payload and owns formatting, time zone, localization, and product state.
The component owns marker geometry, follow-anchor placement, collision handling, and portal
lifetime through `Tooltip<Content>`. The tooltip anchor is the current raw sample in window
coordinates; responsive layout rebuilds that point rather than scaling the already-painted curve.
Moving between samples updates the live anchor without restarting the reveal transition.
Replacing a live series rebuilds geometry first, then reanchors an open valid sample from the
cached committed root origin; if that raw sample disappeared, the Tooltip closes instead of
remaining at a stale coordinate.

Pointer lookup compares projected original samples directly. It does not invert a layout position
into an absolute timestamp, which loses the midpoint and tie rule between adjacent f64 timestamps.
Non-finite pointer positions report an error; an empty or collapsed plot has no sample target.
Keyboard navigation treats a stale shared index as absent, including `usize::MAX`, and returns
one target or an unhandled action. Input callbacks receive the committed value after synchronous
normalization and hold no borrow of the callback slot.

Source watches are installed before the first plot publication. Geometry is committed before
observable draw lists, and source/geometry borrows end before notifications or Tooltip dispatch.
A reentrant source update owns the latest projection; an older notification cannot restore its
geometry or normalize selection against obsolete samples.

Replacing `SparklineModel` retires the previous model and its source watches before publication.
Omitted cursor and domain inputs start fresh; a former external cursor remains detached. Native
handlers resolve the current model and a separately replaceable event policy. A source observer
or callback that replaces either one stops the remaining notification and Tooltip action from the
old input. Repeated event setup replaces policy without accumulating handlers.

Construction registers node cleanup even without event setup. Removal/destruction detach model
and palette subscriptions and close transient Tooltip work. Event-only teardown preserves the live
visual model. All setup operations and `bind_palette` reject removed nodes; the latter returns
`gfx_ui::errors::Result<&mut Self>`. Keyboard mode explicitly restores semantic inclusion after
a visual-only mode. Model installation also samples the current focus-ring color, including a
theme changed before a model existed.

Sparkline validates its complete nested Tooltip style before changing plot metrics, layout or
draws. An invalid child style therefore rejects the complete request instead of leaving a partly
modified parent. These are ownership and validation fixes at their source.

An invalid initial automatic domain rejects model setup before replacing the accepted model.
Later source failures retain accepted draw outputs and fail frame preparation through that model's
own error owner. Invalid geometry cannot drive input or publish an overlay. Recovery, replacement,
node removal and destruction retire only the relevant failure; one chart cannot clear another's.
Initial preparation is reused when its source, extent and padding remain current.

Tooltip point coordinates add the root origin in f64 before narrowing to the public point type,
preserving finite cancellation for large positions. Tooltip motion reads the shared authored
style for each future reveal/hide command, including through retained motion handles. Submitted
transitions retain their command timing. Duration scaling preserves its exact full endpoint and
uses f64 for fractional time; positive animation spans retain the clock's one-nanosecond minimum.

### Callout and Tooltip

Rect, Triangle, Circle and Callout validate current authored geometry before layout publication and
report invalid values again from direct paint/hit/clip boundaries. Non-finite values do not become
zero radii, centered tails or body-only repairs. Finite oversized geometry still follows each
primitive's documented clipping policy, and a valid collapsed extent remains empty. Validation does
not read a prior failed layout size, so correcting a reactive value allows the next frame to recover.
Triangle and Callout tails share one rounded-triangle predicate; Callout's silhouette construction
lives in its geometry module and primitive regression modules are separate from widget traversal.
Circle is a circular arc with `radius(Some(value))` or the explicit auto-fit `radius(None)` state.
The unused ellipse rotation and two-axis radius interface have been removed; they never implemented
elliptical drawing. Rotate an arc with its start angle or element-local affine.

`gfx_ui::Callout` is the public GPU-backed transient-surface primitive. Its rounded body and
optional rounded triangular tail are one Tileink SDF union for fill, stroke, shadow, clipping, and
hit testing; assembling the tail from a second element creates seams and divergent geometry.
The authored border width is passed to Tileink as a full width, while the child clip uses the
corresponding inner stroke edge; neither layer may halve the width a second time.
`CalloutTail::hidden()` is a real geometry state: it removes tail layout reservation, shadow
extension, paint, and hit area instead of drawing a transparent tail. Visible tails support every
side and clamp their center offset clear of the rounded body corners.
Tail metrics and shadow/opacity parameters must remain finite, with nonnegative lengths and radii.
Shadow strength retains its authored value until the checked paint boundary applies finite unit
clipping; non-finite setter inputs cannot be hidden by early saturation. Callout opacity margins
are computed in f64 and their complete bits participate in the retained revision, avoiding f32
intermediate overflow and cache aliasing. These are source fixes, not diagnostic substitutions.

`gfx_components::Tooltip<Content>` owns delayed reveal, fade/translation motion, the Callout
surface, portal lifetime, and anchor collision handling. Its preferred side, gap, viewport padding,
content padding, width limits, tail metrics, delay, and transition duration live in
`TooltipStyleArgs`. Position resolution delegates to the same internal resolver as Popover, so
flipping and viewport clamping cannot drift between transient-surface components. Applications own
only the generic content widget and its formatting; they do not create fake trigger elements or
reimplement tooltip placement. `TOOLTIP_SHADOW` owns the shared shadow geometry: zero horizontal
and 2px vertical offset, 6px exponential falloff, with intensity supplied once by brush alpha.
The default black brush is 14% opaque. Applications binding a theme shadow brush reuse this
geometry instead of authoring another larger offset/strength. This corrects the previous 6px
shift and 28% intensity producing a dark, flat underside; it is a parameter fix, not a renderer
algorithm change. Native `tooltip_shadow` pixel coverage bounds near-edge occlusion and requires
an outward fade for all four tail directions and hidden tails in retained and immediate rendering.
If an element anchor disappears, Tooltip immediately clears open,
anchor, opacity progress, visibility, and hit-test presence instead of leaving a stale portal.
Repeated element-anchored reveal uses the committed portal origin and current anchor geometry;
hover, focus and activation must not feed a newly written transform back into the event snapshot.
The same cache handles point reanchors; owner movement updates it through post-layout hooks.
When both `show_delay` and `transition_duration` are zero, reveal is synchronous; a zero transition
duration also makes dismissal synchronous. These explicit no-motion styles must not allocate an
otherwise visible one-frame animation sample.
`TooltipController::reanchor_at` is the no-`EventCtx` path for reactive point geometry. It may move
only an already-open point Tooltip and resolves from the last committed portal size, window size,
and untransformed layout origin. Before the first portal layout it retains the new point for that
layout; it never reveals a closed Tooltip.

`reanchor_at` returns `Result<bool>`: a closed tooltip returns false; invalid coordinates or cached
geometry return an error without changing the accepted anchor, tail, padding or transform. Source
observers use the tooltip operation's own error boundary, which clears after a successful update
or close. A rejected request must not block later frames after dismissal. The shared collision
resolver uses checked inputs and f64 edge arithmetic; legitimate oversized content still clips to
the leading viewport padding. Placement/lifecycle, public control, widget setup and regression
tests live in separate modules so numerical and cancellation rules have one owner.
Construction registers operation cleanup even when event setup is omitted. Unmount closes the
operation even when application state retains a controller; removing input events alone leaves
the live operation intact. The existing
failure-total cleanup path consumes each `BuildContext::on_unmount` registration once, and a
removed tooltip rejects later reveal requests before changing its anchor.

### NumericField

`gfx_components::numeric_field::NumericField<T>` composes the standard `Input` editor with
optional presentation prefix/suffix text and optional compact step controls. Hidden step controls
are removed from layout rather than leaving a trailing reservation. The application-owned
`State<T>` is the only committed source of truth. Editable text is a draft. Keyboard, IME, and edit
command candidates pass through the adapter's draft filter before Input publishes text, history,
or caret changes. The default accepts adapter-parseable text and standard decimal/exponent
intermediates such as `-`, `.`, `1.`, and `1e-`; unrelated characters are skipped without showing
a validation error. `NumericFieldAdapter::draft_filter` replaces that syntax for localized or
domain-specific formats. Accepted drafts are parsed only on Enter, blur, a step action, or semantic
text replacement. Failed parsing, bounds, or `on_change` validation keeps the draft but does not
reclaim focus from another control; a rejected callback rolls the exact application value back
before exposing the error.

`NumericFieldAdapter<T>` owns formatting, parsing, stepping, and ordering. Component code must not
route exact values through `f64`; decimal, fixed-point, integer, and domain types stay intact. The
editable text remains the semantic automation value, so semantic `SetValue` uses the same exact
parse-and-commit path. Direct text commits reject values outside
reactive bounds, while step actions clamp to those bounds. ArrowUp/ArrowDown step once,
PageUp/PageDown step ten times, and Home/End apply only when the corresponding bound exists.
If reactive bounds cross, every commit, step, and direct-bound action rejects the invalid
configuration rather than publishing a value that violates one side.
Programmatic `State<T>` changes reformat the editor without invoking the user-action callback.
Optional label, helper, prefix, and suffix content may be static or reactive. Validation errors
replace the helper until the draft becomes valid again. Prefix and suffix text are presentation and
never enter the editable or committed value.
`set_validation_error` lets application validation replace that feedback without mutating either
value. Ordering comparisons are reserved for bounds; committed identity uses `PartialEq`, because
two exact representations may compare equal while still being distinct application values.
Vertical wheel input performs one adapter step only while the editor is focused, enabled,
unmodified, and able to move in that direction. Otherwise the delta remains available to a
scrolling ancestor. Applications may opt out with `NumericFieldModel::wheel_enabled(false)`.
`NumericFieldStyle::suffix_gap` independently controls the suffix-to-stepper spacing; do not reuse
the editor's horizontal padding because short suffixes otherwise appear attached to the separator.
Stepper hover surfaces own the field's inner top-right/bottom-right radii because ordinary overflow
clipping is rectangular and cannot preserve the outer border's rounded antialiasing by itself.
Each stepper paints its own resting palette surface and independently resolves hover/press from
its own feedback. Transparent idle fills must not let the editor's hover/press tint bleed into the
steps. A step disabled by a numeric bound or whole-field availability uses the palette's disabled
background and icon, regardless of hover/press progress. This fixes bound-disabled arrows looking
enabled because only whole-field disability used the disabled surface. Editor feedback is installed
on the editor sibling, never on their shared field ancestor: stepper hover/press must not activate
editor feedback either. This fixes
both surface bleed and shared-parent input routing at the component layer rather than duplicating
input handling in applications. Border priority is disabled, invalid, focused, then editor
hover/press/rest; a palette can omit hover border emphasis without erasing the focus endpoint.
The field surface binds rest, hover, pressed, focused, invalid, and disabled endpoints from one
reactive `NumericFieldPalette`; switching the bound palette updates every mounted surface without
rebuilding the control.

### SegmentedControl

`gfx_components::segmented_control::SegmentedControl<Slot, Item>` presents one exclusive choice
from an application-owned reactive item vector and `StateCell<Option<usize>>`. The control owns one
focus entry; each visible item exposes `RadioButton` semantics and an accessible name supplied by
the model. Left/Right and Up/Down wrap in visual order, Home/End select the first or last available
item, and navigation skips disabled items. Pointer and keyboard input use the same state-first
selection transaction. A rejected `on_change` restores the exact previous selection, while
external selection or item-vector updates normalize availability without invoking the user-action
callback.

`SegmentedControlLayout::Equal` shares the available width between items;
`SegmentedControlLayout::Content` retains each slot's intrinsic width plus its configured padding.
The generic slot receives `SegmentedControlItemBinding`, which publishes selected, enabled, and
palette-derived foreground state without coupling the public component to text or an application
theme. `SegmentedControlPalette` owns all surface, interaction, indicator, focus, invalid, and
disabled colors. Each item surface mirrors its effective item/control availability into its own
interaction handle; disabled radio semantics therefore never advertise a no-op Invoke action.
Framework interaction transforms are retained by the container and applied to slots materialized
after the binding, keeping late child paint and hit geometry in the same motion space.
Applications that need a compact directional slot glyph may use the generic 16x16
`gfx_components::icons::arrow::arrow_draws` helper; direction color still comes from the slot's
reactive foreground binding rather than from `SegmentedControl`.

The selected indicator is one retained vector surface behind the slots. Its position and extent
come from the selected slot's measured box, expressed relative to the indicator's actual layout
origin. An absolutely positioned indicator starts inside the container border; adding root-relative
slot offsets would count that inset twice and leave an extra gap beside the selected segment.
Measuring both axes in the paint surface's coordinates fixes that root cause for any border width
and padding, and removes the previous one-pixel vertical compensation attributed to rasterization.
Selection changes retarget x/width
motion from the current sample; layout changes reconcile to newly measured slot geometry without
scaling a cached bitmap or stretching strokes and corners. A first or hidden layout settles
immediately, and an interrupted 160 ms default transition continues from the currently sampled
geometry and indicator palette. Palette sampling uses the framework's premultiplied-alpha
`Color::interpolate`, so semantic selections such as Buy/Sell do not jump to the destination color
before the shared indicator arrives. Theme and availability changes with an unchanged selection
still settle atomically.

Palette samples reject non-finite animation progress through the owner-scoped frame barrier.
Cancelling or settling a track retires its failure; a callback retained by the previous dispatch
cannot publish another sample after cancellation. This removes silent endpoint substitution.

### Filter

`gfx_components::filter::Filter` composes a content-width `SegmentedControl`, an icon `Button`, and
an `ActionMenu` inside one shared shell. The overflow button is the final segment, not a detached
control. `FilterModel::new` receives an
application-owned option slice, an authoritative `StateCell<Option<usize>>`, and an explicit
`inline_limit`. The first `inline_limit` source options remain inline; every remaining option is a
radio row in the overflow menu. The selected value is always the original source index, so moving a
choice into the overflow does not change application state or callback values. This split is an
explicit product decision, not a responsive auto-overflow heuristic.

Inline options reuse `SegmentedControl` measurement, keyboard behavior, disabled-item handling, and
interruptible indicator motion, but intentionally paint no hover background; the More segment keeps
button hover/press feedback. Selecting an overflow option clears the inline projection (and
hides its indicator) while the ActionMenu radio row retains the same full-source selection.
`FilterEvents` uses the same state-first callback contract as the composed controls: callback
failure restores the previous authoritative selection and both projections. Use
`FilterModel::enabled` for whole-control availability and `FilterOption::enabled` for an individual
choice. `FilterPalette` deliberately contains the existing segmented-control, trigger-button, and
action-menu palettes rather than introducing a parallel theme vocabulary.

### CanvasView

`gfx_ui::elements::CanvasView` is the retained leaf for application-authored Tileink scenes. Its
`CanvasScene` callback records only when the bound scene identity, logical extent, or renderer scale
changes. A position-only widget update reuses the prepared scene. Rebuilds reset and reuse the
unique backing Canvas allocation through `CachedScene`; they do not allocate a new Canvas merely
because the widget resized or published a new scene. The callback must remain resource-independent
and must not mutate widget state while the render traversal holds framework borrows.

`CanvasView` is intentionally lower-level than a component. A public component must still own
validated model/state/event contracts, reactive palettes, interaction semantics, and regression
tests rather than exposing a gallery-specific painter closure as its API.

`CanvasLayersView` is the ordered multi-leaf counterpart. Each `CanvasLayerId` is stable and
non-zero, transform-only publication reuses its prepared Canvas, and duplicate identities are
rejected before rendering. Adjacent layers may share one `CanvasLayerClip`; the clip identity must
be distinct, its bounds must remain consistent, and a clip run must be contiguous. This supports
buffered visualizations whose data chunks move by retained transforms while one local clip guards
their viewport, without clipping unrelated chrome or interaction layers.

### CurveChart

`gfx_components::curve_chart::CurveChart` owns its measured-pixel Plot geometry, Grid Lines,
Series, synchronized inspection guide, and circular inspection focus points. Its default Plot is
edge-to-edge. Applications that add formatted X/Y labels place those labels in sibling axis
gutters and must not add another hidden Plot inset; an explicit
`CurveChartStyle::plot_padding` is reserved for presentations that intentionally need internal
breathing room. Domain-specific inspection copy remains application content in a reserved sibling
header, not a CurveChart overlay that covers Series geometry. `CurveChartData::with_domain_and_timeline`
may supplement visible series samples with source timestamps where a domain Measure is unavailable;
those timestamps extend pointer/keyboard inspection and the horizontal domain without inventing a
numeric point or painted segment. Inspection never borrows a future sample before a series begins,
so unavailable source times also produce no focus point for that series. An optional
`CurveChartRange` is validated as an ordered X interval and rendered independently of point
inspection, allowing applications to emphasize a persisted interval without inventing samples.

Keyboard navigation uses the shared timeline. A cursor that no longer names a sample is absent for
directional navigation: Left starts at the final sample and Right at the first, including an external
`usize::MAX`. The resolver returns an actual target or an unhandled action; its redundant inner
`Option` and unreachable clear-target state are removed.

`CurveChartData::try_new` validates the padded automatic domain and returns an error if padding
cannot fit in finite endpoints; an explicit validated domain remains available through
`with_domain`. Only equal extrema use the constant-series padding policy. Projection subtracts
integer timestamps before conversion to f64, preserves full/tiny finite Y domains, and performs
pointer lookup directly in the same pixel space as paint. This removes the overflowing absolute
integer inverse and keeps metadata-only timelines inspectable. Invalid measured sizes/pointer
samples propagate errors; a genuinely collapsed Plot has no coordinate target.
Visual bindings release model/geometry borrows before notifying observers and install source
watches before their initial publication. Reentrant model replacement owns the newest projection
and inspection; an older draw notification cannot overwrite it. These are root-cause fixes.

Each `CurveChartModel` replaces the complete input set. Omitted hover, cursor, range and inspection
inputs create fresh component-owned state. The previous model is retired before its watches are
released, so callbacks already in a notification cannot publish into the new model or normalize
detached application state. Node removal and destruction release model and theme subscriptions
even when event setup never ran. Ordinary event teardown preserves the live model.

Native handlers are installed once and resolve the current model for every input. Changing
interaction mode updates pointer targeting and focus eligibility without erasing application
handlers or reinstalling the component. The common scene transaction owns pointer focus; a chart
does not issue a second keyboard-visible focus request on mouse down. Pointer coordinates widen
to f64 before subtraction, and source/geometry borrows end before selection observers run.
Switching back from a visual-only mode explicitly restores the root's semantic inclusion as well
as its role and name. Removed nodes reject all four setup operations, preventing a later theme or
model call from resurrecting a detached subscription.

The shared `InteractionHandle::set_pointer_tracking` and `set_focus_target` policies update only
their pointer/hover and focus/press capabilities. They preserve independent wheel/activation
capabilities and control availability. Repeating the accepted policy requests no new redraw;
the real scene hit-target and focus resolver cover that contract.

### FinancialChart

`PriceGuide` is an immutable validated value: `try_new` and `try_with_price` reject non-finite
prices. The drag callback receives a valid `PriceGuide`, so it cannot publish a silently discarded
seed. Guide painting and hit testing share visible-price projection; a guide outside the domain
is an ordinary absent contribution, while malformed pointer/radius samples return errors. Price
projection uses stable finite-endpoint interval math, including a domain spanning both f64 limits.

`gfx_components::financial_chart::FinancialChart` renders an application-owned atomic
`ChartDataWindow` containing one OHLC Primary Series and optional UTC-aligned Series. Candles, Line,
and Area are Presentation Modes; Line and Area project OHLC close values, while scalar Value Series
cannot select Candles. Every Bar uses the unit-bearing `ChartTime` Unix-nanosecond UTC identity;
durations and logical indices remain separate integer values, so they cannot be passed as
timestamps accidentally. Time-zone conversion,
price formatting, Symbol Title identity, loading, persistence, and toolbar UI remain host concerns.
The component width is always responsive to its parent; `FinancialChartStyle` owns intrinsic height
and drawing metrics rather than a conflicting fixed-width setting.


Chart windows retain the validated primary series position and immutable, sorted UTC arrays.
Secondary alignment validation advances through the primary time grid without allocating a
timestamp hash table. Dense points advance sequentially; sparse gaps seek forward through the
remaining grid. This requires strictly increasing query timestamps, already enforced by series
construction. Keep isolated hover/time lookups binary-search based; they do not have that ordering
guarantee.

Auto price fitting clamps the visible logical range to resident storage, then reduces only those
primary bars and the corresponding inclusive UTC slices of visible secondary series. Empty or
reversed views produce no domain. Candle series contribute low/high, Line/Area contribute close,
and a Histogram includes zero only when it has a visible observation. Session gaps and missing
indicator observations retain their exact UTC identity; neither may be filled to accelerate a
scan. These rules fix the out-of-bounds future-only slice at its source rather than masking it in
the painter.

`FinancialChart<Title = Empty>` exposes `title_content` as a concrete caller-owned widget slot.
The default Empty slot keeps the built-in Canvas title; supplying a widget replaces that painter
and retains the caller's layout, typography and interactions in a clipped host bounded by the
Plot. Bind custom OHLC content to `title_data()`: it publishes `FinancialChartTitleData` with
SymbolTitle identity, the exact inspected Bar and its previous resident close (absent at the resident boundary), falling back to the latest Bar without an
exact UTC match. Model replacement detaches retired sources. The custom title subtree remains
accessible; source borrows and the visual refresh guard are released before title notifications,
so synchronous observers can replace data without leaving stale OHLC. Applications bind their
own quotes or controls alongside this state and choose their own fonts, spacing and padding.

Passive `PriceLine` references bind through `FinancialChartModel::price_lines`. They draw
inside Plot content beneath the title, do not participate in autoscaling, shape history or hit
testing, and never replace the window's independent Current Price. Finite prices and dash metrics
are validated at construction; one-physical-pixel strokes, dash lengths, gaps and phases follow
renderer DPI. Pixel centers are recomputed from current geometry and kept within Plot edges.
Line changes replace only Plot content; stable candles/background/title caches remain reusable.
Model replacement without the optional reference source clears it and detaches prior watchers.
This is the root-level rendering seam for host Bid/Ask or other passive price references, avoiding
host Canvas overlays that would paint across the title or chart axes.

Primary timestamps must be strictly increasing but may contain exchange-session gaps. Resident Bars
remain equally spaced by logical index; exact resident UTC values are interpolated between adjacent
indices, while the declared nominal interval extrapolates only beyond the resident edges into
Future Blank Slots. Sparse secondary Line/Area values form separate visual runs instead of bridging
missing observations.

The viewport stores equal-width logical Bar indices, 2–64 px Bar spacing, 12 Future Blank Slots,
right-pinned state, and persistent Auto/Manual Price Scale. Persistent Auto uses exactly the visible
Series extrema with only the configured minimum span for a constant value and survives Plot
navigation. Y-axis drag is an explicit manual takeover and switches Auto to Manual.
`ChartViewport::fit_price_domain` is the separate one-shot Fit action: it installs one computed
domain in Manual mode so later interactions may adjust it. Pointer pan, cursor-centered wheel
scale where Wheel Up zooms in, Shift+Wheel horizontal pan, right-edge-anchored X-axis scale,
centered Y-axis scale, snapped Crosshair, and the current-price SDF Dash Line all update that one
viewport. Numeric X state is constructed or updated through validated APIs; `right_index()` and
`bar_spacing()` expose its values, including in shared `ChartTimeViewport` state. Pan and scale
return a complete valid proposal or a real error before an event publishes it. Horizontal-only pan
preserves the price domain and needs no Y geometry. Fused endpoint evaluation and exponent-scaled
span arithmetic retain representable results for extreme/subnormal domains; overflow or collapsed
endpoints that cannot represent the requested navigation are errors. This removes silent per-axis
recovery at its arithmetic source. Y-scale identity preserves the exact endpoints. Authored finite
X-scale requests follow the declared 2–64 pixel spacing bounds.
Price ticks are generated from integer ordinals at a prepared finite step, including surrounding
edge-label ticks. Step selection respects both requested Plot density and the domain's own floating
precision. Extreme/subnormal spans therefore produce distinct finite prices and terminate;
repeated `price += step` and its unrelated unit-step recovery have been removed. Grid and labels
share this one tick sequence. This fixes a genuine non-progressing paint loop without a loop cap.
Grid Lines are recorded
only for the current viewport. Resident Series are recorded in 256-Bar retained chunks: horizontal
pan with unchanged spacing and price domain updates chunk transforms, while data generation,
scaling, theme, domain, size, or renderer-scale changes rebuild affected chunk scenes.
While the Series basis is unchanged, the chart normalizes each horizontal navigation delta to a
whole physical pixel at the currently observed renderer scale. This is required because retained
Series geometry is pixel-aligned before its translation while freshly painted Grid and Axis
geometry is translated before alignment; whole-device-pixel translation makes those operations
commute and keeps Candles, Grid Lines, and centered labels on the same pixel without rebuilding
Series chunks. Alignment applies a bounded rounding correction to the proposed index, rather than
reconstruct it by dividing the full displacement; extreme finite indices therefore stay finite.
Displacements already at f64 integer-pixel resolution need no correction. Pixel-center selection
also canonicalizes values within renderer precision of an
integer physical-pixel boundary; cancellation between a large Bar index and fractional viewport
must not make a mathematically integral Grid coordinate select the preceding pixel. Scaling changes
the Series basis and therefore preserves its exact right-edge anchor
instead of applying Pan normalization.
An X-axis drag captures the logical index under the pointer but keeps the pointer-down
`right_index` fixed at the Plot's right edge. Bars after that edge therefore remain outside the
Plot while spacing changes; the anchor must not switch to the last visible or resident Bar.
Applications normally invoke these two scale semantics through
`FinancialChartController::{set_auto_price_scale, fit_price_scale}`. A retained controller resolves
the current model and live Plot width on each action, so model replacement cannot leave a toolbar
mutating the previous viewport or fitting its previous window. It retains the chart weakly.
All controller operations return an error after removal or during model replacement;
`projection` returns `Result<Option<ChartProjection>>`, with `None` reserved for an empty Plot.
`ChartViewport::visible_range` rejects non-finite/negative raw widths; an empty Plot has no Bar
centers. It intersects bounds with the half-open logical storage domain before forming the
exclusive end in wider integer arithmetic, so distant viewports cannot fabricate boundary Bars.
Prepared internal layout takes the shared range calculation directly. `fit_price_scale` and
`fit_visible_price_scale` propagate range errors instead of reporting a successful absent fit.
`auto_price_domain` returns `None` only when no visible observations contribute. Invalid minimum
spans and unrepresentable constant domains are errors. Reactive chart preparation reports these
through its owner-scoped frame error state and clears that state after a successful refresh.
Custom formatter/Y-axis-width iteration must converge within its fixed budget; exhausting it is
an error rather than selecting the widest intermediate layout. Failed window-request callbacks
retain their retryable tracker state and report the actual failure through the same boundary.
Pointer cursors follow the interaction target instead of the chart root: empty Plot and drawing
tools use Crosshair, X/Y axes use horizontal/vertical resize, Shape bodies and free endpoints use
Move, and Rectangle handles use their directional resize cursor. A drag captures that resolved
cursor until release so hit testing beneath the pointer cannot replace it mid-gesture.
The chart root has no static cursor. Plot, Shape, and handle cursors remain pointer-resolved because
those targets overlap, while the private X/Y `ChartAxis` roots own stable horizontal/vertical resize
cursors. MouseDown therefore resolves the same Axis cursor before the chart parent establishes its
drag override; it must never expose a one-event Default cursor between hover and drag.
Right-Pinned state advances to an appended latest Bar only at the latest history edge; historical
or manual viewports remain stable. Pure horizontal navigation preserves Auto Price Scale so the
newly visible extrema can be recomputed.
The Crosshair public value is UTC Chart Time plus price. Its snapped X and continuous Y badges use
the host time and price formatters. The price callback receives `PriceFormatContext`: `axis_step`
is the current nice Y-grid step for ordinary Y ticks, Current Price, and Crosshair badges, while
title OHLC receives `None` because it is not coupled to visible-axis scale. The step is display
context rather than exchange tick-size authority. For one `axis_step`, host formatters must derive
one bounded fractional-digit count for ordinary ticks, Current Price, and Crosshair; retaining
trailing zeroes at that count gives the complete visible Y axis one decimal scale without exposing
a provider's storage precision. The Symbol Title retains one continuous line of identity and OHLC text. Overflow uses the actual
shaped font width to append an ellipsis, including at widths that can fit only part of OHLC; the
component does not remove whole fields. Its retained title layer draws a bounded, tinted backdrop
with a subtle 1.5 px blur and a theme-owned border, with crisp text above the blur and no additional
hit target. OHLC reads the primary Bar matching the snapped Crosshair time; without a matching Bar,
including pointer exit or empty time space, it falls back to the last resident Bar. This selection
uses exact UTC time identity so gaps and nonzero resident indices do not shift inspected values.
Only the OHLC values use that Bar's rising/falling/flat palette color; identity, field
labels, and the overflow ellipsis retain the normal text color. Colors share the shaped line and
baseline, including when the last visible value is truncated.
`FinancialChartState::crosshair_presentation` lets a host select the typed `Standard` or
`ReplayStart` visual treatment without taking over projection or interaction. `ReplayStart` keeps
the ordinary dashed horizontal guide, applies `replay_future_mask` from the selected X coordinate to
the Plot's right edge, replaces the vertical guide with the palette's solid accent line across the
complete Plot, and paints a constant-physical-size vector scissors marker at the Crosshair point.
The mask is recorded first so the guide and marker remain crisp. The component draws this inside its
existing clipped Crosshair Canvas layer; hosts must not mount an overlay or hit-test node for the
same guide.
Replay start selection uses the hand (`CursorIcon::Pointer`) inside the plot, while retaining its
projected time guide. Shape, trade and draggable-price hover targets are suppressed in this mode;
exiting it restores normal semantic plot cursors. Axes retain their independent resize cursors.
This fixes cursor ownership in FinancialChart, rather than adding a competing App root cursor.
X/Y ticks, cursor badges, current-price/countdown and scalar value badges use one monospace
layout-options owner for both measurement and painting. Axis and badge text placement uses shaped
glyph raster bounds rather than nominal font-size baseline offsets. The right-axis width is
`ceil(widest committed content glyph width + 2 × y_axis_horizontal_padding)`: ticks, domain
endpoints and visible current/series labels contribute; the cursor never contributes geometry.
Ordinary Y labels are horizontally centered in that measured gutter and vertically centered on
their grid lines. Shared panes reserve the largest committed gutter. Static measurements are
cached; pointer motion reuses their committed projection and does not format labels for width.
Countdown capacity can still request geometry when its presentation changes. This fixes the root
cause of vertical Volume inspection moving all panes left/right: cursor text previously resized the
shared gutter on every character-width or suffix transition. It removes that measurement path
rather than retaining a hover-driven grow/shrink policy. Layout/content changes still recompute
width normally; cursor entry, movement and exit preserve plot edges, candle X positions and time.
One runtime width state drives projection, X-axis inset, Y-axis/corner width and hit testing.
Axis badges
remain centered in their ideal rectangles, and the Crosshair time badge occupies the complete
X-axis height. Every X-axis label remains
centered on its Grid Line; partially overflowing edge labels use Tileink's exact per-text pixel
clip, without a per-label Clip layer or position shift. Grid-Line culling and axis-label culling are separate:
a Grid Line disappears when its coordinate leaves the plot, while its centered label remains until
the complete glyph bounds leave the corresponding axis. Both X and Y labels use the same exact
per-text axis clip during that edge transition. Ordinary Y ticks must never clamp their centers
to keep glyphs whole: the extra ticks generated just outside the domain would otherwise remain
pinned to the top or bottom edge throughout a pan. Their centers always follow the projected
price, including outside the axis; glyph clipping and culling own their visible lifetime.
Crosshair Time/Price and Current Price badges keep
an unclamped ideal rectangle centered on their guide, paint only its mathematical intersection
with the axis, and center text against that ideal rectangle before applying the same exact text
clip. Every axis badge uses square corners; axis labels do not expose rounded geometry.
This is a root-cause layout invariant: hard-coded baselines can clip glyphs whose font metrics
differ.

Providers with a hard resident limit declare it through
`ChartDataWindow::try_with_resident_capacity`; it is independent of how many Bars the current
response contains and survives window cloning. Zero, index-overflowing capacities and capacities
smaller than resident data are rejected. Lazy loading reserves the Visible Range first and shrinks
both buffers to the remaining budget. If the viewport alone exceeds capacity, requests focus on
one stable centered slice. This fixes opposite-edge eviction/reload oscillation without discarding
visible Bars to make room for overscan or growing the provider's memory bound. Small viewports
retain the configured buffer and half-buffer hysteresis; unbounded providers retain prior semantics.

Lazy loading uses a symmetric `FinancialChartStyle::buffer_count` (512 by default). The resident
window is a bounded sliding window: crossing the half-buffer low-water mark emits one
generation-tagged `ChartWindowRequest` for the complete Visible Range plus one full buffer on each
side. This hysteresis recenters the spare range and prevents a recentered provider response from
causing another full-window request on the next one-Bar Pan. Duplicate/weaker pending requests are
coalesced until a new atomic generation arrives. The request-tracker borrow must be
dropped before invoking application code because a synchronous provider may publish the response
and re-enter chart refresh immediately. When that occurs, the outer refresh abandons its older
snapshot and composes the newer generation once, without a nested rebuild. A failed synchronous
handler rolls its pending attempt back so the same range remains retryable. Finite providers should pass emitted ranges
through `clamp_window_range`; a request beyond either end then retains the nearest boundary Bar
instead of publishing an empty generation that cannot recover through further paging.

Chart Shapes (Trend Line, Horizontal Line, Vertical Line, Ray, and Rectangle) and Trade Records are
separate application-owned objects. Visible Series (including individual scalar lines/histograms),
Shapes, and host `ChartPlotObject` content share stable `ChartObjectId` identities. Hover raises
an entire object without a color/width change; clicking retains it above ordinary objects until
selection changes or empty plot is clicked. Hover outranks selection temporarily, and remains
latched while that object's ink is hit to prevent overlap oscillation. Selection is pane-local.
Selected Shape handles retain edit priority; price guides and trade marks remain control overlays. Rectangles
expose four corner and four edge handles; Trend Lines and Rays expose endpoints. Alt disables X
snapping for a drawing gesture. Infinite Horizontal and Vertical Lines move through their selected
bodies and expose no inert endpoints. Escape cancels a draft, while Delete or Backspace emits
deletion for the selected Shape. Drag sessions retain the pointer-down Shape snapshot so immediate
application write-back cannot compound a total drag delta. The component emits typed Create/Move/Resize/Delete
events and never hides persistence or undo history internally.
Future and Alt-unsnapped Shape times use the same fractional projected-index inverse for drawing,
painting, and hit testing. Trade hover callbacks publish `Some(id)` and `None`, allowing a host-owned
structured Tooltip to close when the pointer leaves or a Shape occludes the marker.
A Trade Record with an installed click handler uses the hand cursor under the Cursor tool.
Price guides and Shapes keep their higher hit priority; drawing tools retain Crosshair and do not
activate Trade Record hover. Passive markers without a click handler do not advertise a click.

Empty, loading, and error presentation belongs to the application as a sibling overlay around
`FinancialChart`. Never declare host content as a hierarchy child of the composite chart: generated
`set_children` would replace its private Canvas and Axis layout subtree. The reusable chart does
not dynamically reparent application widgets because static render traversal and Taffy layout
parentage must remain identical.

`FinancialChart` does not clip the complete component. One stable Plot clip covers the contiguous
Background, retained Series-chunk, Plot-content, and Crosshair layer run; the main Canvas then owns
only the unclipped Title. Three private `ChartAxis` children own the X axis, Y axis, and corner.
Each Axis localizes the shared projection into its component coordinates and shares one rectangular
clip between a cached surface/label layer and, for X/Y, a lightweight Crosshair-badge layer; the
corner has no empty interaction layer. Shapes and future arbitrary Paths submit their complete
authored geometry to the Plot-content layer. New data snapshots replace only changed 256-bar Series painters when geometry and the chunk's
primary time-to-index mapping are unchanged. Absolute logical chunk boundaries retain interior
painters across append, eviction and backfill. Line/area chunks also compare the preceding join point; secondary series
compare their UTC slice. A chunk recorded during horizontal pan uses the same base right index as
its retained neighbors, so a quote update cannot shift its candles. This addresses the root cause
of redundant full-history recording during replay; scale/domain, grid, styling and extent changes
retain complete invalidation authority. Crosshair-only
samples reuse Background, Series, Plot content, Title, and all static Axis painter identities.
Changing only `ChartCrosshairPresentation` has the same interaction-only invalidation boundary: it
replaces the clipped Crosshair layer without rebuilding Background, Series, Plot content, Title, or
static Axis labels.
Static X labels exclude the Price Domain from their cache identity and static Y labels exclude
horizontal index/spacing, but both Crosshair-badge layers observe the complete projection because
badge visibility requires the Crosshair point to remain inside the Plot on both axes. Both badges use the same visible-point projection as the Plot guide. Each
badge invokes only its own time or price formatter, after visibility is known; a hidden horizontal
guide suppresses only the price badge. Corner and offscreen badges do no formatting or shaping.
This removes redundant Crosshair callback work at its source. Precise badge formatting remains
independent from the ordinary-tick plan described below.
Clamping Shape bounds into the Plot is forbidden because it invents viewport-boundary edges and
makes unchanged geometry appear resized while panning. Candle wicks, analytic guides, and
Shape-handle borders remain physical 1 px at every renderer scale; Shape-handle diameter is also
fixed in physical pixels. Geometry aligns to physical pixel centers. X-axis ticks and vertical Grid Lines now share a calendar-weighted plan. Each primary bar is
classified against its preceding actual bar: Year, Month and Day changes outrank 12/6/3/1-hour,
30/5/1-minute and second boundaries. A missing resident predecessor has no calendar-boundary
authority: the first real bar uses interval-level precision without subtracting a nominal period
or consulting exterior whitespace. Gallery and the standalone example use these component
defaults without their former duplicate clock-only formatter. The candle interval limits precision; daily and higher bars
retain their UTC business date, while intraday ticks use `TimeAxisOptions`' validated fixed UTC
offset or the IANA zone selected with `with_time_zone`. Named zones resolve the current candle
and its predecessor independently, including across DST transitions; a current-day offset must
never substitute for historical zone rules. Zoom changes how many labels fit, rather than printing a fixed full timestamp everywhere.
Equal-level selection uses a global time phase, avoiding a viewport-start modulo anchor. Actual
shaped text bounds plus a gap prevent overlaps; `grid_target_x` is the minimum center spacing.
`FinancialChartModel::time_axis` binds reactive options. Bind the same source in linked panes.
`time_tick_formatter` receives `TimeTickContext` (UTC instant, candle interval, offset and calendar
kind) and customizes ordinary ticks only; empty text explicitly omits that tick. `time_formatter`
receives `TimeFormatContext` (exact UTC instant, candle interval and effective calendar offset)
and formats the Crosshair badge independently. Its default uses `dd MMM 'yy`, adds `HH:mm`
for whole-minute intraday bars, seconds for second-granularity intervals, and fractional seconds
for fractional-second intervals. Precision follows interval divisibility, so a custom 90-second
interval retains seconds even though it lasts longer than one minute. Daily and
higher badges retain the UTC business date just like ordinary ticks; zoom never removes the
inspection date or changes its precision. The exact UTC Crosshair anchor is never rounded.
This is a deliberate separation of tick and inspection formatting, not a compatibility shim.
The tick/shaping cache is shared by Grid and Axis painters and keyed by immutable primary ownership,
viewport, font, density, calendar options and tick formatter identity. It retains only one plan,
owns the primary array and formatter identities until replacement (preventing address-reuse
cache hits), visits the visible neighborhood, performs no provider request, and never extrapolates timestamps
into unavailable lazy history. Known exterior whitespace can still project the declared interval.
A cache/font borrow must not survive an application formatting callback. Time-zone and candle-interval changes
invalidate ordinary time ticks, Grid and the precise time badge; price-axis caches stay unchanged.
These changes fix the root cause (fixed index sampling and shared full-date formatting), rather
than abbreviating already selected incorrect ticks in App code. `FinancialChartPalette`
owns all chart chrome and semantic Series, Shape, and trade colors; binding a new palette repaints
without replacing market data.
Current Price fill and foreground are separate palette roles so both Light and Dark themes retain
badge contrast. Current Price has its own clipped axis layer, independent from static ticks and Crosshair badges.
`FinancialChartModel::current_price_countdown` optionally binds `StateCell<Option<BarCountdown>>`.
`BarCountdown::at(open, close, now)` uses the host's authoritative clock, rounds positive fractional
seconds up, and holds expired confirmed bars at zero. It never creates a timer or advances bars.
Its second row shares the Current Price surface beneath the true price/guide center. Width
measurement reserves the full interval's clock format, and expiry never displays a negative value.
Countdown-only changes retain static Axis, Grid, Series and indicator painters. Omitted input
means no countdown. This is a new typed presentation capability, not a wall-clock assumption in
painting. Current Price belongs to the application-supplied atomic `ChartDataWindow`, not to
the viewport. A newest-edge window derives it from its final primary Bar; a historical provider
uses `try_with_current_price` to carry the authoritative latest close independently from the
resident range. Historical paging must never relabel the resident boundary Bar as current market
price, and an empty newest-edge window has no Current Price.

---

## Style Guidelines

- **One component per file** — never add a second widget struct to an existing component file.
- Prefer state bindings over imperative updates.
- Library components must not couple to a specific app theme; inject theme tokens via `&State<T>` or callbacks.
- **Align similar components** — compose, share traits/functions, and update siblings together; see Aligning Similar Components.
- **Setup helpers stay on the widget `impl`** until a second widget needs them; then extract to a shared module (see ElementSetup → Helper functions).
- Keep inspector controls private. General application widgets belong in `gfx_ui_shadcn`.

### Input editing commands

`Input::edit_commands()` exposes the standard undo, redo, clipboard, and select-all actions as
ordinary `gfx_ui::Command` values. Bind those values directly to Button or ActionMenu presentation
instead of reimplementing editing callbacks. Registering happens inside Input setup, so application
code must not register the same shortcuts again at the Input scope. The public command values are
Input-specific targets; generic keyboard and automation lookup still resolves the focused Input by
the stable `edit.*` command IDs.

`Input::bind_enabled` is the reactive availability contract for a standalone editor. It binds both
the interaction handle and every Input-owned edit command; application code must not watch an
enabled state and disable only the background hit target.

`InputEventArgs::on_submit` returns `Result<(), String>`, matching `on_change`'s fallible callback
shape. Keyboard submission propagates the callback's error and avoids cloning the current value
unnecessarily.

Slider has one user-value mutation path shared by pointer presses, pointer drags, keyboard commands,
and semantic set-value actions. Finite requests clip to `0..=1`; NaN and infinities return errors.
One checked computation owns the accepted value used by semantics and thumb position. A bad
reactive input retains that value and fails frame preparation until recovery or node retirement.
`Slider::set_value` and `apply_style` return `Result`; invalid initial model/size values fail before
replacing the accepted binding/configuration. Keyboard steps must be finite and nonnegative.
`value_state` returns an owned handle to the current raw model source; `value` reads the accepted
normalized value. Rebinding replaces value and availability sources completely, and native events
resolve the current model through a weak node owner. Removing or dropping the widget retires its
computation, availability subscription and in-flight grab without requiring event setup. A
disabled or replaced model cannot continue a captured drag. Input notification runs once with the
application-committed value after synchronous normalization, and stops if that publication removes
or replaces the model. Callback errors propagate after the accepted state update. Programmatic
`set_value` updates state without emitting user input. A complete style replacement also clears an
omitted old shadow and immediately updates the thumb-size transform input. These rules replace
invalid-value zero fallbacks and captured old state handles at their owning boundaries.
Checkbox, Toggle, Slider, and Select share normalized mutation paths for their public state and
event APIs. Button and Select choose a complete light or dark interaction palette at the surface's
black/white contrast crossover before applying explicit component tokens. A Button without an
explicit background preserves the component's standard default palette.

`Checkbox` owns the complete checked presentation, semantics, focus, and activation boundary.
The checked fill covers the border box, so the mark stays centered instead of sitting in the
border-inset content box. Checking draws the standard mark along its stroke from the start; unchecking removes that mark
immediately. Programmatic checked writes snap to the settled mark. Applications may replace its standard check mark through
`CheckboxModel::icon`; they must not overlay a second application-owned glyph or duplicate
checkbox interaction around the component.
`CheckboxEvents::checked` takes `MotionPolicy` directly. Choose `Instant` to disable animation;
checked presentation is mandatory. The former optional configuration could freeze the old visual
state after a model change, so it is removed rather than interpreted as another fallback policy.
Both controls snapshot their current motion before publishing a progress value. Visual observers
may retire or replace that slot synchronously; no `RefCell` borrow may span those notifications.

---

### Financial-chart execution anchors

TradeRecord timestamps and prices remain exact execution authority. Marker paint and marker
hit-testing use `ChartDataWindow::containing_index_for_time`, so their horizontal anchor is the
center of the actual resident bar containing the fill (half-open bar time range). Ordinary shapes
and crosshairs retain continuous timestamp projection. Trades in session gaps or unloaded history
are absent instead of being interpolated into another candle. This fixes the center offset at its
root; applications must not alter fill timestamps to compensate for renderer geometry.


## Linked FinancialChart indicator panes

`FinancialChartAxes` links independently scaled charts that share identical primary timestamps,
absolute resident indices, and interval. Attach the primary using `FinancialChartModel::primary_axes`
and all followers using `axes`. Horizontal viewport fields (right index, bar spacing, pinning)
and inspection time are shared; price domain and scale mode remain private to each chart. Only
the primary advances pinned time on append, even while its layout is hidden. Follower publication
cannot rewind that time. The widest measured Y-axis label gutter aligns plot X geometry.

Time synchronization reads the committed viewport and shared time cells on both sides of each
notification. Watcher arguments are snapshots: a primary's physical-pixel normalization or a
host's synchronous replacement can supersede them before later observers run. Echoing those
retired arguments caused follower plot drags to oscillate between proposed and normalized time
until stack overflow. Reading current authority fixes that cause while preserving exact shared X,
independent Y, and synchronous interaction semantics; no tolerance, deferred frame, or stack-size
workaround is used. Regression coverage includes follower/main pan and zoom at five DPI scales,
reentrant axis/source replacements, committed render projections, and bounded notifications.

Compose charts with an ordinary vertical layout or SplitPane. Call `bind_time_axis_visibility`
after model setup to show exactly one time axis on the final visible pane. Rebinding preserves
the configured time-axis height and detaches both geometry bindings from the previous source.
It also retires that visibility observer's identity: old callbacks already in a notification
snapshot cannot replay the previous geometry or style after a reentrant replacement.
The method returns `Result`; removed charts reject a new binding. Its visual refresh resolves the
current model, so changing visibility after model replacement cannot repaint the previous window.
A hidden primary OHLC series can supply the scalar pane's X
mapping without affecting Y autoscale or painting a Current Price badge.

Chart source observers, the time-axis observer, frame errors and linked-axis membership are owned
by the actual chart node. Construction registers cleanup independently of event setup. Removing
input events leaves the live data model intact; actual removal stops observer work, clears its
failure and releases the shared measured gutter/inspection even when a widget is retained.
Callbacks already copied into a notification and providers/formatters retired while executing
cannot publish a late frame failure or restore the removed axis member. Cleanup also runs when
the owning widget is dropped; registering cleanup weakly must not keep the chart alive.
Public component setup, source observer ownership, pointer-event registration and visual refresh
live in separate modules; hover, drag, wheel and selection handlers have focused source files.
These changes fix node ownership at the source rather than hiding a failure behind an empty chart.

Each model replacement retires a separate callback/refresh scope before dropping its old watches.
An old dispatch or provider/formatter result cannot repaint or fail the replacement model, and its
refresh guard cannot suppress the new model's initial preparation. Native pointer, wheel, drag,
selection and keyboard handlers resolve the same current model as the controller. They cancel
remaining writes after a synchronous callback retires that model. Callback slots and geometry
source borrows are released before notifying application code. Selection captures its pointer-down
Shape before publishing selected state, because that notification may edit the Shape collection.
Within a live model, reentrant refresh requests coalesce with Content above Geometry above
Interaction and drain before returning. Providers can move the viewport, formatters can resize
their host, and scene observers can update interaction without the refresh lock losing that work.

Model setup replaces the complete input set. Omitted annotations, trades, guides, passive lines and
liquidity use fresh empty component-owned sources; omitted Tool, selection, Crosshair and Crosshair
presentation use their declared defaults, and omitted formatters restore built-in formatting.
Detaching an external source never clears that source's value. Active drag/draft/hover, window
request coalescing, retained layer cache and prepared geometry retire with the old model. The new
request tracker is independent even when two different sources use the same generation number.
These changes fix source ownership; they do not restore an expected scene after stale work runs.
Application price/time formatters run before borrowing the shared font resources. Axis measurements,
axis badges, scalar-series labels and title formatting follow that same boundary, so a formatter may
synchronously replace its model and measure the replacement without a RefCell conflict. Font shaping
retains the existing shared cache. Series recording, plot overlays and axis-label preparation live
in separate paint modules; this fixes callback borrowing rather than catching a reentrant panic.

`PresentationMode::Histogram` accepts scalar `ValuePoint` data, includes zero only when there
are visible observations, and uses a per-point `with_color` tint when supplied. OHLC histograms
are rejected. `FinancialChartStyle::series_value_labels` opts indicator panes into colored
latest scalar-value badges; badges pack inside the axis, and values/colors participate in its
cache key independently of the provider generation. Line/Area crosshair intersections render
matching-color circles only at exact observed timestamps. Sparse/warm-up/future gaps have no
invented values. Linked inspection draws the horizontal guide only in its owning pane and the
vertical guide in all panes; this remains an interaction-layer update and retains static layers.

This fixes the absence of real indicator pane composition at the shared component layer; hosts
remain responsible for indicator calculations, legend controls, config schemas, and pane layout.

Scalar indicator panes may set `FinancialChartStyle::plot_top_inset` to reserve a legend row.
The controller, renderer and pointer interactions use the same reduced plot rectangle, preserving
shared X alignment and exact independent Y conversion. Pointer price conversion, vertical pan and
hit testing must exclude the reserved header; omitting its inset from pointer projection caused
crosshairs and manual vertical gestures to disagree with the visible plot. A regression verifies
both zero/reserved headers and rejects invalid or unavailable plot space. Regular Y-scale edge ticks keep their complete glyph bounds
inside the axis; cursor badges retain their established clipping behavior.

The custom-title clip host is bounded directly by top/bottom plot insets, with zero minimum
height and hidden overflow; its content retains intrinsic sizing. The bottom inset shares the
time-axis visibility source, so a hidden X axis releases its complete height for title controls.
Do not derive title layout constraints from the chart's post-layout `size` publication: that
feedback dirties layout after it has completed and forces a whole-tree retry on every resize.
These constraints fix both clipping and retry behavior at their layout authority.

### FinancialChart drawing geometry and capture

`ChartTool::Draw(ChartShapeKind)` selects a reusable drawing primitive. `ChartShape::try_new` accepts
the complete anchor array/slice for the chosen kind and rejects missing/extra anchors, non-finite
prices and invalid stroke widths. The kind, style and anchor storage are immutable; `anchors()`
exposes the shared coordinates and `with_anchors` validates a replacement atomically. This fixes
the root cause of fabricated controls rather than retaining an incomplete committed shape.
The anchor count governs capture and edit handles. Rendering and hit testing call the same geometry
builder. Authored bounds are never clamped to the viewport: the retained Plot clip owns clipping.
Zero-area rectangles emit no path. Axis-spanning horizontal/vertical lines retain body dragging
and expose no inert endpoint handles.

A captured Shape body drag translates every original anchor by the pointer's displacement in
logical Bar-index space, then maps each destination back to UTC for persistence. Wall-clock
elapsed time is not a screen translation: compressed overnight/weekend gaps otherwise freeze
one endpoint or stretch/jump the shape. The shared translation covers every shape kind, including
Volume Profile and multi-point controls, preserves fractional offsets with Alt, and uses nominal
interval projection beyond the resident window. Vertical-only movement leaves exact authored
UTC nanoseconds untouched. Tests exercise both directions, snapped/unsnapped movement, multiple
anchor counts, closed sessions, and off-window anchors. This is a coordinate-model fix, without
new data requests or indicator recalculation.

Single-anchor tools place on one completed primary click. Every multi-anchor tool fixes its first
anchor on the first click, previews the next anchor on free pointer movement with no button held,
and fixes it with the next click. Two-anchor tools finish on the second click; three/four-anchor
tools continue until every authored point is fixed. Creation has no drag threshold, pointer capture
or release-to-commit path. Existing shape moves/resizes and plot/axis drags remain separate captures.
The first anchor captures the tool style and Alt X-snapping policy for the whole placement.

The component owns a separate `ShapeDraft`; only the final click emits one Created event and returns
to Cursor, without overwriting a tool selected by a reentrant callback. An incomplete draft paints
its authored polyline; once all preview anchors exist it paints actual tool geometry. Drafts have
their own retained-content key and never enter the application shape list or archives.
`FinancialChart::drawing_preview()` provides a read-only derived optional shape once every preview
anchor exists. Consumers must retain its producer; it clears on commit, Escape, tool replacement,
focus loss or model reset. Pan/zoom and lazy paging project the authored anchors through the current
camera; they do not rewrite them. Outside-plot clicks/moves do not accept anchors. This fixes the
root ownership error of creating a draft only after a drag threshold rather than simulating a held
button or keeping a parallel legacy creation path. Data-driven overlays can read the same draft
while the pointer moves freely. Text input and committed-document persistence belong to the host.

Successful completion retires the draft and invokes Created in one notification batch. A synchronous
host publication and the public preview therefore settle before observers run: the same shape ID
and final anchors pass from preview to document without an intervening absent drawing. This fixes
range profiles discarding completed statistics or cancelling in-flight reads at confirmation, not
by delaying cancellation or retaining deleted data. Escape/rejection still retires a preview and
callback errors propagate; the tool-reset guard runs after the handoff to respect reentrant changes.

Release regressions cover click/hover/final-click, multi-anchor completion, single-anchor tools,
Escape, empty history, axis clicks, unsnapped time and camera changes, captured styles, and reentrant
cancellation/model replacement. Native App scenarios draw with actual clicks, not captured drags.

Regression Trend fits resident closes in the selected bar-index range by least squares, with
boundaries at two residual standard deviations. Fib levels interpolate prices, and Gann fan
ratios use the authored baseline as the 1:1 line. These are data calculations, not aliases for
visually similar straight-line tools. Shared geometry covers degenerate coordinates without
non-finite render paths. A missing temporal projection makes the complete shape unavailable;
it never replaces a missing control with a prior endpoint. Non-finite computed paths fail both
painting and hit testing. Edits report time/price overflow and invalid handles instead of saturating
or ignoring them. Range measurements display `n/a` for an undefined percentage or unavailable bar
projection, retain valid tiny base prices, and compute the full authored time span without
saturating an intermediate difference.

SVG elements with a zero width or height emit no paint, including descendants of `display:none`
rows. They must never fall back to an identity transform and paint their intrinsic view-box size.
This fixes hidden drawing-category icons accumulating at the list origin; normal positive bounds
continue to use centered aspect-fit scaling.


### UI pixel fitting defaults and motion scopes

Applications may enable `WindowConfig::pixel_align` for surfaces, text and SVGs, while
data canvases retain exact coordinates. `Widget::pixel_snap` overrides one primitive;
`Widget::pixel_snap_scope` separately permits/suspends fitting throughout a rendered subtree.
Generated hierarchies compose nested scopes; manual composites wrap their complete child paint
with `RenderCtx::with_pixel_snap_scope`. Window-layer portals remain independent.
Tabs/segmented indicators, progress fills, dropdown/popover reveals and scrollbar thickness
transitions retain pixel fitting throughout motion. Retargeting changes animation samples, never
the fitting policy. This prevents a final-frame correction from shifting stationary axes.


## Keyed collection models

`gfx_ui::var::KeyedList<K, T>` is the application-owned incremental source for `VirtualList`,
`VirtualListBox::standard_items`, `VirtualListBoxData`, `DataGridModel`, and `ReorderController`.
The shared `ListModel<T>` read adapter also accepts ordinary `State<Vec<T>>`; those sources keep
full-invalidation semantics because an arbitrary vector mutation does not identify changed rows.

Keys are unique and stable while a row exists. `apply` accepts Update, Insert, Remove, and Move
patches, validates the complete batch before changing storage, and publishes one notification.
Indices in structural patches are sequential; a move's destination is its final index after
removal. Empty batches and no-op moves do not notify. Removing and reinserting a key creates a new
row identity. Update replaces one item without requiring `T: Clone`; edits may clone only the row
being changed, as shown by the standalone DataGrid example.

Item values remain in one contiguous Vec, with a key-to-index hash map and compact row stamps.
Update-only batches avoid rebuilding that map or copying unchanged items. Structural mutations
maintain the ordered vector/index and can cost O(n). `splice(range, rows)` replaces a complete
contiguous range in O(n + k), shifting the suffix and rebuilding its key positions only once.
It validates keys/indices before mutation, publishes one sequential journal, and preserves row
tokens outside the range. Every inserted row has a new lifetime, including keys reused from the
removed range. Empty insertion into an empty range does not notify. A consumer retains its last consumed revision;
unconsumed journals remain available until all live incremental consumers have advanced. This
preserves every structural remap through reentrant notifications and batched state delivery.

VirtualList compares stable row tokens before rebinding a resident row. Explicit invalidation,
source replacement, binder replacement, or `watch_invalidate` still rebinds every resident row.
An index projection includes the complete source-index chain in its token: the stable key alone
is insufficient when a sorted row retains its view position but its source index changes.
This fixes binder identity at the model boundary, without a fallback painter or temporary cache.

DataGrid compares previous/current items only for changed rows on its active sort column. Equal
sort keys retain the existing permutation and reverse index. Changed sort keys are sorted and
merged with unaffected rows in O(n + k log k), preserving the existing source-index tie break.
Structural changes rebuild the projection. Selection, cell endpoints, and keyboard highlight
follow surviving keys. An unrelated row update keeps the editor draft; replacement/removal of the
edited row closes the editor to prevent stale writes. User scrolling retains its existing editor
cancellation policy. Typed variable-height resolution also consumes sparse source journals; see
[incremental row heights](incremental-row-heights.md) for the cache contract and application measurement.

See [keyed DataGrid measurement](keyed-data-grid.md) for the measured application workload.

Measured-height scroll anchor corrections retain an editor while its logical cell stays fully
visible, and request geometry relocation before presentation. Closing on every offset write
incorrectly lost the next draft during Tab/Enter commits; leaving the viewport still closes it.

While a DataGrid draft is active, measured-height refinement anchors its view row at the current
screen position using a signed extent offset. Anchoring only the leading row allowed corrections
above a newly navigated editor to move that editor outside the viewport and discard its input.

Virtual content queues an anchor during layout preparation. ScrollArea commits that offset after
refreshing its bounds and before constructing the child's scene origin. Applying offsets inside
the child was too late: its incoming parent origin already contained the previous offset, leaving
pixels, hit testing and semantic bounds one frame behind. Navigation also retires any superseded
measured anchor in the same pass. Automation does not insert extra frames to hide stale geometry.

## Financial chart range overlays

`ChartShapeKind::VolumeProfile` owns two UTC/price anchors, the same eight resize handles as a
rectangle, and edge-only hit geometry. Histogram bars, POC and value-area statistics are supplied
by the embedding application; they are not chart trade markers or order-book quantities.
`FinancialChartStyle::delete_shortcuts = false` delegates Delete/Backspace routing to an embedding
application's configurable keymap. Escape always cancels capture, including a held-pointer gesture;
tool changes additionally retire the component-owned capture preview.
The Volume Profile drawing tool uses the selection-cell cursor; normal chart crosshairs remain unchanged.

### FinancialChart collision cache

Drawing and execution-mark hit testing use model-owned reference-space BVHs. Pointer queries
reuse authored primitive bounds across ordinary pan/zoom/resize and rebuild precise geometry only
for candidates. Lazy history verifies overlapping absolute UTC/index mappings and invalidates
only affected anchors; source revisions are checked before observer delivery. Profile histogram
bins and filled interiors remain passive. See [collision indexing](financial-chart-collision.md)
for ownership, numerical precision, invalidation, complexity and semantic regressions.

### Selected drawing toolbar and authored styles

`ChartShapeStyle` includes `ChartStrokePattern`, optional area fill, label font size and geometry
lock. `with_style` validates an atomic edit without changing identity/anchors/text. Fill contours
come from shared shape geometry, but only outlines/labels and unlocked handles hit-test. A lock
keeps selection/deletion available while preventing native move/resize capture. Connected curve
segments retain dash phase; disconnected lines restart it.

`ChartDrawingToolbar` receives `State<Option<ChartShape>>` and emits `DrawingToolbarAction` with
`ShapeId`; the embedding application owns mutation, settings and persistence. Color synchronization
never emits an edit, selection replacement closes the picker, and width-bound buttons disable.
`drawing_toolbar_position` uses the same geometry and measured toolbar size, returning None when
geometry is offscreen or the toolbar cannot fit inside the plot. The host refreshes placement on
viewport/data/layout changes and clears the toolbar model while offscreen. Generic chart controls
must not depend on Northstar settings, Volume Profile statistics or replay archive types.


`ChartDrawingToolbar::drag_handle` is the sole host attachment point for moving the floating
selection toolbar. Its six-dot Svg publishes the Grab cursor; the parent and action buttons do
not register toolbar drag capture. Settings uses a gear and delegates to the application-owned
modal, so detailed per-drawing configuration and persistence stay outside the component library.

### Host-painted financial-chart selection and tool styles

`FinancialChartEvents::on_plot_interaction` lets a host query/select its own painted plot ink in
chart-local logical coordinates through `ChartPlotPointer`. It is consulted only for unclaimed
standard cursor interaction: native guides, shape edges/handles and execution marks retain priority.
Hit results set the pointer cursor; selection receives `None` for native/drawing claims, or the
unclaimed plot point. It does not install canvas event handlers or intercept plot panning. Event
replacement and model leases retire callbacks after reentrant publication.

`FinancialChartModel::drawing_style` supplies defaults per shape kind. The component validates and
captures them once at the first anchor click, and uses that style for every preview and the completed shape.
An in-flight gesture does not adopt later default edits. Model replacement retires the provider.
`ChartDrawingToolbar::bind_label_typography` keeps width/pattern text consistent with reactive host
font tokens. Width text defaults to 13px; plus/minus use SVG ink. The smaller six-dot grip retains
its 16x28 logical-pixel pointer area. Persistence remains a host responsibility.

Drawing-toolbar Delete and Settings match their visible SVG ink bounds and optical centers, not just their viewBox sizes. Their 28px targets and theme/hover semantics remain shared Button behavior.


### Authored order-plan guides

`PriceGuide::try_with_style` accepts a validated `PriceGuideStyle` (RGBA color, positive finite
physical-pixel width, and Solid/Dashed/Dotted pattern). Kind remains interaction identity rather
than rendering authority. Changing a guide price preserves its style; callers own preferences.
The painter uses authored appearance for each guide and adds one physical pixel on hover. Stroke
edges align again at the current DPI after camera changes, including even-width strokes. Dash
metrics remain physical pixels. This removes hard-coded guide appearance at the component owner;
release regressions cover style preservation, invalid widths, painter colors/patterns and DPI.

### Retained interactive plot objects

`FinancialChartModel::plot_objects` accepts immutable host Canvas painters with unique identities.
Use a Shape identity to group its frame and host content. `on_object_interaction` provides a
geometry-only hit query (an optional requested identity restricts the query) and selected identity
notification. Host queries must return only existing painted objects, and must not fetch data.
Built-in Series hit tests inspect a bounded neighborhood using UTC binary searches; sparse line
observations never create hit bridges. Existing shape BVHs serve preferred-object queries directly.

Every Series owns 256-bar retained chunks with stable layer IDs. Data/geometry revisions update
only affected painters; focus reorders references without changing geometry or data. Recording
snapshots retain the primary time grid and their own Series, not unrelated indicator generations.
Shape bodies cache independently of selection handles/drafts and never have a hover paint variant.
Host geometry joins the same contiguous plot clip, beneath crosshair, controls and title. An object
is drawn once even when both selected and hovered, preserving alpha. Model replacement and source
removal retire focus; externally owned Shape selection remains synchronized. Model/source borrows
must be released before scene notifications, which can synchronously change focus or replace models.

This is a root ownership fix for previously inseparable series chunks and always-on-top host
canvases. Semantic tests cover all object types, stable cache identities, no data/window requests,
unchanged viewport, overlapping picks, negative histograms, sparse gaps and synchronous reentry.

Button label weights and standard ListBox/ComboBox primary label weights can follow live
`DerivedCell<TextWeight>` values. `StandardVirtualListBoxItems::label_weight` retains its owner
through pool growth, recycling and theme replacement, alongside `label_font_metrics`.

### Validated SVG documents

`SvgDocument::parse` separates fallible parsing from `Svg::document` commit. A document shares its
source/tree across clones and records its parsed currentColor. Commit preserves the widget's live
color binding, reusing the tree when colors agree or scheduling recoloring when they differ.
`Svg::data` uses the same path. Components with multiple icon inputs must validate every candidate
before retiring events/model bindings, so a malformed second icon cannot leave a partial UI.

### Direct SVG child display rules

`BuildContext::provide_svg_direct_children_hidden` publishes a display rule on a containing
surface. Its SVG children combine that rule with inherited visibility before layout, paint, hit
testing and accessibility projection. An intervening wrapper stops the rule. Moving a child
or clearing the rule restores its authored visibility without resetting its identity or its
authored style. This lets component recipes express direct-child selectors for ordinary SVG
widgets at their source.


### Components as hierarchy roots

A styled component may be another component's root and may own externally declared hierarchy
children. `Widget::after_compute_layout` must return the resolved layout-global position of its own
root in `SceneInfo`, before a separate child view transform is composed. Generated components now
propagate that root result through arbitrary root aliases. Returning the incoming parent origin
was incorrect: sibling roots measured correctly, but their externally declared descendants painted,
hit-tested and published semantic bounds at an earlier parent's position. A nested-root regression
covers nonzero padding, a preceding sibling, multiple root aliases, changed geometry and hit bounds.
This fixes coordinate propagation at its source; consumers must not compensate with manual offsets.

### External children of a component root

A generated hierarchy appends authored children after any children already owned by its root
widget. Aliasing a component as another component's root must not replace its private layout
children: paint/trace ownership already retains them, so replacement detached live visuals from
layout. This is the root-cause correction for composable parts such as an Alert icon followed by
application-authored title/description/action parts. Construction still validates the complete
result through LayoutTree and rolls back failures.

A dynamic host preserves authored static layout children before and after its contiguous managed
range. Queued move/remove/replace indices and child-order snapshots refer only to dynamic children.
The full layout child list is captured before factories run and checked again at commit, preserving
the existing rejection of structural edits during candidate preparation. Managed roots must remain
contiguous and in committed order; gaps and externally reordered managed roots reject before any
factory runs. When the managed range is empty, the default insertion position is the end of the
current static children. A component with a trailing generated child can reconcile that child's
layout order during ordinary preparation; it must never rewrite the dynamic ownership vector.

This fixes the suffix-only assumption which rejected legitimate mutations after an external
component put its own generated static child last. Static widgets keep their normal generated
paint/hit/trace ownership; the dynamic host never adopts or retires those widgets. This is a layout
transaction fix, not a change to generated painter order or a claim that arbitrary manual layout
reordering also reorders drawing. Range validation runs only on structural mutation, never on
ordinary frames or controlled-value updates.


`RecordingScopeExt::finish_scope` closes recording scopes before propagating success, an expected
retry, or an actual paint error. Cleanup failures remain actual errors and retain both failure
objects. Generated explicit/declared clips, generated opacity scopes and dynamic host clips use
this shared protocol; a child `?` must not leave a retained clip/filter scope open. Scope bodies are
emitted once even for conditional clipping, avoiding exponential generated-code growth in nested
hierarchies. The declared clip fixes external/static children bypassing a component's own boundary;
it preserves the existing native layout order outside the host's managed range.

When a generated component shares a clipped surface with an authored widget, the authored
widget paints its owned children first and the caller records its attached child group afterward.
Both resolve the boundary from the same surface. The recording context keys the attached group's
retained layer on its first non-portal child, so the owned and attached groups keep distinct layer
identities and the existing painting and hit order.

`tests/native_declared_child_clip.rs` checks ten GPU pixels across clipped and unclipped
surfaces, rounded corners, borders, mixed child ownership and escaping portals. It closes
the window after the checks. Set `GFX_CHILD_CLIP_CAPTURE_PATH` to save the frame.
Run `cargo test --release -p gfx_ui --features dx12,native-window-tests --test native_declared_child_clip`
on a Windows desktop at 100% scaling. Ordinary test runs keep the headless checks for
alias forwarding, empty boundaries, portals, toggling and the static layout prefix.


DynChildren::foreground_children accepts an ordered set of committed ordinary child IDs. It
projects those children after the unlisted authored sequence for paint and reverse hit testing,
without reparenting, moving layout/semantic children, or changing keyboard order. Duplicate,
foreign, reserved-not-yet-mounted and retired IDs are ignored until they name a live child. The
single-child interface retains its allocation-free default path. Multiple projections cache one
Rc index slice by source publication revision and committed child-order revision; stable frames
allocate/sort nothing. Reentrant source publications cannot mutate the traversal's snapshot.
Replacement and node/window retirement cancel the exact previous watcher, including callbacks
already copied for dispatch. This supplies genuine source stacking for independently authored
pictures, outline layers and multiple badges; reordering logical children would corrupt Tab order.


DynChildren and DynSlot apply opacity through their actual host Rect. A generated `#[opacity]`
scope includes the surface, runtime children and authored children in that generated hierarchy.
When a host is the root of an aliased component, `group_opacity(true)` extends this boundary to
ordinary children declared by the caller in an enclosing hierarchy. It also works on directly
rendered hosts. Repeated scope entries for the same root apply alpha once and close on retry or
error. Grouping preserves overflow, layout and Tab order. The surface opacity property paints only
the surface by default. This fixes the missing presentation boundary at its source.

## Intrinsic presentation scopes

Generated hierarchy nodes enter Widget::begin_subtree_presentation before drawing their root and
ordinary children, then always finish through end_subtree_presentation on success, retry or error.
The default hooks allocate nothing. Root aliases forward hooks; generated components do so
automatically. A handwritten root alias that supports intrinsic presentation forwards the same
boundary to its root. Motion uses balanced nested scopes to apply opacity once to the entire node,
including children declared outside Motion<W>::view. Explicit #[opacity] still owns native surface
opacity independently. Clippable and Opacitable capabilities pass through Motion wrappers.

For scene preparation, SceneCtx::widget_child_ctx receives the real root's full opt-in Motion
basis, collapse state and unprojected layout basis. The existing #[view_transform] flag continues
to govern ordinary authored local transforms. Do not replace a root's presentation with a Taffy
origin or apply its projection a second time to descendants. This keeps geometry, hits, clips and
painting aligned without adding layout containers.


Chart axis text uses tabular *shaped advances*. Raster ink bounds can differ between equal-width
digits because their silhouettes and hinting differ. Glyph origins align to physical pixels;
centering on a guide is therefore nearest possible (at most half one device pixel), rather than
an impossible simultaneous exact ink center and integer origin for every parity/DPI. Regression
checks compare advances and prove that either adjacent pixel cannot improve centering. Grid row
headers use explicit SAFE_CENTER alignment so overflow preserves their leading index.

## Ordinary sibling paint layers

`Widget::paint_layer(i32)` changes only peer presentation priority. Ordinary children paint in
ascending layer order, with authored order for ties; hit testing traverses exactly its reverse.
Static macro children use a stack-only projection; dynamic hosts retain their projection until
structural or layer publication changes. Unchanged dynamic default hosts do not rescan or allocate.
Explicit dynamic foreground projections retain their existing precedence; static `#[overlay]`
and portal passes remain independent. Native layout, semantics, identity and Tab order stay
structural. Changing a layer invalidates stationary pointer ownership and paint, never Taffy.

This fixes the root cause of transparent overlay controls intercepting higher-layer peer buttons
(e.g. Attachment's z-10 trigger and z-20 actions). Reordering children or replacing hit targets
would have changed focus/semantic order. Layers are local to an ordinary sibling group; this is
not a CSS global stacking-context implementation. Static/dynamic regression tests and actual
Attachment Source/native pointer acceptance cover the contract.


### Patterned Rect borders

`Rect::border_style(BorderStyle::{Solid, Dashed})` changes decoration only. BorderWidths
continues to own layout width; rebinding a live style retires its previous input and dirties
paint, not Taffy. Solid remains the existing SDF fast path. Dashed paths are built only when
recording a dirty retained surface, before opening any effect or clipping scope. Path fitting
rejects non-finite work and more than 250,000 dashes before entering the vector dash iterator.

Dashed painting follows Chromium's thin/thick dash fitting, closed-contour phase and integral
half-width contour insets. Native strokes must explicitly select flat caps: Kurbo's default
round caps fill the thin CSS gaps when the curved stroke is expanded for clipping. The contour
is clipped by the actual outer/inner border ring. Inner radii inset x and y independently;
truncated original ellipses keep their Bezier segments when intersected with the inner box.
Flattening only the inner ellipse causes hairlines on zero-width sides. A path too short for
two dashes paints a solid ring directly, avoiding inside-out wide-stroke holes. Side ownership
extends the weighted diagonal joins through rounded inner corners and bounds them at the
inner corner chords, instead of stopping at the inner rectangle's vertices or claiming an
entire opposite zero-width edge. These are geometry/root-cause fixes, not component-specific offsets.
The ordinary and liquid-glass surfaces use the same final border painter.

`tests/painted_border_styles.rs` and Rect's focused regressions cover live paint-only updates,
subscription retirement, gap preservation, unequal borders, zero-width sides and degenerate
thick borders. `tests/native_border_styles.rs` renders 32 authored cases in a native window
and checks the capture size and semantic IDs. On a Windows desktop at 100% scaling, run
`cargo test --release -p gfx_ui --features dx12,native-window-tests --test native_border_styles`.
Set `BORDER_ARTIFACTS` to a directory to save the screenshot and measured bounds.

## Widget ownership at registration

Use BuildContext::validate_widget_owner(widget) before an external component registers context,
callbacks or lifetime resources from a widget reference. It first compares actual native window
identity, then checks live node and dynamic-candidate ownership. It allocates no resources and
does not dirty layout or redraw. Root aliases preserve the wrapped widget's window identity.

Numeric ElementId values can be equal in different windows. validate_owner(id) intentionally
cannot establish a widget reference's origin; callers using only an ID must still validate their
retained LayoutTreeScope first. Checking a scope created from the supplied BuildContext after
registration does not validate the original widget. The reference-based guard fixes that root
cause before any local registry mutation, rather than cleaning up a foreign registration later.
### Rectangle overflow paint and hit geometry

A positioning-aware rectangle commits its exact padding-box hit region during
layout. During rendering it updates the shared overflow mask from the same
pixel-fit plan as the surface. Descendants use that mask with the owner's
effective snapping scope and presentation transform. A change to the painted
mask gets a new retained revision, while an unchanged mask keeps its revision.
The fitted paint boundary leaves the hit region and the containing-block rules
intact.

`RectPixelSnapGrid::LayoutThenDevice` first fits both logical box edges and then
aligns the resulting paint to the backing grid. It shares the existing resting
pixel basis during Motion. This lets sampled image paint stay sharp inside a
rounded clip that follows the logical edge at fractional display scales.

The outside-only ring records after the surface fill and border. Its geometry
already excludes the interior. This order preserves the ring's fractional
coverage where the two edges share a physical pixel.
