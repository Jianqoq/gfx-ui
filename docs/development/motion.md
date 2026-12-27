# Motion

`gfx_motion` is a separate private Git crate, with its own Cargo workspace and no Rust
dependencies. The native manifest locks `https://github.com/Jianqoq/gfx_motion.git` to
the revision recorded in [Cargo.lock](../../Cargo.lock). Its independent development checkout is `../gfx_motion`.
It ports the pinned Motion algorithms; revision, MIT license, source mapping and
upstream sample regeneration are recorded in that crate's `docs/port.md`. `gfx_ui::motion`
provides the native adapter. This replaces the duplicate native timeline engine and the app's
private calendar spring at their execution roots.

## Ownership and scheduling

- A window creates its Motion runtime lazily on first animated work. Its existing animation
  phase captures one monotonic `Instant`, samples both native typed bindings and Motion tracks,
  then proceeds through ordinary layout/scene/paint preparation. There is no independent timer.
- `BuildContext::motion(owner)` validates the real owner. Each node's scope belongs to one runtime;
  actual unmount removes it immediately. A retained control handle cannot keep a removed scope
  writable. `Motion<W>` additionally retains `LayoutTreeScope`, since equal numeric element IDs
  from different windows do not establish ownership.
- Handles enqueue commands. One finite snapshot is processed per update; commands from outputs
  or completion callbacks wait until the following frame. Outputs precede completion callbacks.
  A failed output retries before completion, including at the final sample.
- Global pause/resume respects commands already queued in the same frame. A queued terminal stop
  cannot be revived by resume. Dropping a handle alone does not stop an animation.
- Numeric triggers can resolve the latest input when Motion drains the command queue.
  Uncommitted writes coalesce before a resolver runs, so a transient target cannot rewrite
  an in-flight transition's reversal history. Keep preserves the installed playhead,
  Restart reuses its keyframes, and Cancel stops the installed transition.
- An opt-in numeric velocity trigger reads the derivative of the last committed sample.
  Its resolved endpoints and local segment phase are captured with the numeric output.
  The analytic cubic derivative is evaluated only when a caller requests it for an
  interruption. Reactive writes, delayed starts, rejected samples and stale owner
  handles cannot substitute a new segment for the last committed one.
- Active tracks, pending commands and dirty derived values participate in scheduling. Delays
  publish a wake deadline; settled/paused tracks do not request continuous frames. Automation
  uses the same schedule, including pending work. Owner teardown removes pending deadlines too.

## Public entry points

```rust,ignore
use gfx_ui::motion::{Motion, MotionProps, spring, visual};

// Motion<Card> is an ordinary #[child] widget. It owns no additional Taffy node.
card.configure_motion(ctx, MotionProps::new()
    .initial(visual().opacity(0.0).y(12.0))
    .animate(visual().opacity(1.0).y(0.0))
    .while_hover(visual().scale(1.02))
    .transition(spring().stiffness(260.0).damping(24.0)))?;
card.view.configure_business_content(...);
```

`Motion::bind_motion` prepares a live `State<MotionProps>` through the same
descriptor path. A publication wakes native preparation and the latest revision
updates the retained tracks on the original widget. This lets a keyed presence
child consume a new recipe during exit or reversal. Binding a replacement or
configuring directly releases the old observer. The real owner also releases
the source and observer through the controller's retirement lease.

`MotionContext::animate` drives a `MotionValue<f64>`. `register` binds a numeric generator to a
typed output callback, which is useful for native `StateCell` bindings. Time arguments are
milliseconds and velocity is units/second; `SpringOptions::visual_duration` follows upstream's
seconds. The adapter converts to native `f32` only at the output boundary.

`MotionController` provides play, pause, complete, seek and explicit variant activation. Its
descriptor resolves per property in Animate < InView < Focus < Hover < Tap < Drag < Exit order.
Configuration prepares every target track, including duration resolution, before replacing any
live descriptor/output/track. An invalid property cannot leave earlier properties half-installed.
Repeated identical descriptors retain drivers. Physical springs redirect from exact sampled
position and velocity; time-defined springs retain upstream velocity behavior.

The wrapper binds translation, scale, rotation, opacity, numeric dimensions, padding, margins and
gaps. Rect roots additionally support uniform/individual corner radii and backdrop blur through
typed native values. Finite zero and negative scales are valid, including an animation crossing
zero. Unsupported root properties return an explicit error; foreground blur is distinct from
backdrop blur. `layout_id` connects shared elements; `LayoutGroup::new(ctx)` creates a window
namespace selected with `MotionProps::layout_group(&group)`. Native
Number/Brush bindings remain available for their other typed properties.

## Native geometry and input

Motion forwards the wrapped widget's element ID, style access, scene preparation, tracing,
portal traversal and teardown. Visual transforms compose through inherited scene geometry, so
painting, clips, pointer hits and semantic bounds move together. They invalidate the common
position channel without marking Taffy layout dirty. Pixel fitting is a presentation policy and
never feeds rounded values into the spring.

An authored transform or foreground blur creates a native foreground scope, including an identity
matrix or zero blur radius. Active layout projection and non-default sampled transforms also keep
promoted descendants local. Numeric identity previously let descendants escape to the enclosing
scope, where they could paint and receive input above later siblings. Frame recording now preserves
their local ordering. Root aliases and declared children share that scope. Adding or removing the
last such declaration requests a frame even when all sampled values are unchanged. The ordering
scope introduces no clip, offscreen surface or independent animation work. Fully opaque content
retains the enclosing scope unless another effect establishes a local one.

A finite collapsed presentation emits no pixels or pointer interior while keeping its actual
affine, Taffy identity, logical visibility, focus and semantic ownership. Scene contexts propagate
rank loss before composing descendant matrices: rotating a collapsed ancestor can produce an
invertible rounded product, which must not manufacture paint, clips, text ranges or selectable
carets. Geometry readers and drag references remain unavailable until an inverse exists again;
captured pan/drag cancels when its parent basis collapses. Recovery uses the next real transform.
Non-finite coefficients and unrepresentable noncollapsed inverses still report geometry errors.
There is no epsilon scale, identity substitute or Presence/logical-hide workaround. Ordinary local
transforms affect only their surface; a locally collapsed container still paints overflow-visible
children unless an authored clip bounds them. Independent portal placement keeps its own scope.

Opacity uses the native `OpacityGroup` and immediate `push_opacity_group` fallback. Descendant
paint determines its work bounds; the wrapper introduces no layout- or viewport-sized clip.
Its retained revision depends on alpha alone. Explicit clipping belongs to `Clippable`, while
backdrops retain their own sampling boundary. Text, SVG and Brush sampling remain native.
A wrapper used as the window's drag-preview root replays its own presentation layer;
forwarding that root directly to the view dropped opacity. Nested previews keep ordinary subtree
traversal. This fixes the root dispatch boundary rather than duplicating opacity in the view.
Ordinary layout projection uses the final real layout and an inverse affine to hold
the previous visual rectangle; interruptions continue from its current projected rectangle.
Turning layout motion off retires its driver and immediately uses final geometry. Horizontal
viewport resize and degenerate rectangles follow real layout without a projection animation.

Shared IDs promote the latest member and resume the previous lead's projected box. Followers
track its pose/crossfade while yielding pointer ownership; keyboard and semantic ownership stay
with their real nodes. `crossfade(false)` hides followers and preserves lead alpha. Equal explicit
`layout_dependency` values skip resume. Shared pending/paused work joins Presence before retirement.
Changing IDs captures the displayed snapshot before retiring the old projection resource.

Layout children resolve against their parent's current presentation instead of multiplying local
resize deltas. They share the transform-free Taffy measurement used by scroll sources. Native child
origins include authored translation; recording this placement separately keeps scrolling outside
layout-change detection. A pose transports its delta from the animation-start basis to the current
authored basis. Late lead measurements request normal scene stabilization before paint, without
advancing time or replaying commands. Invalid projection output rejects progress before publication.
Projected Rect corners now use the core radius corrector and a common ellipse silhouette for
paint, hit testing, clipping, rings and backdrop regions. Native CSS Outer shadows apply per-axis
offset correction and mean-scale blur/spread correction. The explicit analytic Drop effect retains
its native distance units. Ordinary nodes allocate no projection state; Motion roots retain an
optional presentation record. Native geometry is never fed back into Taffy or spring sampling.

Motion modifiers can nest on one physical root. The window registry preserves logical variant
ancestry and individual lifetimes; each modifier has a unique retained opacity slot. This fixes
overwritten registrations/cache identity without adding Taffy containers.

Only declared gesture feedback installs observers. Focus and drag feedback observe existing
component behavior; they do not grant focusability or dragging. Tap uses the shared
`PointerButtonObserver` from published Core commit `a8e183d94cd0e4035e19c6819f4b1f367a6924a6`.
The host also includes `2fe48ec3709d995431abbbb61cbadfea28329c0e`, which reconciles uncaptured hover
after native layout/geometry changes without replaying move, drag or value events.
Only a first Left press within the owner/subtree starts feedback. Releasing Left while another
button remains held does not end the mouse pointer transaction; the last release (including Right
or Other outside the owner) or cancellation clears feedback. Hidden/disabled owners can receive
cleanup. There is no second global held-button tracker or Left-only MouseUp termination path.

`while_hover` observes every eligible node on the resolved native hit path, including nested
Motion parents. Component `Hovered`/`HoveredOut` retain their ordinary targeting and bubble
rules. A mouse press on the hover owner defers its leave until the last release or cancellation.
Re-entry clears the pending leave, and an active drag suppresses new hover entry. Native
availability and pointer-scope changes retire stale hover state. Post-layout reconciliation uses
the same hit path without manufacturing a pointer move.

`while_in_view` intersects the target bounds with ordinary ancestor clip rectangles in their
local coordinate spaces, then with the logical window viewport. Partial and edge intersections
qualify. Portal layout starts a separate clip domain so its ordinary ancestors cannot clip it.

Focused Enter down/up uses the core `KeyboardPress` state machine. Space continues to follow the
wrapped control's native activation rules. The host's lazy `KeyboardObserver` family shares the
existing input-observer ownership/revision/resource contract, validates focus before delivery and
receives key boundaries before shortcut consumption or raw component handlers. Only the focused
tap owner enables its observer; ordinary windows and drag-only Motion do not create a keyboard
source. Repeats, blur, native window deactivation and input cancellation clear one press lifetime.
Tap owns one focus/blur lease pair and repairs a retired pair without replacing authored handlers.
The adapter updates its feedback signal and supplies default focusability without synthesizing a
click or changing business activation counts. The real-window regression also covers a shortcut
that consumes repeat/key-up, close during a press and reopening with a fresh native owner scope.

The observer publishes a position-invalidating `StateCell`; normal native preparation resolves
changed targets before layout. It never reenters layout or borrows a build context from input
dispatch, and does not introduce a timer. A declared tap surface adds PRESSABLE and default
focusability, matching upstream press's added tabindex. That focusability remains after listener
cleanup as it does upstream. Authored tab-stop policy, activation, native chrome and raw mouse
handlers retain their own ownership. The component
continues to own activation, focus, drag policy and logical open/closed state. Keyboard Enter feedback, blur/cancel and physical pointer lifetimes share the accepted core
state machines described above; drag target modification and cursor snapping use the same scope.

## Native pan and drag

`MotionProps::drag(Drag::X/Y/Both)` opts into native translation dragging. Relative
`DragConstraints`, per-edge elasticity, direction lock, momentum, snap-to-origin, threshold and
`DragTransition` are explicit configuration. Release inertia uses upstream drag defaults (750ms
time constant, rest delta 1, rest speed 10, elastic bounce stiffness 200/damping 40). Rigid drag
bounds use upstream's overdamped boundary defaults. The independent `PanSession` ports the
3-unit threshold, 100ms pre-update velocity history and long-hold/flick correction.

`on_pan`/`on_drag` callbacks receive `PanEvent` phases and finite point/delta/offset/velocity data.
They run outside state borrows during native preparation; callback failures retire the gesture's
writers and feedback before entering normal error reporting. `DragControls` is weak and validates
the window/tree before start/stop/cancel. Disabling the automatic listener leaves explicit start
available for a real held primary-pointer transaction.
Logical exit, hidden or disabled availability cancels accepted input and discards queued starts
and moves from the previous domain before target resolution; it cannot restart dragging on close.

The adapter uses existing window button/move observation and press capture, with no second button
ledger. It preserves all press/release/cancel boundaries and coalesces movement once per prepared
frame, flushing a final pending move before release. Click suppression belongs to the current
primary press; real MouseUp still arrives. Pan-only observation retains ordinary click semantics.
Nested non-propagating drags use the innermost actual hit ancestry independently of prepare order;
axis locks are atomic and window-local. Explicit propagation bypasses that drag lock.

Dragging claims the existing x/y writers. New declarations and Exit can revoke the claim; no old
animation can concurrently overwrite input. Inertia reuses the same node's runtime scope.
Completion joins only that drag's surviving axes, so unrelated looping opacity never blocks it.
Resting dragged axes without an authored Animate value become the current gesture fallback base.

`controller.drag_constraint_ref()` creates a weak native element reference used with
`drag_constraints_ref`. It rejects foreign/self/retired owners. Pointer deltas and reference bounds
are converted through the current parent/projection basis exactly once. Referenced geometry is
allocated/subscribed lazily; native transaction retries resolve parent measurements that finish
after the child before paint is exposed. Resizing/moving a referenced container wakes only its
dependents. Actual owner removal immediately releases input and reference subscriptions, locks
and callback captures even if the Rust widget/controller value remains retained. This fixes
lifetime ownership; it does not depend on a later cleanup frame or object Drop.

## Scroll sources and numeric value bindings

`ctx.motion(owner)?.scroll(&controller, ScrollOptions::default())` connects a native
`ScrollController<D>` to position/progress/range MotionValues. `ScrollOptions::offsets` is `None`
for raw container progress, or `Some(Vec<Offset>)` for compiled edge intersections, percentages,
pixels and window viewport units. The default container path and explicit offsets intentionally
differ on degenerate overscroll. Content size and viewport changes are reactive; no polling loop
or second scroll timer is introduced. Source attachment seeds the current position with zero
velocity. `ScrollValues::info` exposes the last measured axis snapshot, including its velocity;
the position MotionValue also supports its ordinary time-dependent `velocity(now)` query.

`MotionContext::values` exposes the same runtime's dependency graph. `bind(value, output)` owns a
numeric native output in the real node's scope. Control handles are weak: ordinary handle Drop
keeps the binding alive, while explicit stop, input destruction or actual owner removal releases
its callback/resources immediately. Scroll outputs retain their source; dropping the last output
unsubscribes without another frame, even when a controller or info snapshot remains retained.

Frame inputs and native output bindings have separate finite dirty snapshots. The window samples
sources, advances animations, flushes derived values, commits native bindings, then delivers
completion callbacks. Failed derived/native output holds ready completions until acceptance,
without re-publishing accepted task outputs. Seeking away, retargeting or retiring an owner revokes
the old terminal join. Callback-driven input changes wait for a following snapshot. These rules
fix premature completion at its execution root rather than masking it in individual components.

Geometry/scroll measurements can change during layout finalization or layout hooks. Normal scene
stabilization flushes only sources/derived bindings at the current runtime timestamp and retries
before paint when needed. It never advances animation clocks or consumes animation commands a
second time within the frame. Window viewport source storage and all subscriptions are allocated
only when used. One native frame epoch shares its timestamp and previous-frame velocity baseline
across late measurement passes. Repeating a geometry measurement cannot clear scroll velocity or
advance the position MotionValue's history again. Initial attachment and the first real measurement
seed zero velocity; unmeasured defaults retain progress zero, while a measured empty range follows
the upstream completed-range rule. Partial/rejected measurements cannot attach a source.

`ScrollOptions::target(ScrollTarget::new(content, element))` opts into element intersections. Both
arguments are weak `Widget::geometry_handle(ctx)` references. Their optional layout readers publish
committed, transform-free Taffy bounds relative to one native root; subtraction removes the content
root's offset without using the current or rounded painted scroll position. Animated presentation
transforms never feed back into progress. Target mode defaults to upstream All intersections and
accepts authored offset/unit presets. Hidden/pending geometry waits; visible reflow refreshes before
paint. Foreign or removed handles reject registration, and either geometry source's retirement stops
the source immediately even when values survive. Window/owner scope still owns actual lifetime.

## Existing bindings and retirement

`MotionContext::animate_sequence(&sequence, &bindings, playback, complete)` plays compiled
`motion::timeline::Sequence` tracks in the real native owner's existing scope. Bindings map track
IDs to MotionValues; missing, retired or aliased bindings reject before claiming drivers. The
compiler splices keyframes, keeps later original frames, resolves wildcards from current bindings,
and supports exact labels/relative offsets, nested/parallel plans, spring easing and segment repeats.
`SegmentTiming` contains clip timing only; group autoplay and controls use `PlaybackOptions`.

`AnimationGroup` contains weak controls for the ordinary per-value tasks. Pause, play, seek, speed,
cancel, stop and complete use the shared window clock; dropping the group keeps scope work alive.
Actual unmount retires all members and releases callback captures. No sequence timer or second
sampler exists. Completion uses accepted playback run identities after graph/native output commits;
it fires once per current run, including individual replay. Commands queued by other completion
callbacks belong to the next snapshot and cannot swallow an accepted completion. Registration and
old-driver replacement callbacks revalidate liveness; failed attachment rolls back new group tasks.

Compiled timing retains upstream second-domain arithmetic internally before converting API results
to milliseconds. Multiplying millisecond durations first moves discontinuous repeat boundaries by
an ULP; an epsilon would change semantics. Native public timestamps remain f64 milliseconds. GPU
acceptance adds15 group frames across the three-DPI/five-time matrix, checking ordinary native
translation/opacity bindings, hit geometry and retained/immediate output.

The old public `gfx_ui::animation` entry point is removed. Native component/app consumers now use
`gfx_ui::motion::binding`, `motion_manager`, and `MotionPolicy`; the complete type/method map is
in [Native Motion bindings](motion-bindings.md). Component animations are preserved for later
extraction even when their containing component crate is scheduled for retirement.

`gfx_ui::motion::binding::Binding` is the native Number/Brush binding adapter. Its former mutable
clock fields are replaced by private `gfx_motion::Playback`. Its checked `seek(Duration)` uses
content time, excluding delay. Outputs retain stable `VariableCell`/`Variable` identities, reactive
endpoints are sampled at the current frame, and a paired Brush/number commit remains all-or-none.
All easing parameters now use `gfx_motion::Ease` directly. The f32 function library, duplicate
Bezier solver, `easing::legacy` module and native `binding::easing` reexport are removed. Pinned
Motion definitions are authoritative; old same-name quadratic/cubic implementations are not a
correctness reference. In/out/in-out bindings use standard Motion curves. Custom curves require
explicit f64 design parameters. Easing evaluates in f64 before narrowing the native output.

Existing bindings freeze their caller-owned output on cancellation. Direct Motion `cancel`
rewinds, `stop` is terminal, and `retire` permanently releases a driver without publishing.
These distinct contracts preserve required caller semantics without a duplicate timeline engine.

The app calendar uses the shared physical spring with stiffness 400, damping 28.8 and a native
720ms maximum settling time. That explicit ceiling is separate from upstream duration-defined
spring solving. Open/close queued before the first frame can snap to the displayed rest value
without leaving an idle window scheduled.

## Keyed exit retention

`AnimatePresence<K>` owns a real `DynChildren` root and accepts keyed `PresenceChild` factories.
An existing key preserves the exact native widget/state; its replacement factory is discarded.
Sync admits new keys during exits; Wait admits one latest requested child after prior exits;
PopLayout temporarily takes ownership of position, inset, size and margin declarations so
siblings reflow while the exiting child retains its measured rectangle. These declarations are
moved with their subscriptions, not cloned: cloning a reactive property loses subscription
ownership on reopen. Unrelated authored styles keep their original ownership throughout.

Membership/order changes use the existing dynamic candidate transaction. A failed factory leaves
the committed membership untouched. Reopening before an already-queued removal commits revokes
that batch, retires its reservations/wake count and preserves the same subtree. Ticket callbacks
run after the queue borrow is released. Both the host and wrapped Motion owners reject foreign
tree scopes even when element IDs coincide.

At logical exit, descendant Motion Exit layers become active and Scene marks the root as
presentation-only. Painting, state and owner scopes remain alive; pointer/keyboard/commands,
semantic traversal and modal/document-scroll availability exclude the retained subtree. This
overlay does not overwrite authored enabled/visible flags or destroy declared focus, dismissal
and scroll policies; reopening restores those policies without another mount. A modal pointer
domain transition retires stale captures through the existing deferred cleanup mechanism.

`PresenceChild::retain_exit_semantics()` keeps explicit static accessibility semantics on the
painted member root through its exit. For example, a picture can keep its existing accessible
image role, name and ID while the fallback appears. The scene projects static naming metadata
without focus, activation, editable values or scrolling actions. Descendants and nodes under
another retained boundary stay outside this exception. Author-excluded roots remain excluded.
An existing key keeps its original policy when it reverses. Actual unmount removes the
retention boundary along with the node.

Removal joins descendant Exit properties and manual `PresenceRegistration`s. Paused work remains
pending until its terminal output is accepted; unrelated repeating Animate properties do not
block exit. `ExitCompletion` captures a generation, rejects stale/reopened/unmounted completion,
and wakes the host without an idle polling loop. Dropping a registration releases only its join.
Owner retirement is still the one place that destroys state, subscriptions and animation scopes.
Motion captures a weak retirement guard in its unmount registration. Calling that registration
and dropping it during window/candidate teardown both invalidate the controller and explicitly
retire channel drivers. Resolver/custom payloads, subscriptions, exit joins and geometry notifications
are released after the node borrow ends, including payloads that capture the controller. Retained
controllers reject commands after close; `current` remains a read-only last accepted value for
destructor/snapshot consumers. A callback-only cleanup missed direct context destruction and left
retained controllers alive; independent context-drop, resolver-cycle and real close/reopen
regressions cover this root-cause fix.
It also releases unmounted Wait factories and pending plans when the host value itself is retained;
subsequent reconciliation is rejected rather than reviving a removed native owner.

## Named and function variants

`MotionProps::variants` supplies local definitions; `initial_variant`, `animate_variant` and the
gesture/exit label builders select them. `variant_labels` merges ordered label arrays per property.
Parents propagate names, not their resolved property values, so children resolve each name against
their own definitions. The closest controlling named node replaces the inherited context as a
whole. `inherit(false)` stops lookup; an explicit child `animate` or gesture object replaces that
inherited definition. Animate/InView/Focus/Hover/Tap/Drag/Exit still resolve per property by priority.
Unknown names contribute no target.

Initial inheritance resolves during native preparation after hierarchy/candidate commit. It cannot
publish an intermediate default frame or allocate another layout node. A label-only parent requests
preparation even when it owns no animated property. Stable contexts retain existing drivers and do
not restart paused tracks. Removing a gesture restores the authored initial resting property when
Animate omits it; using a built-in zero/one instead discarded component-authored resting geometry.

`variant_resolver` accepts a function with typed `custom` data and current/velocity snapshots.
Resolution and all track preparation happen outside the mutable node borrow, before any descriptor
or output commit. Results must satisfy the same finite/property/scale rules as static targets.
Reentrant mutation invalidates the prepared generation instead of overwriting newer configuration.
Replacing or unmounting a descriptor releases resolver/custom captures outside the node borrow;
actual unmount also breaks resolver/controller reference cycles even when a control object remains.
Changed custom data is submitted by reconfiguring the descriptor; functions are not polled on idle
frames. Variant orchestration/delay planning is tracked separately from definition/label resolution.

Focus/drag feedback owns two individual handler leases per enabled kind. Removal invalidates
those observers in every retained dispatch snapshot and prunes their captures, preserving authored
component handlers. Losing one side of a handler pair retires and reinstalls both owned observers.
Hover uses an owner-scoped hit-path subscription. Active state for removed feedback is cleared
inside the target configuration transaction, before resolver invocation. A later cleanup pass must
not resolve an accepted descriptor a second time. Motion releases only its own hover capability and
preserves authored callbacks or later pointer-tracking policy. These changes fix listener ownership
and configuration atomicity at their roots rather than disabling entire component event groups.

## Evidence and remaining scope

Release tests cover generator/source samples, playback boundaries, queued commands, failed
outputs, subscriptions, derived-value lifetime, stale handles and scope isolation. Native wrapper
regressions cover identity, actual hit geometry, idempotence, unmount, atomic configuration,
unused handlers, drag feedback and layout disabling. DX12 acceptance renders sampled translation
and opacity at 1x/1.25x/2x DPI and compares actual GPU readback with immediate native output.
The same sampled states cover ordinary rendering, nested drag previews and wrapper-root previews.
Another 15 frames at the same DPI/time matrix cover `Motion<Content>` with a 4x4 native half-alpha
root and two overflowing, overlapping children. Pixels must show one composited subtree fade,
not clipping or per-child alpha, while logical/semantic layout remains 4x4.
Observed commands, results and the five pre-existing component test failures reproduced on a
clean baseline are recorded in the independent crate's `docs/validation.md`.

Native Presence adds 15 GPU frames across the same DPI/time matrix: exiting nodes continue
painting while native hit/semantic traversal excludes them, and terminal frames retire their
real subtree. Regression coverage includes Wait replacement, reopen-before-commit, candidate
rollback, nested/manual joins, paused exits, reactive pop-layout restoration and foreign windows.

Native execution now covers the semantic and rendering cases described here. Standard
React/DOM/WAAPI-only entry points are represented by native APIs rather than JavaScript symbols.
Complex interpolation compiles numeric/color/opaque-variable tokens; environment variables and
units require explicit host resolution. Unsupported root properties reject the configuration.
The current backend/source/performance evidence is in the independent core's
`docs/validation.md` and [frame measurements](benchmarks/motion-dx12-2026-11-05.md).

The shadcn crate owns its component-specific rules and pinned CSS parameters. Its independent
integration contract lives in `../gfx_ui_shadcn/docs/motion-integration.md`; do not replace them
with the calendar spring or use legacy components as the shadcn source of truth.

## Omitted transitions and typed SVG binding

Omitted MotionProps transitions use the core's property policy, not the explicit spring()
generator default. Ordinary transforms use stiffness 500/damping 25/rest speed 10; scale uses
550/30 and critical damping toward zero. Opacity uses 300ms cubic-bezier(.25,.1,.35,1).
Layout defaults to 450ms cubic-bezier(.4,0,.1,1). Explicit common/property transitions take priority.
Motion<W> forwards Clippable and Opacitable so component #[clip]/#[opacity] annotations keep their
native behavior independently of Motion's own opacity group.

`MotionContext::bind_values(&[MotionValue], output)` commits related attributes once after graph
evaluation and before completions. It preserves alias slots, deduplicates subscriptions and validates
all inputs before registration. It owns weak inputs; callers retain the MotionValues they need.
Input validation precedes output. A rejected output keeps the frame pending and defers completion;
the supplied callback validates its native candidate before committing related property writes.

`SvgPathData::parse` compiles SVG into absolute native Bezier geometry once. `SvgPathMorph` and
its reusable `SvgPathBuffer` mix f64 lanes without formatting/parsing strings per frame.
`MotionContext::animate_svg_path(from, to, transition, output, complete)` registers that geometry
with the ordinary owner/runtime/controls. Tween mirror swaps the template; spring follows the
source's fixed mixer over a 0..100 domain. Geometry and native coordinate range validate before
publication. The output can invalidate an existing CanvasScene; normalized pathLength, spacing
and offset use `gfx_motion::svg::PathStroke` and a grouped numeric binding. No SVG-only clock,
widget reconstruction, Taffy node or component business update is required.

These APIs operate on the native normalized Bezier representation. `SvgPathData::transform` and
`SvgPathBuffer::transform` resolve `SvgTransform` origins against cached tight fill bounds. SVG
viewports instead pass their own view box to the core transform helper. Translate/scale/rotate
composition follows Motion's CSS order, including nonuniform scale. Geometry/bounds/length commit
atomically; no SVG/XML formatting or string parsing occurs during sampling. Source serialization
and environment resolution remain explicit host responsibilities.

Macro-declared children receive the root's complete Motion basis through SceneCtx::widget_child_ctx.
This preserves projection baselines, collapse and authored view-transform policy through aliases.
Widget begin/end_subtree_presentation hooks span both the native root and externally declared
children. Generated components forward root hooks; nested scopes reuse one opacity layer per
modifier and close on success, retry or error. The wrapper's direct render path handles an
unscoped root/preview without applying alpha twice. This fixes the hierarchy boundary rather than
requiring an extra container or per-component animation loop.


## Accepted variant joins and native drag targets

`MotionProps::when(When::BeforeChildren | AfterChildren | Together)`, `delay_children`,
`stagger_children` and `reverse_children` opt a named variant tree into automatic orchestration.
The registry finds closest participating variant children in document order, including nested
Motion modifiers sharing one Taffy identity; explicit child controllers/inherit(false) start a
separate scope. Initial values are seeded before the first exposed frame. Parent targets resolve
when their run is requested; child function variants resolve when their start gate opens.
Failed planning preserves the rejected layer and unvisited requests for the next preparation.
Descendant suspension is installed only after preparing all members of the plan.

Every join observes actual accepted completion tokens. Empty targets complete immediately;
paused/repeating work remains pending. A rejected deferred start stays queued and retries rather
than consuming its FSM transition. Unmount/cancellation retires held work, and a new run replaces
only its priority layer. Unrelated Hover/Tap/Focus still run while Animate is waiting. Presence
counts a pending Exit plan even when no exit driver has started. No timer or guessed duration is
introduced. Explicit property delay, including zero, overrides inherited child delay.

`DragControls::start_with_options` accepts `DragStartOptions::snap_to_cursor`. It uses the real
primary-pointer transaction and maps the cursor into the current parent basis before positioning
the owner's measured center. `DragTargetModifier` can capture application data and resolves once
per released axis; validation and subsequent samples never invoke it. Input/session copies borrow
the descriptor's callback weakly so actual unmount releases captured resources even if the widget
or controls remain retained. The pure generator retains only the resolved numeric target.


## Native style and initial-state invariants

A Motion override is optional state on the root Style. The authored VariableCells and their
subscriptions remain intact, so stopping ownership restores the current reactive source. Numeric
dimension/spacing output affects real Taffy layout; paint-only output does not invalidate layout.
Rect consumes one sampled corner silhouette for paint, hits, clips, shadows and rings. A separate
authored-base cache prevents an owned Auto axis from reading its own animated layout output back
as its resting target. Unowned native value snapshots follow the real source rather than staying
at their constructor defaults. Initial keys retain their actual prepared state while a gate waits.

Omitted initial preserves current native values and animates to the target. `initially_target()`
is the explicit initial=false policy and blocks only the mount transition. Initial values/labels
are prepared before animate resolvers receive `VariantInputs.current`; the live controller remains
unchanged until the target transaction validates. A controlling child starts a complete context,
including initial state; initial=false itself overrides inherited initial without wiping labels.
Native mount tests compare 48 snapshots from the pinned, unmodified React visual-state hook.

Shared snapshots include current corner and rotation values. They mix through the same projection
progress as geometry/alpha; interrupted promotion captures displayed values. The live rotate tween
and shared progress compose as in upstream mix-values. Uniform animated radius outranks authored
corner defaults, while explicit animated corners outrank the uniform target. Shared paint output
must fit native f32 before progress/completion is accepted even when its layout boxes are identical.


## Intrinsic dimensions and foreground effects

`MotionProps::width_auto()` and `height_auto()` add intrinsic endpoints to the Animate layer;
setting them after `animate_variant` preserves that named variant context. Higher-priority numeric
size layers temporarily own their axes. Numeric and Auto transitions enter batched Source/Target
Taffy measurement before scene finalization. All participating nodes under the rendered root
measure the same source/final tree; mixed or unapplied passes retry before any paint, hit or semantic
publication. Coupled parent/child sizes therefore do not depend on traversal order.

Measured values are CSS dimensions: ContentBox subtracts resolved padding/borders. Percent gaps
resolve against their own content axis; other percentages use their containing block. Authored
reactive styles are never replaced. A completed Auto endpoint releases its numeric override back
to Auto so later content reflows naturally. Removing an owned size measures the final authored
fallback with retained target padding/spacing, avoiding feedback of an animated size into its base.

A pending request retains one resolved target, is idempotent during stabilization, and can be
superseded or cancelled with its owner/run. Paused/seek/complete controls replay through the shared
runtime once real endpoints exist. Rejected feedback restores the prior request generation after
rolling back active/inherited state, so an otherwise valid intrinsic request cannot become stuck.
All generators in a measurement batch validate before any target commits. No user resolver or
resource destructor runs inside the live node's mutable configuration borrow.

`visual().blur(sigma)` applies a true Gaussian foreground blur to the complete Motion subtree.
`OpacityGroup` surrounds `BlurGroup`, fading the filtered result once. Each has an independent
retained identity/revision and balanced success/error/retry scopes. Descendant paint determines
blur input bounds, preserving overflow and nested effects; layout/viewport boxes introduce no
implicit clip. Backdrop blur remains a separate capable-root property. Finite native physical
sigma validates before renderer recording.

Native child scheduling additionally accepts `stagger_children_with(interval, StaggerOptions)`:
grid/center/edge/last/index easing compiles once using live gate membership. Prepared plans,
including caller-injected random order, use `stagger_children_plan`; mismatched counts reject.
Negative delays and explicit per-property zero delay retain source semantics. Drag controls reject
unmeasured geometry; `snap_to_cursor` uses the accepted local center, and `modify_target` resolves
once per released axis without retaining a host callback in the core generator.

The final integration includes the cooperating renderer commits through `756415e7` (pointer
availability, generated slots, active descendants, toolbar focus, sibling paint order and dashed borders). It
preserves shadcn component parameters and worktree ownership. Existing component animations remain
available for later extraction; no component was deleted to make the build succeed.

Dashed border preparation consumes the same projected elliptical `Corners` as solid paint,
hit tests, background clips and effects. Border rings, inset centerlines and side ownership
share that contour rather than retaining a second circular-only path implementation. The
merged semantic tests cover nonuniform projection, unequal inset axes, thick opposite borders
and zero-width neighbors. The default solid circular border remains the native SDF fast path.

Seeking a native Number/Brush binding preserves Playback pause/play state and queues one atomic
output for the normal window frame. That obligation participates in scheduling even when paused;
rejected output retries, accepted output becomes idle, and cancel/removal discards it. A paused
terminal seek publishes the endpoint without reporting completion until playback resumes. This
fixes the root omission that previously changed the playhead without ever presenting paused seeks.

## Automatic native declarations

Rect::style_transition observes live authored native style properties without replacing their
bindings or adding a wrapper node. Execution uses the same MotionManager slots and window clock.
See [style transitions](style-transitions.md) for declaration/presentation ownership, CSS reversal,
color interpolation domains, retirement and explicit official-Taffy/remaining-CSS boundaries.
