# State, Theme, Layout, and Overlays

Rules for reactive data flow, theme bindings, layout updates, and out-of-flow UI.

## Positioning coordinates

Taffy 0.15 records the origin of an absolute or fixed node in its containing
block's coordinate system. Native ownership remains on the declared parent.
Use LayoutNode::location_in_parent when accumulating origins along native
parents. Its ordinary in-flow path reads the existing location. The out-of-flow
path walks only to the containing block and accounts for already-hoisted
ancestors. This keeps scene presentation, input, accessibility and transform-free
layout reads in agreement without introducing another layout tree. Transform-free
geometry reads stop at an independent window layout root. Their root ID identifies
the coordinate basis for scroll intersections. Motion uses the same origin for the
layout animation target, including changes to a static wrapper's margin.

Use LayoutNode::layout for unmodified Taffy geometry. The corrected origin
fixes the double-counted offsets under static wrappers. Coordinate ancestry
uses the containing block for absolute and fixed nodes and the native
parent for in-flow nodes. It ends at an independent window layout root.
This ancestry is distinct from widget ownership, which still drives
event ancestry and explicit native subtree clips.

### Positioned overflow clipping

Rect::clip_positioned_overflow opts a padding box into the CSS containing-block
rule. An absolute or fixed descendant skips the intervening clip owners when
its containing block lies farther out. The eligible clips apply to that node
and its ordinary descendants until the position chain changes again. Hit and
paint use the same rounded padding geometry, with horizontal and vertical
corner values inset independently. Logical paint order and event parents are
preserved. Explicit native child clips continue to cover ordinary native
subtrees, including positioned descendants. A component surface can select
positioning ancestry for its standard clip_children switch via
Rect::clip_children_follow_positioning. This keeps the caller's enable/disable
override on the same boundary and leaves the unconditional semantic clip flag
reserved for ownership clipping. The low-level Rect::clip_positioned_overflow
call still allows explicit ownership and positioning clips to coexist.
Unchanged scene geometry reuses the clip chain. Adjacent retained paints under
the same clip share its layer until a different clip, ordinary draw or effect
changes the painter order.

Scene adapters can read `SceneCtx::clipped_window_bounds` while presenting a widget. It
intersects logical window-space bounds with the effective positioned overflow clips, explicit
ancestor clips and the viewport. This exposes the existing scene calculation to floating
reference adapters at the source, where the clip chain is available. Rectangular edge contact
is retained for Motion viewport entry. Applications that need visible reference area check
the returned rectangle's area. Portal clip resets and singular transforms follow the same
rules as the existing scene traversal.

## State (Reactive State)

Prefer `State` types to drive UI. Avoid imperatively walking child elements in event callbacks to update properties.

### Type selection

| Type | Use when |
|------|----------|
| `StateCell<T>` | `T: Copy` (`bool`, `f32`, `Color`, `PageId`, etc.) |
| `KeyedList<K, T>` | Collections with stable keys and sparse row updates (lists and grids) |
| `State<T>` | `T` is not `Copy` (`String`, `Brush`, `Buffer`, `Vec<...>`, etc.) |
| `DerivedCell<T>` | `Copy` value derived from other `StateCell`s (e.g. `visible`, formatted numbers) |
| `Derived<T>` | non-`Copy` value derived from other state (e.g. `Derived<String>`, `Derived<Brush>`) |
| `CheckedDerivedCell<T>` / `CheckedDerived<T>` | Fallible component computations whose errors must reject the window frame |
| `AsyncResource<T>` | Application-owned asynchronous data with loading/error/retry/cancellation |

`Text::line_height_normal()` is an authored default-font metric policy. It resolves after
inherited family, weight and font size, before preparing content and intrinsic measurement. It
shares the logical ascent/descent policy with inline font-content geometry and includes the
font's own leading. This fixes native-text rows inheriting an unrelated control line height;
it is not a per-component spacing correction. Authored pixel heights retain their exact fractional
values. Switching to normal retires the previous pixel binding; an explicit `line_height` or
`inherit_text_style` leaves normal mode. Devtools pixel overrides remain higher priority. Normal
resolution does not transfer editable content authority or reshape an unchanged font on stable
frames; a missing/invalid resolved metric fails preparation rather than inventing a line height.
Components with font-relative box minima can call `Text::resolve_inherited_style` in their prepare
hook before reading the resolved font size. This resolves declarations only; it does not shape,
materialize content, or bypass ordinary Text layout preparation. Tests load a repository-owned
OFL font explicitly, matching the window's explicit-font contract without relying on host fonts.

Intrinsic text measurement preserves fractional glyph advances and line-box heights. Layout and
`Text::measure_text_size` use the same shaped-size calculation; neither rounds to integer pixels.
A 19.25px line must remain 19.25px through flex sizing, including multiline accumulation. Earlier
per-leaf ceiling inflated controls and shifted following form rows; pixel fitting belongs to the
existing paint transform. This is a measurement root-cause fix, not a component spacing adjustment.

Intrinsic text respects Taffy's available-space mode. Min-content shapes a wrapping buffer at
zero available width so the chosen word/glyph policy determines its smallest soft-wrap unit;
max-content remains unconstrained and definite widths remain definite. TextWrap::BreakWord uses
emergency wrapping only at definite widths. Its min-content contribution measures ordinary word
breaks from the same shaping cache, with isolated scratch rows. This preserves whole-word grid
and flex contributions and keeps retained paint, caret and selection geometry intact. The intrinsic
result is cached with the current measure context and retired by text/style changes. This fixes
the earlier coupling between emergency breaks and intrinsic width without changing Taffy.

Non-wrapping Text stays
unconstrained in every intrinsic mode. Treating min-content as max-content inflated auto grid
tracks and let long Alert descriptions escape their parent; this fixes measurement rather than
forcing component-specific zero minimum widths or clipping overflowing text.

`BuildContext::track_intrinsic_inline_sizes` opts a live widget into retained subtree width
measurement. After layout, read its min-content and max-content border-box widths through
`LayoutNode::intrinsic_inline_sizes`. These use an indefinite containing block independent of
the width ultimately assigned to the widget. Disabling tracking or retiring the widget drops
the results. A change that dirties a tracked subtree's layout invalidates both measures.

The query uses the same official Taffy algorithms and native leaf measurement as a real layout.
It uses a temporary layout result store, Taffy cache and text measurement snapshots. An
intrinsic pass must preserve committed positions and the text rows used by presentation and
interaction. This lets shared-column components use both width contributions without deriving
intrinsic requirements from their previously assigned column widths.

Text shaping features are gfx-owned model state. `FontFeatures` stores one value per four-byte
OpenType tag and converts to the shaping backend only at the text-system boundary. Every Text
shaping path (measurement, retained text, and Tileink text) must use the same `TextAttr` feature
set. Use `FontFeatures::tabular_numbers()` for changing numeric columns; do not switch those values
to a monospace family to stabilize width.

`TextStyle::fallback_locale` sets the locale for a font family's preferred
script matching. The nearest declaration wins through the same retained text
style ancestry as family and weight. Without a declaration, Text uses its
window's existing fallback locale. A locale update restores the authored buffer
attributes before choosing physical faces again. Both displayed text and direct
measurement use that selection. Other Text leaves keep their own scopes, and
all scopes reuse the same database, text source, and selection ranges.
The locale applies to the selected family's preferred fallback policy, while
unhandled scripts still use the normal font system path. This fixes fallback
selection for localized subtrees without recasting the window font system.

Editable `Text` has explicit content authority. `mark_edited` makes the Cosmic Text buffer
authoritative until the content property changes. It must retire any older pending
`CONTENT_DIRTY` bit at that moment so a buffer value installed before first layout is not replaced
by stale property content; a later reactive property write sets `CONTENT_DIRTY` again and
intentionally takes authority back. Consuming `BUFFER_EDITED` during layout preparation does not
transfer authority back to the property. Font, wrap, alignment, and size changes preserve the
current authority while rebuilding layout. Content, font, and buffer-edit invalidations are
consumed as soon as the buffer and measurement context have been prepared successfully; a
separate paint invalidation survives until a visible, non-zero-area render rebuilds the scene.
Hidden or zero-area labels must not repeatedly reset shaping or invalidate Taffy's measurement
cache merely because they have not painted yet.

Password presentation is an opt-in core Text policy, `Text::obscured`. The original buffer
remains the authoritative editable value, including UTF-8 cursors and exact line endings.
Only obscured text allocates a derived mask buffer; ordinary labels allocate no mask buffer,
and ordinary selection/editing allocates no second glyph buffer. Prepared flow retains copied
visual glyph arrays only when a balance/clamp projection is needed. Content/style changes rebuild
the mask, while cursor movement reuses it. Measurement, glyph paint, inline/range boxes, clamp
markers, caret and pointer hits all address that same prepared display. Visual password bullets
represent grapheme clusters, independently of the UTF-16 accessibility mask. Hit/motion mapping
retains real UTF-8 and grapheme boundaries, with
one hidden word per logical line. Reveal/conceal preserves the source, handle and selection.
Selected-text/clipboard extraction is unavailable immediately while obscured, including explicit
selection groups. The raw editing/get_buffer interface deliberately remains application-readable;
this is a presentation policy, not encryption. A component must also mark its *semantic owner*
protected; masking a child alone does not author accessibility for a separate root.
This fixes the missing core source/display seam rather than overlaying bullets on original glyphs.
The visual/accessibility distinction is independently established by official Input screenshots,
keyboard/pointer captures and Chromium's [SecureText implementation](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/layout/layout_text.cc).
A pending obscure write cannot fall back to original glyphs before preparation; the display is
empty until its safe mask is prepared. A failed-first regression covers that between-frame policy.

`Text` also owns glyph hit testing, cursor ranges, selection highlight geometry, and selected-text
extraction. Call `text.selectable(ctx)` during event setup for a standalone read-only text surface;
it installs pointer drag selection plus scoped `edit.copy` and `edit.select_all` commands. Editable
components reuse `Text::selection_handle()` instead of storing another cursor range or painting a
second highlight. `Input` remains responsible only for editing transactions, caret, IME, history,
validation, and its outer clipped interaction surface. A selection range may remain retained while
its paint is hidden so an Input-specific menu command can still copy after focus moves to the menu.
Text creates this selection state, command set, paint state, and its reactive color watcher only
when `selectable`, `selection_handle`, or `selection_color` first opts in; ordinary labels retain no
dormant selection allocations.

`TextSelectionGroup` projects one ordered logical range onto existing `TextSelectionHandle`s.
Members supply their actual native IDs, authored order and the separator before each text fragment;
blockified flex items use LF, while inline continuations may use an empty separator. Literal
boundaries participate even between empty endpoint fragments. `TextSelectionSeparator::AfterText`
emits an atomic box's trailing break only when its preceding fragment contributes selected text;
plain concatenation or trimming all newlines cannot preserve those different browser cases. The model
shares the original shaped buffers, native hit transforms and leaf highlight paint. It never creates
a shadow text buffer, focus surface, event handler or animation clock. Hosts own membership,
selection policy and input/command routing; the model does not infer browser layout boundaries.

Endpoint validation is atomic and uses live UTF-8 cursor boundaries. Member replacement preserves
endpoints only for surviving native buffers, clears retired highlights, and leaves retained leaf
ranges untouched. Content mutations require `reconcile()`: invalid endpoints clear instead of being
silently moved. Range changes touch only the old/new member intervals. Selected-text Strings are
materialized only for extraction/copy; pointer availability checks use live cursor boundaries.
All state borrows end before leaf notifications; publication generations
and inherited unfinished projections ensure a reentrant range/member change wins without leaving
old disjoint highlights behind. Dropping the final group releases its paint authority and clears
its owned ranges. This fixes shared cross-node selection ownership rather than adding per-component
selection ranges or duplicate glyph geometry.

The group's primary-pointer transaction reuses those prepared native glyph hits. The host supplies
a real member and applies its selection policy; the model never infers HTML tags or adds another
focus target. Shift retains the anchor, double press retains whole words, and triple press retains
logical lines across member boundaries. Pointer release ends the gesture while preserving repeated
clicks; cancellation also retires that sequence. Range/member publication generations and pointer
epochs prevent reentrant callbacks from reviving an older drag. Unchanged ranges do not republish
leaf paint. Pointer moves neither copy selected text nor invalidate shaping/layout.

Selection command availability is initialized when its native handle opts in and refreshed from
valid cursor endpoints. Newline-only content is real selectable text, including CRLF; testing
only for nonempty line strings incorrectly disabled Select all. Copy checks no longer construct a
selected-text String on every pointer update. These fix initialization, semantics and drag-path
allocation at the shared native handle, not in individual components.

`TextSelectionGroup::commands()` lazily creates stable native Copy / Select all actions. A host
registers these through `BuildContext::register_fallback_command` on the actual document root;
this adds no text focus target or raw/global keyboard handler. Command handlers retain a weak
selection authority, and the final group drop disables retained actions and clears highlights.
Availability derives from live UTF-8 endpoints and rendered separator semantics without creating
selected-text Strings, shaping glyphs or changing layout. Leaf and command observers may replace
the range or membership during publication; the newer generation wins. Reconciliation refreshes
Select all even when the current range is absent: the previous early return correctly skipped
leaf paint but incorrectly left empty-to-populated document commands disabled. That is a root
state-reconciliation fix, not a polling or rendering workaround.

### Native document selection

Install `TextSelectionDocument::new(ctx, root)` once on the actual application root. Repeating
the call on the same root returns the existing authority; another live root is rejected.
The native root owns its lifetime, independently of retained application handles. Preparation
admits ordinary Text in real authored tree order after the whole root has prepared. Creating an
editing handle, enabling editing, or explicitly calling standalone `Text::selectable` retains a
separate native selection authority. Text outside an opted-in document still allocates no
selection state.

Membership tracks topology, rendered visibility and inherited selection declarations. It does
not infer HTML tags from ARIA roles. `provide_text_selection_host` records intrinsic Button,
Link or Isolate behavior. `provide_text_selection_style` supplies independent authored Text,
None, All and fragment-boundary fields. Style replacement preserves the intrinsic host kind.
An explicit descendant Text overrides an ancestor None. An explicit inherited Text permits
button text selection. An ordinary linked anchor requires Alt to initiate character selection.
Isolated editing subtrees stay excluded. Native fragment boundaries default to LF, and explicit inline or
AfterText declarations preserve the shared range model's separator semantics.

An All declaration supplies the complete source subtree as one pointer range. The
outermost consecutive All owns an inherited or nested All; explicit Text and None end
that chain. Clicking or dragging onto an eligible prepared text member expands the
endpoint to both ends of that scope. Selectable explicit Text descendants contribute
when the outer scope is selected and still support ordinary selection from their own
hits. None and isolated members remain excluded. The ordinary Alt gesture on a linked
anchor keeps character selection inside a linked All scope.

Atomic endpoints are indexed in the existing authored-order membership preparation.
Policy and structure changes refresh that index, while pointer movement looks up the
first and last live text members and uses their existing buffers. Programmatic ranges
retain their supplied endpoints. The root cause was that the native pointer model only
expanded hits to characters, words or lines and had no authored subtree boundary.
[Chromium selection expansion](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/editing/selection_controller.cc#L92-L110)

A native press can hit container padding instead of a Text node. Document preparation
indexes each containing node's ordered descendant members and its effective pointer policy.
On such a press, the nearest eligible prepared caret in that subtree provides the endpoint.
Its existing line geometry, affinity and transform keep both horizontal edges correct in
bidirectional text. All uses the actual hit owner's scope, including its padding. A None
surface cannot borrow permission from a descendant with an explicit Text override.
Candidate lookup happens at a non-text press. A move uses the real hit Text, a cached All
container range, or the last member across a gap. Stable frames and pointer moves do not
scan container contents. The root cause was requiring the native hit ID to be a Text member
even when the container had eligible text and the caret could be resolved from its padding.

When a single press lands inside an existing range through an All scope, retain the
range until the stationary primary release. A move, cancellation or superseding
range invalidates the pending clear. This avoids restarting an already selected range
on mouse down. Shift permits trimming within the existing range and closes over
an All boundary when extending past it. [Chromium pointer and Shift selection](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/editing/selection_controller.cc#L276-L304)

Readings cache topology and declaration revisions. Stable frames do not rebuild membership,
republish leaf selection, reconcile sources or cancel held gestures. Known source edits are
batched separately from structural membership: `reconcile_members` updates only affected selected
leaves in authored order, deduplicates IDs and ignores retired owners. Invalid endpoints still
clear an invalid range. Its source-ID buffer retains capacity across frames. Pointer movement
continues to use prepared glyph hits without shaping or materializing copied text.

Hidden or unmounted members retire their highlights and preserve surviving endpoints.
Owner teardown retires commands and pointer observers even when application handles survive;
cleanup checks the exact lease identity. Local Text event teardown preserves document-owned paint:
the pointer/command authority belongs to the actual root, so removing unrelated leaf handlers must
not hide its range. A failed-first regression covers that ownership boundary. Standalone opt-in likewise transfers authority only after both authored commands install.
A failed registration keeps the existing document range and command tier intact.
Copy and Select all register atomically: a conflict
in the second default must not leave the first registration behind. Failed-first regressions
caught partial command registration, cleanup taking another document, and authored style
replacement erasing the native host. These are root ownership fixes.

Explicit `Text::selectable` retains independent selection. Read-only component text can use
`Text::selectable_when_standalone` to use a surrounding document's policy, including
`user-select:none`. Outside that document it retains local selection. The
fallback publishes its local focus and pointer capabilities with its Copy and Select All
commands. Attaching to the document withdraws those capabilities and removes just those
authored command definitions, since even a disabled authored command could shadow the document
fallback. Both modes share the same range, glyph geometry and paint.

Rich spans with authored vertical typography compose each span's half-leading
with the owning Text strut before taking the maximum extent above and below the
baseline. The prepared layout shares that line box with measurement, painting,
selection and caret geometry. Combining font ascent and descent before choosing
the line height made a centered Badge with 14 px and 22 px text at 28 px leading
measure 28 px. The composed line measures 31 px. The prepared row retains the
shaped glyphs and their true overflow. Ordinary text
uses the existing uniform baseline path.

Explicit selection ink colors existing underlines within the selected span of
each visual row. An underline may extend past the selection background while
still belonging to that row. Glyph highlights and underline spans use the same
horizontal edges. Paint splits the existing stroke into disjoint intervals so
transparent selected ink and translucent brushes keep their intended coverage.
Underlines previously recorded their original brush across the entire stroke
after glyph selection had already applied the selected foreground.

Inherited text style can supply selection background and foreground colors.
The renderer applies them in paint after resolving the same native ancestry
as the other text declarations. A leaf brush set by the caller has priority,
even when its value equals the handle's original color. A background-only
override keeps the original span ink. Clearing explicitly authored foreground
also restores span ink. Range paint defaults do not change glyph layout,
caret geometry, pointer membership or copying. With no visible paint range the
default foreground does not allocate retained glyph paint or split underlines.
Previously each selection handle started with one unconditional opaque blue
brush, so a component could not supply inherited defaults to its authored
children without rewriting their local settings.

An inactive selection palette is optional. The native window focus event
chooses between active and inactive colors only while recording paint. A focus
transition keeps existing cursors, ranges and source ownership. The active
window's focus state is copied into an isolated capture of its widget. Without
an inactive palette, existing selection brushes paint identically on both
sides of the transition. Previously focus loss canceled input transactions but
had no paint authority over a retained text selection.

An inherited selection-only underline is drawn beneath the glyphs only
where real text is selected. It uses the same prepared baseline and snapped
horizontal edges as the selection and intersects the text's content clip.
A synthetic line-end highlight gap may carry background paint without adding
a decoration to nonexistent text. The added stroke does not replace the
source underline, shape again, or change what Copy returns.

Independent window layout roots are physical selection boundaries. An authored All or None
on the logical owner does not extend into its body-mounted Portal. The document still owns
the floating text and places its fragments after the ordinary source in Copy order. Nested
Portals precede their enclosing Portal, followed by later sibling Portals, matching the
pinned source fixture. Attached render-only portals keep their ordinary ancestry.
Mounted surfaces retain their insertion position when logical owners reorder.
New physical roots append after the surviving surfaces.
Layout-root changes invalidate the same document and local policy caches even when logical
parents and member IDs remain stable. The root cause was reusing the logical event tree
directly for CSS selection ancestry and for the order of copied fragments.

`Input::password(true)` is an explicit single-line password policy. The retained display/shaping
buffer and semantic value contain one bullet per Unicode scalar, while edit transactions use a
local raw buffer and map selection offsets at UTF-8 boundaries. This fixes plaintext exposure and
masked-cursor corruption at the input component boundary. Copy/cut and undo/redo are disabled,
including named-key and direct-command routes; switching policy retires old text history. Paste
and IME commit use the same transaction, and password edits reject line breaks and NUL. A host
still owns transient plaintext lifetime and credential-vault persistence; this UI policy is not
an encryption or OS-vault API. Configure it before populating a sensitive value.

Double-press word rules return a nonempty UTF-8 range containing the hit character, or `None`
to leave the cursor collapsed. Invalid ranges return through `pointer_pressed` and the ordinary
input error boundary; they never select a different Unicode word as a fallback. The press commits
its click sequence only after validation. Custom rules run against a stable line snapshot outside
internal borrows. Replacing the rule or editing its source invalidates the answer before range
validation/publication, including when a group owns the click sequence. Default Unicode/separator
queries read the prepared line directly without cloning it. Resetting or reconfiguring the
selection inside a rule also retires the pending press. This fixes callback ownership rather than
repairing a rule's output or allowing an old answer to override newer text/policy.

`State::revision()` and `StateCell::revision()` expose a source-local publication counter shared by
clones. It advances after committing a write and **before** observer delivery or batch enqueue,
including explicit notifications; no-op `set_if_changed` leaves it unchanged. This permits caches
to verify committed source publications during a batch without waiting for invalidation watchers.
It is neither a value hash nor an identity across different sources. Raw storage mutation through
`get()` must still publish via the source notification API before reactive consumers can rely on it.

### Binding patterns

`bind_cell` initializes its output when installing the computation. Palette color bindings use the
shared component helper and publish that initial color once; a preceding `set` would notify every
downstream observer twice. Rebinding first retires the previous palette source.

The same rule applies to component palettes, radius tokens, derived visibility, selection and
interaction outputs: `bind_cell`/`bind_state` publish their initial value. Plain `State::watch`
does not initialize an output, so a watcher-based binding still needs its explicit initial write.
Separate per-input bindings remain separate computations; this cleanup removes the additional
eager write rather than changing that scheduling contract.

**Bind properties to state** (elements redraw automatically when state changes):

```rust
self.check_mark.visible(&self.checked);
self.label.text(&self.value_text);
self.bg.color(&self.row_bg);
```

**Derived state**:

```rust
self.thumb_x.bind_cell(progress, |v| v * TRACK_WIDTH);
self.value_text.bind_cell(progress, |v| format!("{:.0}%", v * 100.0));
```

**Explicit notification batches**:

```rust
use gfx_ui::var::{batch, DerivedCell, StateCell};
let bid = StateCell::new(100.0_f32);
let ask = StateCell::new(101.0_f32);
let spread = DerivedCell::computed([bid.dependency(), ask.dependency()], {
    let (bid, ask) = (bid.clone(), ask.clone());
    move || ask.get_val() - bid.get_val()
});
batch(|| {
    bid.set(102.0);
    ask.set(103.0);
});
assert_eq!(spread.get_val(), 1.0);
```

`batch` writes source values immediately, then coalesces notifications and element invalidations
at the outermost boundary. Reads of derived outputs inside the body may still see the old value;
render after the boundary. Nested batches preserve return values and join the outer batch.
`computed` lists every input explicitly and shares one recompute across those inputs. A dependency
diamond settles in topological order before ordinary observers run. `computed_eq` stops unchanged
outputs. Existing separate `bind_cell` / `bind_state` callbacks retain their separate meanings and
run once each for a changed input; use `computed` for one shared multi-input computation.
Retiring an input cancels its callbacks even in an existing dispatch or batch plan. Shared computed
work still runs once if another triggering input remains live. Clearing all inputs or dropping the
last derived owner cancels the producer, including publication after a reentrant retirement.
Outside a batch, notifications remain synchronous and use the persistent dispatch snapshot.
An observer's reentrant writes settle before the next observer; those new writes may cause a new
notification of the same state. Ordinary watchers are side effects, not dependency declarations;
model normalization belongs there, and observers can see its intermediate values in registration
order. `StateCell::watch` receives the latest value at invocation, including after reentrant writes.
Observer order also survives reuse of a removed registration's storage slot. The registry maintains
a contiguous registration order independently of SlotMap identity storage, while notifications keep
using the same immutable dispatch snapshot until registrations change.

This is not a rollback transaction: a panic in the body still flushes committed writes before
resuming. A callback panic interrupts delivery and releases scheduler ownership so future updates
work; it does not promise that interrupted derived propagation has completed. Dependency cycles
are rejected at binding time. Binding and computed closures must be pure.

Component-wide animation teardown uses `MotionManager::remove_component_animations`. The
unused duplicate `remove_animation` entry point was removed; individual runtime removal remains
an internal operation with its own owner-index and trigger retirement semantics.

### Reactive failures

Synchronous observers cannot return `Result`. A component obtains a
`gfx_ui::errors::FrameErrorReporter` from `BuildContext::error_reporter()` and reports an actual
preparation failure instead of logging it and publishing an empty or fabricated result. Keep the
last accepted state until a successful source update can call `clear()`. Failures remain active
across frame attempts; cloning a reporter shares one owner, and dropping its final handle retires
only that owner's failure. Reporting and clearing request a redraw. The original error chain and
element identity survive the frame boundary.
`AppError::Other` keeps its erased error as a source rather than forwarding that error's source.
Its display stays unchanged, while context layers and concrete root errors remain downcastable
through reactive/frame/cleanup boundaries. This fixes error-chain loss instead of parsing messages.
`FrameErrorReporter::new_owner()` creates an independent failure owner in the same window when a
model or operation is replaced outside `BuildContext`. It shares the registry/redraw channel;
retiring an old operation cannot clear a new operation's error. Cloning still shares one owner.

Use `CheckedDerivedCell` or `CheckedDerived` for a pure fallible computation. Construct it with a
dedicated `ctx.error_reporter()`, list every source in `bind`/`bind_eq`, and bind properties to
`as_state()`. Rebinding replaces the complete computation atomically and needs no prior
`clear_bindings()`. Repeated dependencies register once; batches share one callback. A failed
sample publishes no value and keeps the frame failed until recovery, replacement, explicit
clearing, or destruction. A callback retained by an older dispatch cannot report or publish after
its computation is retired. This replaces component-local Result-state/observer bridges.

Bind a node-owned checked computation's `clear_bindings()` to `BuildContext::on_unmount` during
construction, independent of event setup. Retaining the widget or output after node removal must
not retain an active frame failure or source subscription. Input-event teardown alone preserves
the live computation. Operation-owned reporters instead retire with their operation; a window's
reporter must not be cleared merely because an unrelated node disappears.

Retiring a model must detach its subscriptions and invalidate callbacks already copied into a
notification snapshot; dropping a `WatchHandle` alone affects subsequent notifications. The virtual
tree invalidates source/node generations at actual removal. Devtools groups its two session
observers under one model generation and removes the previous selected/hovered derived bindings
when replacing the session. These changes fix retained-owner and stale-model work at its source,
instead of merely clearing an error while leaving the failing computation active.

FinancialChart owns its source/time-axis observers and linked-axis membership through a node
lifecycle scope. Callback leases stop work after actual removal, including an observer retained
by the current notification. Visual refresh checks ownership again after application providers
and price formatters return, before reporting errors or publishing a new scene/gutter. Event-only
teardown preserves the live model. Time-axis visibility rebinding removes the previous geometry
dependencies and retires that binding's observer identity. An old notification cannot overwrite
the replacement's geometry or style. The new observer is installed before its initial publication,
and later source changes resolve the current visual model.
A zero-area chart axis paints no crosshair badge and performs no badge formatting or shaping.
Stacked panes hide intermediate time axes by setting their height to zero; submitting a degenerate
badge rectangle still produces SDF edge coverage and leaves a short line at the pane boundary.
The axis painter rejects the hidden geometry before creating any draw, while the visible bottom
axis retains its ordinary crosshair timestamp. This fixes the paint source, not the divider style.

Each chart model also owns its own callback and refresh scope. Rebinding retires that scope before
dropping watches, preventing old notification snapshots and late provider/formatter results from
publishing into the replacement. Current native handlers and retained controllers resolve one
shared current visual binding; controllers do not retain the widget. An omitted optional model
source creates fresh component-owned state instead of retaining the previous external binding.
Interaction callbacks release handler/source borrows before user code and stop subsequent writes
if a synchronous notification replaces their model. Drag/draft/hover, request tracking and caches
are reset at the same model boundary. Reentrant refreshes within one live model coalesce by
Content, then Geometry, then Interaction priority and drain before preparation returns.

Layout runs its structural safe phase before checking reactive failures so a parent can remove a
failed view. Active failures then reject frame preparation before GPU recording or submission;
automation and semantic snapshots reject them too. Check the same reporter before an imperative
operation that would otherwise consume a rejected source. This owner-scoped state is separate
from the dynamic-mutation cleanup error queue, whose errors drain only after safe-phase cleanup.

### Derived binding rules (required)

**Never call `set` / `update` on any state inside a `bind_cell` / `bind_state` closure.** Derived bindings are re-run when their source state changes; writing back to state from inside the closure triggers another notification, which re-runs the closure, and so on — this easily causes an infinite loop.

```rust
// BAD: infinite loop
derived.bind_cell(&source, move |v| {
    other.set(compute(v)); // do not do this
    compute(v)
});

// GOOD: derive only; write to source state elsewhere (e.g. event handler)
derived.bind_cell(&source, |v| compute(v));
other.set(...); // only in on_clicked, on_changed, etc.
```

Binding closures must be **pure**: read inputs, return the derived value, no side effects.

Each ordinary `bind_cell` / `bind_state` call replaces that source's registration while preserving
other inputs. Call `clear_bindings()` when replacing the complete input set. This retires all edges
before dropping captured values, so reentrant destruction cannot revive an old dependency. Checked
bindings replace their complete computation atomically without a preceding clear.

Read a non-`Copy` input into the computed result and release its borrow before publishing the
derived output; an output observer may legitimately normalize that input synchronously. Retaining
`as_state()` keeps the output alive without retaining its producer. Moving a `Derived<T>` into a
`Variable<T>` transfers the producer's ownership; cloning that variable shares only the value.

`StateCell<T>` and `State<T>` keep an `Rc` dispatch snapshot that is rebuilt only when watcher
registrations change. Notification clones that `Rc` without allocating or retaining a registry
borrow. A synchronous callback may therefore add or remove ordinary watchers; their current snapshot
completes, and registry changes apply to the next notification. Derived bindings check their
separate retirement state before invoking a captured callback. Replacing a registry snapshot must
also release the retired `Rc` after the registry's `RefCell` borrow ends: dropping one callback may
drop another `WatchHandle` into the same registry.

The declarative resource runtime has its own scheduler. Derived resources follow the same rule. A watch queues direct Derived roots into one topological
propagation transaction. A recompute queues dependents only when its output changes, so unchanged
branches stop without redundant downstream work. Do not install a watch per dependency edge: a
diamond graph would otherwise publish a transient value after one branch updates and before its
sibling does. The scheduler advances its pending cursor only after the current recompute has queued
direct dependents, keeping ordinary acyclic propagation O(V + E).
Node `Visible` and `Enabled` conditions
may reference Bool State or Derived resources. Visibility binds directly to the state; Enabled
uses retained watch handles that are cleared before model rebinding.

### Asynchronous application data

`gfx_ui::resource::AsyncResource<T>` publishes ordinary derived bindings from owned snapshots.
The application registers `ResourceCompletion<T>` on its existing message boundary and calls
`apply` on the current owner; tasks never mutate UI state directly. Request identity checks reject
late results after replacement/cancellation, and refresh/failure preserve the last successful
value. Keep the resource in application state and retain selectors for property binding. Its
cancellation scope comes from the supplied executor. Event contexts and open windows expose a
window-lifetime scope, while application message handlers receive the application scope.
See [asynchronous resources](async-resources.md) for setup and ownership rules; the declarative
resource runtime described above is separate.

### When not to use State

- Values that never change after creation (fixed label text, constant sizes) can be set directly.
- One-time, non-reactive configuration belongs in `setup_styles` / `setup_model`.

---

## Theme

### Principles

- **Use theme when you can**: don't hardcode values that need to switch with the theme or be reused across components.
- **Inline constants** (`Color::rgb(...)`, fixed icon paths, etc.) only for values used in one place and never expected to change.
- **Theme is a collection of stateful values** — a struct whose fields are `State` / `StateCell` / `Derived` / `DerivedCell`, one per token. Include **every value that changes when the theme switches**: brushes, icon draw lists, shadows, labels derived from theme, and any other reactive property tied to the palette.

### Theme structure

Group theme tokens into a dedicated struct (per app shell, per page, or per component):

```rust
pub struct ShellTheme {
    pub app_bg: Derived<Brush>,
    pub body_text: Derived<Brush>,
    pub chevron_icon: Derived<IconDrawList>,
    // any other state that must update on theme switch
}
```

Bind elements to theme tokens in `setup_styles` / `setup_model`:

```rust
self.heading.color(&self.shell_theme.body_text);
self.icon.draws(&self.shell_theme.chevron_icon);
```

Pick the state type by value kind (`Derived<Brush>` for paint, `Derived<IconDrawList>` for vector
icon commands, `DerivedCell<Color>` for `Copy` values used in layout, etc.).

Corner radii may also be application-owned reactive theme tokens. `Rect::border_radius` accepts a
plain `BorderRadius`, `&StateCell<BorderRadius>`, or `&DerivedCell<BorderRadius>` and replaces any
previous binding through the same subscription lifecycle as other `VariableCell` properties.
Radius invalidation is paint-only: it rebuilds the retained surface and its effects without
marking taffy layout dirty or animating the transition. Use `Rect::pill_border_radius()` when the
shape must remain a capsule as its measured size changes; do not encode pills with a large numeric
radius.

`FocusRingStyle` passes authored width and corner radii directly to its Rect. The shared primitive
boundary rejects non-finite/negative geometry, including direct writes to public style fields;
focus rings must not sanitize invalid configuration into an invisible zero-width ring.

Styled scrollbar configuration rejects non-finite/negative dimensions and requires
`resting_thickness <= hover_thickness <= hit_thickness`. `ScrollArea::scroll_bar_style` returns a
`Result` and validates before changing either axis or reserved width; ListBox validates before
applying its style. Internal visual application consumes that accepted style without another
normalization pass. Visibility and expansion samples use checked derived values, so invalid
progress fails the frame and a valid sample recovers instead of substituting zero.
Complete ScrollArea style setup validates before publishing axes or placement as well, preserving
the whole previous style after rejection. Each scrollbar node owns its visual computations.

Rect layout preparation and finalization validate authored radius, opacity and shadow only
when their dedicated geometry-validation bit is pending. Build, setters, reactive geometry
bindings and Devtools override changes set that bit. Successful validation consumes it even
while hidden or before the first paint; failure preserves it for retry. Paint invalidation is
independent and remains pending until a successful retained rebuild. This fixes repeated checks
of unchanged hidden/unpainted surfaces without delaying errors or skipping widget preparation.
Finalization checks the validation bit again because bindings can change after preparation.
Layout size and border-width validation remains unconditional; standalone RectProps painting,
clipping and hit testing still perform full validation independently of widget dirty flags.

## Layout

`StyleExt::box_sizing` binds Taffy's existing border-box or content-box policy through the
ordinary layout property path. The default is border-box. A content-box size excludes
padding and border from the authored dimensions, constraints and flex basis. The committed
geometry reader still exposes the actual border and padding boxes. This fills a missing
native authoring property while keeping the stock Taffy sizing algorithm.

`StyleExt::align_content` binds content-group alignment through the ordinary layout-property
path. In block formatting, `SAFE_CENTER` centers content that fits and starts overflowing
content at the block start. This exposes the existing Taffy block alignment separately from
the inline distribution and item alignment settings.

Assigning a static value equal to a bound layout property's current value retires the
subscription while preserving the committed geometry. Equality suppresses invalidation and
stable static values allocate nothing. The shared setter previously returned before retiring
the binding, so a later change from the old source still affected visibility and box sizing.

### Visibility with layout participation

Use `Widget::paint_visibility(PaintVisibility::Hidden)` to suppress a box's paint and
pointer targeting while retaining its size, placement, and overflow geometry. The default
`Inherit` uses the physical parent's committed policy. A child with `Visible` can paint
and receive input inside a hidden parent, including the parent's clips and transforms.
Independent window layout roots begin a new paint-visibility ancestry. The policy retires a
focused owner that becomes hidden and omits the hidden node from ordinary semantic navigation.
It still traverses descendants so their explicit visibility can be respected.

The policy commits during scene projection. Reactive updates schedule a redraw and recheck
pointer boundaries without rewriting Taffy styles. Use `StyleExt::visible(false)` or
`Display::None` to remove a box from layout.

### Inline-size containment

`StyleExt::contain_inline_size` opts a horizontal layout box into inline-size containment.
Its intrinsic width comes from its own constraints, padding, border, and explicit tracks.
Child content still participates in block sizing, positioning, overflow, and paint.
When the parent has already assigned a width, layout uses that width directly.
The native layout adapter runs the official Taffy algorithms with an empty child view for
intrinsic inline measurement and restores the normal child view before real layout.
It retains Taffy's topology and measurement caches. The first opt-in clears stock layout
caches once so cached results cannot outlive the geometry store that produced them.
A tree that has never opted in continues to use the stock Taffy runner.
Both paths use the official Taffy 0.15.1 hidden out-of-flow rounding semantics.

### Intrinsic block measurement

`BuildContext::track_intrinsic_block_size` opts a subtree into a separate content-height query.
It uses the owner's committed border-box width and an indefinite block constraint. The scratch
layout uses the official Taffy algorithms with independent caches and leaf measurement contexts.
This gives shared layout allocators a natural height even when the same subtree uses a definite
height to resolve its descendants in the visible pass. Feeding that visible height back into the
allocator creates a sizing cycle.

The query runs after committed layout. It reuses its sample until the subtree is dirtied or its
used width changes. `LayoutNode::intrinsic_block_size` reads the sample. Opting out or retiring
the owner releases the cached entry. Ordinary trees keep the existing layout path.

`BuildContext::track_intrinsic_block_size_at_width` supplies an independent border-box width
for the same scratch query. This keeps the natural height at a formatting width that differs from
the presented width, as required when table columns collapse. Receiving a new presentation width
does not invalidate a fixed-width sample. A changed query or dirty subtree replaces the sample.
The query leaves the committed geometry and prepared text unchanged.

Some formatting contexts need an indefinite block percentage basis even when decoration or
siblings give a box a used height. `BuildContext::set_indefinite_child_block_basis` projects
auto height, minimum, and maximum for percentage declarations on direct in-flow children.
The projection preserves authored styles and reads the current physical children on each layout.
Only nodes whose effective projection changes invalidate their cached layouts.

### Anonymous inline runs in block containers

`BuildContext::set_block_inline_layout` opts a block container into grouping its adjacent
in-flow inline boxes between block children. A native block otherwise gives each inline widget
its own block row. The projection supplies anonymous Taffy rows to both committed layout and
scratch intrinsic measurement. Hidden and absolutely positioned children stay under the native
containing block and do not break the adjacent run. The rows inherit inline direction and
justification and support optional wrapping and a minimum run height. They group native atomic
widgets and text boxes. They do not implement a browser's shared text formatting context or
per-line struts across wrapped native widgets.

The rows exist only in physical layout. Node identity, child order, accessibility and input
use the authored tree. A child style or attachment change dirties the group's physical cache.
After rounding, coordinates are exposed relative to the authored parent. Removing the policy or
retiring its owner releases the anonymous rows and retained layout results.

### Generated visual placement slots

`StyleExt::layout_slot` and `LayoutTree::{set_layout_slot, layout_slot}` expose
Before/Content/After slots for generated visual children such as CSS-style pseudo
boxes. Numeric `layout_order` remains the primary flex/grid key; the slot is a
secondary key, followed by stable authored order. Ordinary block flow ignores
numeric order but retains generated before/after placement. This avoids numeric
sentinels that incorrectly outrank caller-authored negative/positive orders.

The framework keeps a single sparse placement map and stores an authored child list
only where Taffy's input projection differs. Default trees retain the existing fast
path; unchanged metadata does not invalidate computed layout. `set_widget_style`
publishes order and slot together to avoid two placement passes. Reparenting,
removal and candidate rollback share the existing metadata lifetime rules. This is
an input projection onto the official Taffy tree, not a Taffy fork or an adjustment
to computed coordinates. Slots do not alter ownership, semantic/Tab order, paint or
hit traversal. Components must separately exclude decorative semantic subtrees and
set their pointer policy. Marker uses slots for its real flex-growing generated lines.

Grid item placement is public through `StyleExt::grid_row` and `grid_column`, accepting the
underlying Taffy line/span/named-line model and either static or reactive values. They use the
same layout invalidation and source retirement as other layout properties. A reactive placement
moves the retained node in real grid tracks, including negative lines and multi-track spans;
it must not reparent children or emulate placement with painted offsets. This completes the
existing grid style boundary for independent native components such as Alert icons and titles.


`StyleExt::layout_order` accepts a plain/reactive i32 placement rank (default zero). Flex and grid
parents place siblings in stable ascending rank order; ties retain authored order. Block parents
retain authored placement, and switching back to flex/grid restores the configured ranks. This is
a placement API: it does not change paint/hit stacking, semantic child order or keyboard traversal.
Do not represent it by reparenting widgets or translating completed layout rectangles; actual
Taffy line breaking, grid auto-placement, sizing and reverse directions must see the projection.

Taffy 0.15 exposes no style order field. The framework therefore maintains sparse nonzero ranks
and an authored child slice only for parents whose Taffy placement sequence differs. Taffy remains
the single ancestry/layout owner; LayoutNode::child_ids and all structural/candidate APIs expose
authored order. A rank-only update does not publish a topology revision. Sorting occurs only on
rank, participating display or child-list changes; stable frames neither sort nor allocate.
Unordered add-child construction retains its original constant-time path. Reparenting, child
retirement and failed candidate construction must clean up the corresponding sparse projection,
while detached live children retain their own configured rank for a later attachment.

Primitive/custom Widget style publishers use LayoutTree::set_widget_style(id, widget.style()) so
both Taffy fields and the native placement rank are flushed under the same layout dirty protocol.
The lower-level set_taffy_style preserves native ranks and refreshes a parent's projection if its
display changes. Rebinding/retiring a rank source uses the ordinary style-owner subscription rules.
Nine semantic/edge regressions cover real placement, wrapped lines, grid/block changes, equal and
extreme ranks, stable caches, reparent/retirement, candidate commit/rollback and actual live Widget
semantic snapshots. This closes the missing placement authority rather than compensating specific
Input Group coordinates. CSS order-modified painting remains a separate capability.

`LayoutTree` owns the raw Taffy table and its live-node index. Read a group of fields through
`tree.node(id)?`; the resulting immutable `LayoutNode` borrow proves liveness until those reads
finish. Its geometry, style, parent, child IDs and ancestors need no repeated membership checks.
Individual ID getters still return an error for an unknown or retired node. In particular,
`parent(id)` returns `Result<Option<ElementId>>`: an error means the node is unavailable, while
`None` means a live root. Do not turn failed layout reads into dirty, hidden or zero-size defaults.
Layout and visibility watches require a live owner; reconciliation cancels a retired listener
before reading it again.

Hierarchy mutations preserve a single parent, unique children and acyclic ancestry before exposing
the update. Adding an already-attached child is a no-op; reparenting detaches the old relation.
Duplicate children, missing IDs, cycles and removing an unrelated child return errors before
mutation. An unchanged child list does not dirty layout or advance the structure generation.
Ancestor traversal includes the start node and reaches the root without a diagnostic depth cap.
Candidate publication uses these topology guarantees rather than rebuilding another ancestry graph.

Retiring a node releases its measurement context immediately, including during candidate rollback.
Taffy 0.14 leaves its secondary context map populated after node removal, so the layout owner
explicitly clears it. This fixes retained text buffers at their ownership boundary. Removing a
parent detaches its still-live children; their measurement contexts remain until they retire.

Use the `StyleExt` trait's chained API for taffy layout properties:

Inherited visibility updates skip unchanged parent values. This removes redundant shared-cell
reads and writes during layout traversal; it does not skip widget preparation or clear pending
local visibility/layout invalidations. A changed parent value must still be stored when the
widget itself is hidden, so showing that widget later uses its current ancestry. Only changes
to effective visibility request inherited-visibility redraw and layout invalidation.

`StyleExt::flex(grow)` follows actual browser flex:<number> expansion: reactive grow, shrink one,
percentage-zero basis. It replaces all prior basis/shrink bindings through their ordinary owner
protocol. Do not collapse percentage zero to a zero length: an indefinite containing main size
resolves a percentage basis against content, while 0px is already definite. The old helper claimed
0% but stored 0px. A failed-first regression locks the unit and replaced-source semantics; real
layout tests check live free-space proportions in both definite rows and columns. An official
Input Group browser probe independently showed only changing 0% to 0px reproduces Nova's 36px to
32px block-control collapse, so this is a shorthand root-cause correction, not a height workaround.
Taffy's upstream algorithms and dependency remain unchanged.

`flex_wrap` accepts either a Taffy `FlexWrap` value or reactive `StateCell`, with the same
layout invalidation and binding replacement semantics as `flex_direction`. Wrapping is resolved
by Taffy, allowing narrow action rows to grow vertically without shrinking or overflowing controls.


```rust
use gfx_ui::prelude::{flex_row, flex_column, align_center, justify_center, px, pct};

self.row
    .width(pct(100.0))
    .height(px(44.0))
    .flex_direction(flex_row())
    .align_items(align_center())
    .justify_content(space_between())
    .gap(px(12.0))
    .pad(px(16.0));
```

Common units:
- `px(f32)`: fixed pixels
- `pct(f32)`: percentage (relative to parent)

Layout values go in `setup_styles`; data-driven sizes (e.g. slider thumb position) are bound via state.

### `x` / `y` vs `inset` (required)

Application affine bindings and framework interaction motion invalidate the common position
bitset only. Primitive paint flags reuse the same numeric bits for unrelated properties (such
as Text color and Svg data); writing `POSITION_DIRTY` there both rebuilds retained content and
fails to notify scene positioning. Assignment and later reactive publications must use the same
common channel, consumed by scene finalization after publishing visual/layout origins and
position-hook notifications. Primitive renderers must not clear a common position bit from their
paint flags. This fixes the invalidation-channel root cause; raster-grid and actual paint changes
retain their independent invalidation paths.

Two ways to move a widget, with very different cost:

| API | What it does | Dirty flag | Triggers taffy relayout? |
|-----|--------------|------------|--------------------------|
| `inset_left` / `inset_top` / `inset_*` | Changes taffy absolute-layout offset | `LAYOUT_DIRTY` | **Yes** |
| `x` / `y` | Applies a post-layout translate (`transform.offset`) | `POSITION_DIRTY` | **No** |

**When position changes at runtime, prefer `x` / `y`.** Reserve `inset_*` for one-time static anchoring in `setup_styles` (e.g. badge corner offset, `inset(0)` on a full-screen scrim).

```rust
// GOOD: static anchor once, dynamic motion via translate
self.panel
    .position(absolute())
    .inset_left(px(0.0))
    .inset_top(px(0.0))
    .x(&self.panel_x)
    .y(&self.panel_y);

// BAD: rebinding inset on every position change
self.panel.inset_left(&self.panel_x);  // marks LAYOUT_DIRTY each time
```

### Fractional scene geometry

Scene finalization preserves fractional logical layout origins, sizes, and content extents.
The native root viewport also preserves fractional points derived from physical extent and DPR;
responsive viewport hooks and `EventCtx::window_size` use that same size. Integer raster allocation
belongs to `CanvasSurface`, not to layout rounding.
Do not floor or round them when publishing scene bounds, child origins, or text origins:
right-anchored layout animations would otherwise hold one pixel short and jump at completion.
Rendering, hit testing, semantics and text selection share the same logical origin; rasterization
handles physical pixel coverage. Regression coverage samples both sides of an integer endpoint
and negative fractional coordinates.

Pixel fitting is an explicit paint exception, never a layout-finalization rule. All primitives
accept `Widget::pixel_snap(bool)` or `Widget::pixel_snap(&StateCell<bool>)`. UI animations keep
their fitting policy enabled throughout arrival, intermediate frames, reversal and completion.
Changing policy at completion moved otherwise stationary axes by up to half a physical pixel;
retaining one policy fixes that cause. Do not infer fitting from animation activity.
Data canvases and child text keep independent primitive control. Switching to a static value
detaches its state binding even when the value is unchanged. At 2× DPI fitted placement advances
in 0.5 logical-pixel steps; explicit exact-data primitives remain exact.

`WindowConfig::pixel_align` enables the default on built-in UI surfaces, Text and Svg
before root construction; the window-local build policy also reaches future dynamic descendants.
`BuildContext::set_pixel_align` changes the default for later builds only. Existing policies,
Icon's enabled default, CanvasView and CanvasLayersView are unaffected. Capture contexts copy the
window's default. Explicit primitive overrides remain local and authoritative.

SVG viewport placement follows that policy, but SVG document paths, fills, centerlines and stroke
widths retain their authored subpixel geometry through viewBox scaling, DPI and ancestor zoom.
Do not forward the viewport's PixelGrid into SvgOptions: a 24-unit, 2-unit-stroke plus at 16 logical
pixels must keep its 4/3-pixel stroke at 1x. Integer glyph fitting made it about 29% lighter than the
browser. This is a root policy fix, not a component-specific thicker stroke or a disabled viewport
alignment. Intentional glyph fitting remains available on native Icon and direct Tileink drawing.

`Rect::pixel_snap_grid(RectPixelSnapGrid::Layout)` fits a painted rectangle and its clip on the
layout-pixel grid before presentation transforms and target DPI. The native default remains
`Device`. Browser-style surfaces use the layout grid because fitting a 1px border directly at
150% rounds it to two device pixels and moves a half-pixel edge. Fit both absolute layout edges,
with half ties toward positive infinity, then apply the original motion transform. This keeps a
fractional presentation sample continuous and leaves input and layout geometry exact. The
ordinary `pixel_snap` toggle and inherited scope still gate both grids. Rectangle recording uses
one fitted plan for the scene transform, cached size and border geometry.

`BuildContext::provide_svg_descendant_layout_pixel_grid` uses that same logical grid for SVG
viewport placement. The nearest authored setting wins. The SVG's usual pixel-fitting gates
still apply. At 2× DPI the former device placement rounded a logical y=141.28 viewport to
physical y=283, while browser layout fitting places it at y=282. The change fits the viewport
origin before device scaling and transforms. Local source paths, stroke widths, viewBox,
cached SVG drawing, layout and input coordinates all keep their existing ownership.
Native SVG scenes use a 0.05 logical-pixel curve tolerance. The general 0.25px tolerance removed
stroke area when a curved outline was flattened at small viewport sizes. The tighter SVG bound
fixes the outline approximation at its source and keeps the original stroke width and caps.
SVG local caches depend on source/color, size and DPI; changing only origin fitting or ancestor
zoom reuses the document scene. GPU regression checks analytical SVG coverage alongside fitted
native Icon/surface edges across DPI, zoom, scroll, subtree gates and immediate/retained recording.
The curved-stroke regression checks integrated alpha across 10px, 16px and 32px viewports, three
DPI scales and rotated retained leaves. Rotation reuses the local curve approximation.

`Widget::pixel_snap_scope(bool_or_state)` is a separate inherited presentation permission.
Generated component render traversal and `RenderCtx::render_widget` combine gates with AND;
the gate never opts in exact-data descendants. Standard UI components keep this permission
enabled during animation; a settled/progress flag must not switch descendant fitting off and on.
Manual composites use `RenderCtx::with_pixel_snap_scope` around the complete child presentation
(including clips/opacity), which restores the caller's permission even on a recording error.
Portals start their independent window-layer traversal and do not inherit a logical ancestor's
movement gate. Scope changes request paint, not layout; retained geometry keys distinguish fitted
and exact scenes. Color fades and unrelated loading animations must not suspend pixel fitting.

### Resting pixel fitting under continuous presentation

A complete-view slide/scale uses
`RenderCtx::with_pixel_snap_reference_between(resting_basis, current_basis, |ctx| ctx.render_widget(view))`.
Manual adapters read `SceneCtx::presentation_transform()` before and after `transformed_child_ctx`,
retain those exact accepted bases, and reuse them during recording. Descendant layout origins stay
fixed; only their inherited current basis changes. Passing both frames avoids reconstructing a
half-pixel resting origin from a conjugated/inverted moving affine. In particular a translated,
scaled parent must retain an origin at 13.25 logical pixels at 2x DPI throughout a 0.997 scale.
Do not compensate for this cancellation error with an epsilon or another rounding rule.

`with_pixel_snap_reference(presentation, callback)` is the identity-resting-frame shorthand when
the current absolute mapping is already known. References include the transform origin and must
already be part of descendant world transforms. Nested scopes replace the inherited absolute
frames and restore them when recording returns, including errors; they do not multiply them.
Keep the reference and `pixel_snap_scope(true)` active through motion, interruption, reversal and
identity at completion. A reference never opts an exact-data primitive into fitting.

The native planner cancels that presentation from the inherited transform before combining layout
and content origins, fits the resulting resting geometry, then reapplies presentation. Cancelling
before composing the origin also preserves exact half-pixel ties. Fitting the moving origin caused
whole-pixel movement steps; disabling fitting to avoid them left resting text and glyphs blurry.
This is the root fix for both problems, with no settling toggle, clock, layout rounding or extra
scene traversal. Local hinted geometry, SDF extents and cache keys use the resting grid; presentation
translation/scale alone does not re-hint native icons or resize their local geometry on every frame.
SVG only fits its viewport origin and continues to preserve authored paths/strokes.

Text fits its resolved content origin using the same reference. Glyphs, underline and selection
paint share that origin; caret/editing queries, hit testing, semantic bounds, layout and line metrics
keep the original exact transforms. Independent window-layer portal traversal clears the reference and
restores it on return. Finite collapsed references skip fitting; nonfinite or noncollapsed references
without a representable inverse fail before invoking the recording callback. Rotated/nonuniform
resting geometry and opted-out primitives retain their exact coefficients.

Regression coverage includes native immediate/retained Text, SVG, Icon and Rect recordings compared
with the same fitted resting scene projected as one affine at 1x/1.25x/1.5x/2x, including rotation,
reversal, near-completion and identity. Planner tests also cover arbitrary transform origins,
negative coordinates, half-pixel ties, collapsed/invalid matrices and unchanged semantic geometry.

### Ancestor view transforms

`SceneCtx::transformed_child_ctx` applies an affine to a complete widget subtree without feeding
that affine back into Taffy. Each descendant keeps its untransformed layout origin and size, while
rendering, world bounds, semantics, hit testing, clips, and pointer geometry use the composed
ancestor affine. Use this for a view-level transform such as canvas zoom; ordinary parent
local transforms intentionally do not imply inherited child scaling.

A generated component opts a field into complete-view motion with `#[view_transform]`.
Its descendants inherit `ElementBase::child_view_transform()` through the same scene context;
the helper composes the local linear affine about the child origin, whose translation is already
inherited once. Manual composites use `transformed_child_ctx(origin, child_view_transform())`.
Nested views compose, siblings remain unchanged, and neither path changes authored layout sizes.
Popup surfaces use this explicitly: scaling only the background left option glyphs and hit bounds
at full size throughout entry/exit, so the visual subtree must move as one view.

The composition order is `interaction * ancestor * layout-translation * local`. Interaction
transforms therefore remain in screen space, so captured drag motion does not get multiplied by an
ancestor scale. Never derive a later Taffy origin from transformed world bounds; convert screen
deltas or target-local pointer offsets back to authored units at the application boundary.

### Dynamic host clipping

`DynSlot` and `DynChildren` remain overflow-visible unless `clip_children(true)` is set. The enabled
clip is the transformed rectangular bounds of the host's real Taffy root, not a synthetic layout
wrapper. Rendering, ordinary hit testing, and `semantic_clips_children` share that root geometry;
an inherited hit clip is checked before the host clip. A valid zero host extent exposes no ordinary
clipped descendants; negative/non-finite extents report errors instead of becoming an empty domain.
Finite collapsed transforms have no raster or pointer interior, while layout, keyboard focus and
semantic ownership remain intact. Rank loss propagates through inherited scene transforms before
composition, including rounded products that appear invertible. Non-finite transforms and
unrepresentable noncollapsed inverses report `InvalidTransform`; no determinant epsilon or positive
scale substitute is used. Portals and child-source drag previews remain in their
window-level/frontmost passes and therefore escape the logical-owner clip.

Custom primitives check `ElementBase::has_presentation_area(id)` before recording their own
draws and keep pending cache dirtiness when area is empty. `has_subtree_presentation_area` is
reserved for inherited view transforms; an ordinary local zero scale must not suppress an
overflow-visible child's independent transform. Text range, caret and inline geometry share
the same inherited-rank validity as primitive hits instead of re-inverting a rounded product.

#### `on_layout_update` trap

Per-frame order (simplified):

```
layout dirty → compute_layout → on_layout_update → render
```

`on_layout_update` / `on_layout_update_after_visible` run **after** Taffy recomputes layout and
**after** scene geometry is committed. A callback runs when this layout pass consumed the node's
dirty state or when its computed size changed because an ancestor/root extent changed; the latter
keeps responsive geometry synchronized during window resize. Dirty `display: none` subtrees that
Taffy did not visit are not reported until they participate in layout. If the callback writes to
state bound to `inset_*`, it marks the node `LAYOUT_DIRTY` again → the next stabilization attempt
recomputes layout and fires the hook again. A frame that still does not converge after 64 attempts
returns `FrameDidNotStabilize` instead of blocking a hidden window forever. The failed redraw is
consumed and continuous animation/drag/caret scheduling pauses until a new state invalidation or
resize arrives, preventing the same 64 attempts from repeating every refresh interval.

`on_layout_paint_update` is the narrower paint-only hook. It runs after Taffy has computed the new
size but before the single scene-finalization traversal. It may rebuild view boxes, draw lists, or
other paint geometry from `EventCtx::size`; it must not read the not-yet-committed global position,
change Taffy style or hierarchy, or change visibility/transform ownership. Violating that contract
invalidates the frame and requires stabilization. Use ordinary `on_layout_update` when committed
global geometry is required.

Binding timelines are independent of current element visibility. A running animation continues to
sample and completes while its owner is hidden; freezing it would keep refresh scheduling and
automation non-idle forever, and a later remount would expose stale intermediate state. Visibility
suppresses layout/render traversal, not wall-clock animation lifecycle.

The execution engine is the independent `gfx_motion` crate. New component animation uses
`BuildContext::motion(owner)` or `Motion<W>`; the retained Number/Brush entry points are typed
reactive bindings backed by the same `Playback`. They retain their checked endpoint/topology and
atomic paired-publication semantics. They no longer own a second repeat/pause/sampling engine.
Timeline internals are private; deterministic callers/tests seek content time instead of mutating
an `Instant`. [Motion](motion.md) documents scope identity, interruption and native property limits.

Callbacks that do not receive `EventCtx` may use a prebuilt `NumberMotion` or
`BrushMotion`. Both use the same manager-owned trigger state, coalesce commands until the
next animation update, and make queued work observable to redraw and automation scheduling. The
shared pending counter is allocated only when the first trigger is built, so applications without
triggered animations retain no heap allocation or trigger scan. This is the root runtime path for
generated Prototype animation actions; it avoids component-specific event API shims.

Retained selection indicators shared by `Tabs` and `SegmentedControl` animate sampled x/width
values, not layout properties or cached component bitmaps. A selection change retargets from the
current sample. A layout-size change reconciles the target to the newly measured item geometry and
must not restart the same target on every layout pass; first layout and hidden/absent targets settle
without motion. `Tabs` uses its actual sampled width, including a finite zero-area hidden endpoint.
`SegmentedControl` rebuilds its tiny rounded vector draw list from sampled geometry so
border widths and corner radii remain constant instead of being stretched by a transform.

`Filter` owns one shared shell around the measured inline choices and the final More segment; the
children do not paint competing outer backgrounds or borders. It reuses the `SegmentedControl`
indicator for its first `inline_limit` options and does not own another geometry animation. Rapid
inline changes therefore retarget x and width
from the current sample, while selecting an ActionMenu overflow row settles the inline projection
to `None` and hides the indicator. Its `FilterPalette` is a reactive composition of
`SegmentedControlPalette`, the overflow trigger's `ButtonPalette`, and `ActionMenuPalette`. Bind the
composite palette once instead of separately mutating child colors. Option availability and the
inline/overflow split belong to the model and must not be inferred from theme or current width.

Gallery owns one `PreviewTheme` state in its shell. Theme-aware component specimens consume that
shared state, while the Inspector is the only visible preview-theme selector. Do not place local
theme-toggle buttons or duplicate theme ownership inside individual Gallery showcase cards.

Number and Brush animation outputs keep one stable `VariableCell` / `Variable` for their complete
lifetime; sampling updates the value inside that shared handle rather than replacing the handle
each frame. Builder, trigger, `EventCtx`, and manager retarget paths all require a finite, strictly
ordered, complete `0..=1` track and publish a replacement only after full validation. Invalid
retargets leave the current track and timeline unchanged. Every accepted retarget resets the
timeline before playback, including direct manager APIs and combined Brush/number retargets; a
completed animation must restart and a running animation must not inherit its previous elapsed or
repeat state. Reactive number keyframes that later become non-finite and reactive Brush keyframes
that later become malformed cannot publish an invalid sampled value.
Number/Brush track sampling and manager updates return their actual errors. Both tracks sample
successfully before either output or callback is published; an invalid easing result or reactive
endpoint does not select an earlier value or unrelated endpoint. The renderer propagates these
errors before layout/recording. Cached f64 domains select a segment before local Motion easing;
overshoot is retained. Mixing stays f64 until the final checked native conversion. Unrepresentable
extrapolation and collapsed intermediate gradient geometry are explicit sample errors.
Timeline repeat/restart changes only the clock and direction: public outputs change only when
the next checked sample and matching callback are published. Resetting the value separately at
the end of a repeated frame made the output disagree with its callback; this fixes that root cause.
`MotionManager::get_mut` returns an exclusive `BindingEdit`. Its release synchronizes the
running count and owner index, including a replacement animation or changed `node_id`. Returning
a raw mutable reference let callers start work without scheduling it or leave animations indexed
under an old component. Counts now follow owned state transitions instead of saturating away the
desynchronization. This fixes mutable access at the ownership boundary.
Shared core range sampling applies Motion's ordered segment selection, so exact keyframe boundaries
and both timeline endpoints always resolve to one segment. Strict time ordering also guarantees
a positive local span; whole-track recovery and a zero-span substitute are unnecessary.

Brush tracks use `Variable<Brush>` because Brush is non-`Copy`; Color-only `VariableCell` tracks
must not be reintroduced. `Brush::interpolate` requires the same Brush variant, and Linear,
Radial, and Sweep gradients additionally require identical stop counts and offsets. Trigger
validation rejects malformed or incompatible tracks before
playback. Image
Brush tracks are compatible only when path, extend, and sampling match, and therefore retain one
stable renderer resource identity throughout animation. There is no cross-variant midpoint switch
because that is a discrete value change, not interpolation.
`Brush::interpolate` returns `Result<Brush, BrushInterpolationError>`; it checks topology once in
the sampling dispatch and rejects non-finite progress or malformed geometry. `transition_to` is
the explicit UI value-transition policy: valid incompatible values switch at the segment endpoint.
Reactive track topology changes and Toggle palette changes share that policy. Toggle uses one
`CheckedDerived<Brush>` for the transition, with no second paint state or observer bridge.
A failed palette cannot produce a successful frame; a corrected source clears its failure.
`Color::interpolate` has one alpha-aware contract: it interpolates premultiplied RGB and alpha,
then returns straight-alpha RGBA for storage and rendering. This explicit native paint/palette
operation also serves solid and gradient-stop paint interpolation. Motion animation uses the core
Motion color algorithm. A CSS adapter selects its specified color space through
`BrushTrack::with_interpolator`; changing time control does not redefine its color contract.
It returns `Result<Color, ColorInterpolationError>` and rejects non-finite progress. Finite
progress clips to the interval; exact endpoints preserve their authored RGBA, including hidden
RGB at zero alpha. Tiny positive alpha retains its hue using f64 weights instead of an epsilon
replacement. Component palette computations propagate errors through `CheckedDerived` rather
than clipping invalid input before sampling. Validate each input before combining progress with
`max`, which would otherwise discard a NaN operand.

`Color::rgba` remains a const constructor for authored palette values and rejects invalid normalized
alpha instead of relying on Rust's float-to-byte saturation. Runtime/user data uses
`Color::try_rgba`, whose `InvalidAlpha` error covers non-finite values and values outside `0..=1`.
The byte-based `Color` representation and valid palette alpha conversion remain unchanged.
Combined Brush/number retargeting still runs on one `Binding` timeline. Both supplied tracks must
have the same nonzero duration and the same easing function; mismatched timing is rejected before
either live track is changed.

**In `on_layout_update` callbacks (and any code that runs every layout pass):**

- **Do** use `x` / `y` for position changes.
- **Do not** update `inset_*`, `width`, `height`, or other taffy layout properties unless you intentionally need a relayout and have a guard to stop re-entry.

`on_pos_update` has the same constraint when you react to position changes by mutating layout-affecting properties on the same or ancestor nodes.

`on_viewport_resize_before_layout` runs once for a changed logical extent before
`Widget::before_compute_layout`. It is the responsive-structure boundary: choose compact/expanded
state there so Taffy computes only the correct tree for the new width. The hook receives the new
extent but the previous frame's committed geometry, and its redraw is consumed as input to the
current transaction.

`on_viewport_resize` is the post-layout hook for geometry constrained by the logical window extent.
It fires once per changed extent for every registered listener, including fixed anchors whose own
layout and global position did not change. Dropdowns use it to re-clamp an already-open panel at a
new window edge; do not use it to select responsive layout state or emulate it by forcing the anchor
dirty.

Dropdown panels and virtual-list rows use post-layout translation for this reason. Slider travel is
the responsive exception: Taffy resolves a progress percentage against the current containing width
in the same layout pass, and a transform subtracts the matching fraction of the thumb's own width.
It therefore follows parent resize without an `on_layout_update` geometry write or a second render
attempt.
Slider binds both percentage position and transform to one checked accepted value, and updates
its finite nonnegative thumb-size input at style/layout boundaries. Nonfinite source values reject
the frame instead of moving the thumb to zero; model replacement and actual node removal retire
old source work. Pointer conversion widens finite f32 coordinates before subtraction so a valid
far-edge press cannot overflow and become a substitute value.
ColorPicker's saturation/value cursor uses the same percentage-anchor exception with a fixed
half-cursor margin. A picker can first mount inside a hidden popover with zero measured geometry;
pixel coordinates derived from that mount must not leave a later programmatic color update at the
panel origin.

---

## Overlays

Use overlays for UI that must float above sibling content locally (for example a badge or slider
thumb) without participating in flex layout. Use a portal, described below, when content must
escape ancestor clipping or cover unrelated branches.

### Marking and z-order

Tag the child field with `#[overlay]` (default `z_index = 0`) or `#[overlay(N)]` for explicit stacking among **sibling overlays** in the same parent. Higher `z_index` renders on top.

```rust
#[component(
    hierarchy: root {
        card { /* normal content */ }
        modal
        tooltip
    }
)]
pub struct MyPage {
    #[child]
    root: Rect,
    // ...
    #[child]
    #[overlay]
    modal: Modal<Panel>,
    #[child]
    #[overlay(1)]
    tooltip: Tooltip<Text>,
}
```

`#[overlay]` makes the widget render **after** normal children of the same parent, so it is not covered by siblings. Choose the parent in `hierarchy` deliberately:

- **Local overlay** (badge on a button): child of the anchor widget; give the anchor `position(relative())` so absolute insets are relative to it.

Use `DynChildren::foreground_scope(true)` for a composed surface that needs
foreground descendants from several ordinary child branches.
`Widget::scoped_foreground(true)` promotes the widget's own subtree inside
that scope. A lifted subtree records once with its original geometry, pixel
reference and resources. Retained recording moves only the recorded child
order, while immediate rendering appends the recorded fragment to the scope.
The scope's original ancestor layers still apply. Intervening native visual
layers and nested foreground scopes keep their local ordering.
Promotion applies to descendants within each scope. Its owner's paint stays at
the base of the scope when a component and its drawing surface share an element
ID. Recollecting the owner in its own scope could queue an opaque surface after
its children and cover their paint and pointer targets.

Pointer lookup probes the successfully recorded foreground targets first and
retains their full native event paths. Use `Widget::hit_presented` when a
manual composite implements its own child traversal. Native layout,
accessibility order and Tab order continue to use the authored children.

Library widgets can register their marked elements with
`BuildContext::register_foreground_owner` to participate in window scopes.
The ordinary window, each generated Portal surface, and participating
native hard clips and effects record distinct foreground queues. Logical
widget ownership and layout parenting still govern events and geometry.
The window reuses the scopes' ancestry plan until the layout topology or
registered owners change. Pointer dispatch and the inspector consume the
foreground queues from the last successfully presented frame. A retry or
independent screenshot cannot replace those input queues.

If unrelated branches must not cover the surface, it is not a local overlay; use `#[portal]`
instead of restructuring ownership around a distant common ancestor.

### Portals: window-level painting with static ownership

Dropdown panels, tooltips, action menus, and modals should remain fields of the component that owns
their state and anchor. Mark that concrete child with `#[portal]`; do not move it to the page root
and do not dynamically inject it through an event context.

```rust
#[component(
    hierarchy: root {
        dropdown
    }
)]
pub struct DropdownExample {
    #[child]
    root: Rect,
    #[child]
    dropdown: Dropdown<DropdownButton, DropdownRow>,
}
```

`Dropdown<Trigger, Row>` and `DynDropdown<Trigger, Row>` are manual composite widgets that already
own a direct portal panel. Their outer owner declares only a normal `#[child]`; adding `#[portal]`
would incorrectly move the trigger out of the normal pass. The generic trigger stays directly
available as `dropdown.trigger` for styling, model setup, and trigger-specific event setup.

Both variants host their list content in `ScrollArea`. Static Dropdown uses a retained row-content
widget; DynDropdown uses `VirtualList`. Dropdown owns popup measurement and animation only, while
ScrollArea exclusively owns clipping, content offset, wheel/semantic routing, track, thumb, and
optional endpoint controls. The first visible pass keeps the viewport intrinsic so natural content
height can be measured; later passes bind the final inner height after panel border and padding are
subtracted from the capped natural height. A measured empty list commits a zero length, distinct
from the initial intrinsic state. Both variants own one accepted measurement snapshot. Full panel
height and final scroll viewport derive from that snapshot independently of the checked `0..1`
paint track. Only scale and group opacity depend on animation progress; fitting remains enabled.
resolved placement determines the fixed scale origin. Measurement and anchor positioning are prepared
before dimensions and coordinates commit together. Only a successfully positioned snapshot enters
the layout-notification cache. Invalid measurements and non-finite/negative `max_height` return
errors without replacing accepted geometry. Finite content/chrome sums use f64 and apply the cap
before checking the f32 layout result, so bounded large content remains valid.
Panel and content layout notifications share that cache and positioning callback: a changed height
cap can resize the panel without changing its retained content's measured extent.

Use `Popover<Trigger, Content>` for a general trigger-owned transient surface. A neutral component
root owns `trigger` and the portal `panel` as siblings; never make the panel a child of a generic
trigger, because installing that outer hierarchy would replace a composite trigger's own children.
The panel owns `content`, so applications can style both without moving either into a window
registry. The neutral root contains layout overflow with Taffy `Overflow::Clip` on both
axes: an absolute portal must not enlarge ancestor scroll ranges. This does not add a paint clip;
portal painting and hit testing retain the full resolved window-space bounds, including panels
reparented under an editable trigger. This fixes spurious scrollbars on popover activation. `PopoverStyleArgs` selects one of the four anchor edges plus start/center/end alignment.
Positioning prefers that edge, flips to the opposite edge when it has more usable main-axis space,
and shifts/clamps both axes to `PopoverPadding`. Portal translation is based on the panel's actual
untransformed scene origin, derived from its neutral owner root plus its direct Taffy location.
`Popover::resolved_placement()` exposes the post-collision edge as reactive state. Directional
content such as a Callout tail must bind to this resolved value rather than the preferred style;
otherwise a flipped panel still points away from its anchor. Style setup seeds the state with the
preferred placement, and every structural, point, or external-anchor positioning pass commits the
edge selected by the resolver. `resolved_origin()` publishes the corresponding window-space panel origin after the portal transform commits. Content motion must use this target rather than a stale scene-hook position when retargeting between anchors.
It must not read the panel's painted `global_pos`, because that position already includes the prior
portal transform and feeds stale translation back into resize placement. That neutral origin keeps
its fractional logical coordinates; rounding it before deriving the affine introduces DPI- and
percentage-layout drift. Dropdown and DynDropdown
use the same collision algorithm, so an edge-constrained list automatically flips instead of
merely shrinking the trigger gap or overlapping its anchor. A shared popover opened with
`PopoverController::open_at_element` must resolve that live element again after viewport layout;
retaining only its original window coordinate makes a right-anchored Inspector control detach and
flash at a stale clamp position during resize. If the external anchor disappears, the popover
closes instead of falling back to the window origin.

Dropdown positioning hooks and keyboard ContextMenu invocation run against committed scene
geometry. Missing trigger geometry is an error, including point-anchored menus whose portal affine
still needs its real base origin. Never substitute `(0, 0)` or round that base before subtraction;
these changes fix detached-anchor positioning and fractional-DPI drift at their source.

`PopoverTriggerMode::Manual` turns the structural trigger into a positioning-only anchor. Manual
mode must not install activation, expanded semantics, or a second logical control; the owning
component drives `PopoverController` directly. Use it for manual Popovers, not tooltips:
`TooltipController` accepts a live element or window-coordinate point and delegates to the same
position resolver without creating a fake trigger element.

Sparkline theme colors are one reactive `DerivedCell<SparklinePalette>`. Palette changes rebuild
the cached line/fill draw list and current marker overlay without changing the validated source
series or active raw index. The application must keep formatting and localized tooltip content
outside the palette and outside the component's geometry cache.
Sparkline observes its computed root size through `on_layout_paint_update`. A changed positive
extent updates plot geometry and both reactive Icon view boxes before scene finalization without
writing Taffy width or height. Genuine zero transient measurements retain the last valid extent;
negative or non-finite measurements report an error instead of being treated as unavailable.
The ordinary post-layout hook only reanchors an already-open Tooltip from committed global
geometry. This keeps responsive paint, pointer projection, marker geometry, and the Tooltip anchor
in one coordinate system without a second scene-finalization pass.

Popover, Dropdown and Tooltip collision placement rejects invalid anchors, sizes, gaps and
padding. Valid oversized or zero boxes retain the explicit leading-edge clipping policy. Edge,
alignment and available-space calculations widen to f64 before arithmetic; an overflowing f32
intermediate must not move a finite panel to the leading corner. Untransformed portal origins
and affine deltas remain f64, including bases outside the f32 window-coordinate range.

`PopoverController::open_at` and `setup_popover_styles` return `Result` and reject invalid data
before changing the accepted anchor/style. `TooltipController::reanchor_at` returns
`Result<bool>`: false means closed, while invalid input or cached geometry is an error. Tooltip
prepares collision placement, tail, padding and affine before publishing one batch; a failed
reanchor preserves the complete accepted placement. Observer-triggered failures belong to that
Tooltip operation, recover on an accepted update, and retire on close or replacement. They must
not remain attached to the chart or other caller after the tooltip closes. Hidden tails do not
compute or validate an unused target offset.
Popover also commits resolved edge, origin and affine in one notification batch; an observer of
the public resolved-placement state must not see an origin from the previous placement.
`BuildContext::on_unmount` registers one owned cleanup on a live element. Callbacks consume their
resources once, also during construction rollback, and the existing failure-total teardown drains
all registrations after an error or panic. Tooltip uses this boundary to close retained controllers
and retire observer failures when its element is removed; controller Rc lifetime is not widget
membership. Late observer updates cannot reopen a removed tooltip.

`ActionMenu<Trigger, Item>`, `ContextMenu<Target, Item>`, `Select<Row>`, and `ComboBox<Row>` wrap the
same concrete Dropdown shell. Their panels therefore keep static portal ownership and the shared
collision/dismiss behavior. ContextMenu replaces trigger geometry with its last window-coordinate
invocation point while open; it does not create a detached native menu or dynamic widget tree.
ComboBox filtering
changes row visibility while the panel is open; the Dropdown shell must remeasure the list on layout
updates, preserve the current transition progress, and recompute both the clipped panel height and
anchor. Do not cache the height from the initial open frame. A hidden panel retains its last
measurable geometry; collapsing it before the next visible layout makes the first option use
zero-height parent geometry and can move it above the panel padding. The panel's outer height is
the list height plus vertical padding and border, clamped by `max_height`; omitting that chrome
clips the bottom inset and makes the last row appear attached to the panel edge.

The standard `ActionMenuRow` receives a clone of its menu's internal reactive
`DerivedCell<ActionMenuPalette>`. This is intentional: changing a palette bound through
`ActionMenu::bind_palette` must update the already-materialized surface, labels, indicators,
separator lines, and hover/press endpoints without rebuilding rows. Custom row types may ignore the
standard palette and provide their own theme contract.

The standard `ComboBoxRow` follows the same contract with `DerivedCell<ComboBoxPalette>`. A palette
change must update the input background, border, text, placeholder, caret, selection, popup,
option text, selected check, and the endpoints of an animation already in progress. Disabled input
visuals take priority over focus, and disabled option visuals take priority over hover, highlight,
and press. Transparent option feedback relies on the global premultiplied-alpha color
interpolation contract so a fade from transparent does not temporarily darken the palette hue.
Pointer hover owns the gradual option transition only when the row was not already highlighted at
pointer entry. Returning from an overlay scrollbar to the same active-descendant row must keep the
highlighted endpoint visible while its reset hover animation catches up; exposing that reset
progress causes a one-frame flash.

The standard `SelectRow` reuses that listbox-option row implementation through a palette derived
from `SelectPalette`. The Select palette remains the public theme contract: applications must not
construct a ComboBox palette merely to style Select options. A reactive Select palette change must
update its trigger, chevron, surface, and already-materialized rows without rebuilding descriptors.
Standard option rows must retain the complete `DerivedCell` owners supplied by their descriptors.
Binding only to an intermediate derived value's `as_state()` preserves its current value but not
the upstream watch handles; dropping the descriptor would then freeze selection and highlight
visuals at their initial state.
Dropdown scrollbar visibility composes that reactive palette color with a separate `0..1` paint
progress. The composition multiplies only the thumb color's existing alpha and preserves RGB; it
must not use `Rect::opacity`, because a single solid thumb does not justify an opacity layer.

An always-visible `ListBox<Row>` uses a separate clipped viewport rather than a portal. Its rows are
non-shrinking flex children: overflow defines the scrollbar range instead of compressing all rows
into the viewport. Compute that range from the list container's intrinsic content size, then apply
the scrollbar offset only as the post-layout child origin. Keyboard scroll-to-highlight uses the
same local-row-coordinate rule as Dropdown portals. PageUp/PageDown accumulate the laid-out row
heights around the current active option; custom rows are not required to share one fixed height.

The default `ListBoxRow` receives the owning ListBox's internal reactive `ListBoxPalette`. Palette
changes update the existing surface, focused border, scrollbar thumb, row labels, selection
indicators, and hover/press endpoints without rebuilding options. The row is a thin theme adapter
over the shared ComboBox option presentation; it does not duplicate option animation logic.

ListBox selection and theme subscriptions belong to the node rather than native event setup.
Event teardown preserves those visual producers; node removal or destruction retires them even
when setup_events was omitted. Static row presentation is retired with its row's unmount boundary,
so a retained selected/highlighted output cannot keep a removed option following the collection.

`VirtualListBox` uses the same palette and row visual, but binds each pooled row to
`VirtualListRowBinding` instead of a construction-time vector index. Rebinding changes highlight,
selection, content, and availability in one layout transaction. A failed application binder
restores the previous logical binding so the next frame retries it; retaining a new index with old
row content is forbidden. Every optional presentation property must write both endpoints during a
rebind: for example, a secondary label hidden by one item must explicitly become visible when the
next item supplies secondary text. This is required pooled-row state replacement, not a redraw
workaround.

Virtual-list height policy has three explicit semantics:

- `item_height` is the fixed O(1) fast path and writes a definite Taffy row height.
- `item_height_by` computes every logical height from the model before layout and also writes a
  definite row height.
- `measured_item_height` leaves pooled rows at intrinsic `height: auto`; the estimate positions
  unmeasured rows while post-layout Taffy results correct the dynamic extent index.

Measured corrections are post-layout invalidations intentionally consumed by the renderer's
bounded same-frame stabilization loop. Batch corrections once, restore the first visible logical
row and intra-row offset, mark pooled positions dirty, and retry before recording. Never present the
estimated pass and repair it in a later frame. Repeated equal measurements use a subpixel tolerance
and must settle, while a constraint-width change resets the measurement epoch before accepting
new-width heights. The estimate should approximate normal content: it determines initial pool size
and far-scroll accuracy but never changes the number of logical data items retained by the model.

`VirtualList::bind_item_width` is the reactive horizontal-content contract when every pooled row
has the full content width. Width changes mark pooled row layout dirty once and update the
horizontal scrollbar's content extent; they do not recreate rows.
Viewport width, fixed uniform width, bound uniform width and bound content-only width are exclusive
policies. Authored and initial bound widths must be finite and nonnegative before replacing the
accepted policy; later invalid samples fail frame preparation. Explicit zero remains zero.
Before viewport publication, viewport-sized content uses percentage layout and materializes no
rows. Published zero width or height deactivates the pool rather than reusing an earlier size.

`VirtualList::bind_content_width` is the two-dimensional composition contract: it changes only the
horizontal scroll extent, keeps pooled rows viewport-wide, and leaves horizontal child placement to
each row. `DataGrid` uses this mode so a shared prefix-width `ColumnWindow` can place only frozen,
visible, and buffered columns. One reactive transform positions each materialized cell. Header
content uses one scrolling-pane clip; opaque body rows instead cover the frozen pane between the
scrolling and frozen paint passes to avoid a layer and draw-batch boundary per visible row. A
transparent grid surface must retain the real body-row clip fallback. Do not
translate the whole row by the scrollbar offset or add a clip layer per cell.

DataGrid forwards its fixed, precomputed, and measured row policies to this same VirtualList. Its
custom measured callback reads wrapped cell content because absolutely positioned cells cannot
intrinsically size the row root. The corrected extent remains the row root's definite height so all
shorter cells fill the row; leaving that root at `auto` exposes only the row divider. Column-window
and column-width changes invalidate the measured epoch, while fixed and precomputed modes perform
no measurement work.

For frozen columns, horizontal scrollbar metrics exclude the frozen extent from both the content
and viewport while the painted rail remains full width. This preserves the correct thumb ratio and
page distance. If frozen content consumes the viewport, horizontal scrolling is disabled rather
than accepting offsets that cannot reveal content. The same frozen extent is reactive so resizing a
frozen column updates these metrics in the same layout transaction.

Virtual-list layout consumes the current item/layout dirty flags at the beginning of a pass. A row
binder may synchronously update its source or a bound width; that new invalidation belongs to the
next pass and must not be cleared at the end of the current one. If binding or row layout fails,
restore the invalidations consumed by the failed pass so retry semantics remain intact.
Record the resolved width sampled before row binding and compare it with the latest width during
scene finalization. A binder's synchronous width update must trigger a same-frame retry even when
the viewport did not change. Keeping a dirty flag without requesting that retry can present stale
row widths and scroll extents until another unrelated frame. This fixes the root cause.

`DataGridPalette` owns the surface, focused border, header feedback, row feedback, text, grid line,
sort indicator, active-cell/editor border, and scrollbar colors. Theme changes must update already-mounted
header cells and pooled body cells through retained `DerivedCell` owners; reconstructing columns or
rows for a theme switch is not allowed. Applications call `DataGrid::bind_palette` with their
reactive theme token after normal setup; the grid keeps that binding across sorting, scrolling, and
pool recycling.

DataGrid's node cleanup also owns the editor palette watch and the grid's source/scroll
installation. Ordinary event teardown does not retire these live bindings. Actual removal does,
even if an application retains the widget or an event callback retains a controller. Initial
selection synchronization subscribes before publishing its normalized value so a synchronous
application replacement is projected too; callbacks release source/order borrows before notifying
selection observers. Separate reporters retain horizontal-clamp and cell-reveal failures until
their own recovery or installation retirement.

`DockWorkspacePalette` follows the same retained-theme contract. Applications call
`DockWorkspace::bind_palette` after normal setup; palette changes keep the serialized dock tree and
application-owned panel instances mounted, then repaint pooled pane surfaces, pane titles, dividers,
drag chrome, and drop previews during the next retained rebuild.

The outer DataGrid border owns body-focus feedback because the inner VirtualListBox border is zero.
Both scrollbar axes use the same geometry, visibility policy, and reactive thumb color. A total
column-width change clamps the shared horizontal controller in the same state transaction, before
header layout can observe a stale offset. Header and body strips consume the same immutable column
window snapshot in a frame; unchanged snapshots must not rescan or rebind every row pool. Disabled
row foreground is resolved from the row's live
pooled availability state, not cached during its first mount.

Scrollbar thumb, rail, and endpoint visuals are manually positioned from measured owner geometry.
The scrollbar root, rail paging target, and thumb target retain a stable `hit_thickness`; only the
painted rail/thumb thickness may animate. Independent rail and thumb targets keep paging, dragging,
and endpoint activation mutually exclusive. A vertical bar keeps its right edge fixed and grows
left, while a horizontal bar keeps its bottom edge fixed and grows upward. Hovering the scrollbar
or dragging its thumb may request the expanded endpoint. Merely hovering the viewport or
wheel-scrolling must not expand it. The sampled paint width is consumed by post-layout scene
placement and never authored into Taffy, so the transition cannot shift content or its own pointer
target.
A nonfinite native wheel delta is an event error even on an axis without overflow. Validated
controller offsets need no second finite-value filter in the chrome activity predicate.
An owner can set a local rail origin independently from rail and viewport extents. This
positions the painted chrome, thumb and interaction targets together without changing the
controller's physical offset or adding a second Taffy layout. A left-side gutter can anchor a
vertical bar to its own strip and move the horizontal rail past that strip.

Changing overflow activity after Taffy must update their inherited scene visibility directly rather
than authoring `visible()`/`display` and dirtying layout after it has completed. Their next
`before_compute_layout` explicitly synchronizes Taffy participation while preserving each child's
authored display. Inherited visibility can hide an internal visual but must never reveal a
self-hidden child. This participation check reads only the current display and effective visibility;
it materializes a full Taffy style only when participation actually changes. Primitive preparation
still publishes dirty authored properties before this check. This removes redundant Style cloning
and conversion on repeated layout visits, including retained hidden scrollbars.

`ScrollArea` owns ordinary content overflow as one layout transaction. In gutter mode it derives
active axes from Taffy's measured content and effective viewport, binds `Overflow::Scroll` only for
those axes, and lets layout stabilization resolve cross-axis dependencies. Its post-layout content
translation never feeds an inset back into Taffy. Overlay mode keeps both overflow bindings hidden
and positions bars over the full inner viewport. Horizontal and vertical gutter rails exclude the
opposite gutter so the bottom-right corner is never double-painted or interactive. Scroll range,
page step, and thumb ratio use the content box after gutter reservation; painted rails use the
padding box inside the border. Padding therefore changes rail placement but never changes scroll
math. These extents must remain separate when a composite synchronizes its bars after layout.

VirtualList's edge-auto-scroll viewport proxy and drag-preview companion clip have zero Taffy
footprints. Their scene rectangles follow the current owning viewport through `update_scene_rect`,
which shares primitive scene synchronization for transforms, interaction, semantics, and dirty
flags. Never author a previous viewport size into these content children: absolute children still
contribute to scrollable overflow, producing false scrollbars during window shrink even when all
rows fit. Only row geometry and the explicit content extent define the virtual list's scroll range.

`DataGridStyle` rejects non-finite or negative geometry, zero extents and font sizes, overflowing
frame arithmetic, and a non-positive derived body viewport before layout. Column validation also
rejects an overflowing aggregate width, or an aggregate whose next positive width cannot advance
at `f32` precision, even when every individual width is finite. Derived header indicator sizes must
remain positive for every accepted font size rather than be repaired by downstream clamps.

`TextOverflow::Clip` is a paint-only text policy. It clips one text draw to the `Text` layout box by
restricting that draw's physical pixel bounds; it must not create a retained clip layer or alter
measurement and wrapping. Tileink fine composition must enforce the exact pixel boundary rather
than treating the coarse 16px tile range as the clip. `TextWrap::None` still receives the bounded
layout width so left, center, and right alignment remain relative to the text box, while Cosmic Text
keeps the content on one line. Use an ancestor `Clippable` when multiple descendants or
non-rectangular content must share a clip; draw-local text overflow is deliberately not a
replacement for container clipping.
The same policy clips Text-owned selection rectangles to that box; `Visible` text lets both glyphs
and their selection highlight overflow together.

By default, the panel remains a normal Taffy child of its trigger: build, layout, anchor calculations,
visibility, semantics, event bubbling, and drop all use that one ownership tree. The normal painter/hit-test
pass skips it, and the window portal pass paints it after all ordinary content and hit-tests it
first without ancestor clips. `#[portal(N)]` orders portals owned by the same logical node; higher
values paint later and hit first. A portal nested inside another portal is above its owner.

Portals do not make an element absolute automatically. Transient surfaces must still use
`position(absolute())` and the same post-layout `x` / `y` anchor rules below. Use `#[overlay]` for a
local attached decoration that should keep ancestor clip/opacity behavior; use `#[portal]` for a
window-front transient surface. Because the logical Taffy parent is deliberately unchanged, a
full-window modal's containing component must cover the viewport (or provide explicit viewport
dimensions); Portal changes painting and hit testing, not percentage layout resolution.

Portal transforms also remain relative to the portal element's own untransformed Taffy origin,
which may differ from the static parent's origin because of borders, padding, or insets. When a
position originates in logical window coordinates, convert it through the event context instead of
writing it directly as a local transform. `TooltipController::show_at(event_ctx, x, y)` performs
that conversion; it resolves the origin in post-layout visibility and position hooks, then
invalidates the frame before recording when correction is needed. A hidden tooltip retains its
local affine while its cached global geometry can fall back to the untransformed layout origin.
After a successful resolution it also retains the committed panel extent and window extent.
Reactive point owners may use `reanchor_at` with that snapshot between events; they must not
synthesize an `EventCtx` or reuse a stale transform.
Repeated display therefore reapplies the last committed origin; the visibility hook must not
derive a new origin by subtracting that retained affine from hidden geometry. This covers first and
repeated display plus movement of the static owner. Hiding synchronously ends the current tooltip
position transaction while retaining the last committed layout origin; it must not rely on a later
`VisibleChanged(false)` hook because a rapid hide/show can coalesce before any hidden frame is
prepared. `show_local(x, y)` is the explicit API when coordinates are already relative to that
Taffy origin. Window-clamped panels must likewise subtract their own untransformed origin rather
than only the trigger or parent origin.

Tooltip placement prefers its configured side, flips when the opposite side has more usable
main-axis space, then clamps both axes to the viewport padding. The tail stays attached to the
actual anchor after that clamp, with its center offset constrained away from Callout corners.
Content padding reserves tail length only on the active side. A hidden tail reserves nothing.
Changing a visible point anchor recomputes placement without restarting delay or transition
progress; ownership and layout stay static through the whole interaction.
Repeated `show_at` and `show_for` calls on an open tooltip must use its last committed placement
geometry, including repeated hover, focus and activation for the same element. They must not recover
a new layout origin from the event's frame snapshot: that snapshot can lag a synchronous transform
update, and mixing the two generations feeds the old translation into every new anchor and causes
cumulative drift. Element anchors use the event's current anchor origin/size with the committed
portal origin; post-layout updates refresh that cache after owner movement or resizing. Before the
first portal layout, repeated requests retain the latest anchor for layout without resolving from
hidden geometry. This fixes click-induced movement at the shared component source.

Do not compare a translated portal container's stored `global_pos` with a descendant's inherited
global position: those values can be on opposite sides of the portal affine. Scroll-to-item logic
for direct list children must use their local Taffy positions plus the logical scroll offset.
Popup scale/fade keeps the final inner viewport height constant throughout motion; visibility
checks use that layout viewport, never the scaled screen bounds.

### Layout: absolute, out of flow

Framework styles explicitly default to `Position::Relative`. Each widget is a local containing
block, so authored insets remain active and absolute descendants resolve percentages against
their widget owner. Taffy 0.15 defaults to static positioning; inheriting that default would
change existing layout semantics. Container alignment values use the direct Taffy `NORMAL`
value rather than an optional sentinel. Self alignment retains `None` for `auto` and has an
independent `normal` option in Devtools.

Overlays must use **absolute positioning** so they do not affect sibling layout in taffy. Normal flex children reserve space; overlays do not.

```rust
use gfx_ui::prelude::{absolute, relative, px, pct};

// Full-screen scrim + centered panel (Modal)
self.bg
    .position(absolute())
    .inset(px(0.0))
    .width(pct(100.0))
    .height(pct(100.0));

// Badge anchored to top-right of parent
self.notify_wrap.position(relative());
self.badge.bg
    .position(absolute())
    .inset_top(px(-6.0))
    .inset_right(px(-6.0));

// Dropdown / tooltip positioned at runtime — use x/y, not inset
self.panel
    .position(absolute())
    .inset_left(px(0.0))   // static anchor only
    .inset_top(px(0.0))
    .x(&self.panel_x)      // dynamic translate
    .y(&self.panel_y);
```

Use `inset_*` only for fixed offsets set once in `setup_styles`. For values that change every frame or inside `on_layout_update` / `on_pos_update`, bind `x` / `y` instead.

**Do not** place an overlay in the flex flow without `position(absolute())` — it will consume layout space and can push siblings incorrectly.

`Modal` is stateful rather than a passive portal surface. Use its `controller()` from `'static` callbacks,
call `setup_events(ctx, ModalEvents::default().initial_focus(...))`, and let the component own
visibility, Escape/backdrop dismissal, focus trapping, and restoration. Do not separately bind
`modal.bg.visible` to another state; two visibility owners can desynchronize the Scene focus scope
from the rendered overlay.

`ModalStyle::blurred` retains the standard two-times downsampled backdrop pass. Use
`ModalStyle::blurred_with_sampling` when an application deliberately chooses a different
`BlurSampling`; the sampling policy remains explicit component configuration rather than a
renderer-global quality switch.

Tooltip hover dwell applies only when fully hidden. Reversing a partially visible hide into a reveal
starts immediately from the current opacity and fractional translation; it must not replay the dwell delay.

Tooltip reveal/hide moves six logical pixels along the resolved placement axis while fading.
This keeps translation perceptible with working opacity; the former two-pixel travel was mostly
hidden during the low-opacity portion. The default transition remains 120ms and placement stays
anchored at its final geometry. This is a visibility adjustment, not a frame-pacing fix.

`ModalEvents::transition(MotionPolicy::Animated(duration))` fades the scrim/content and slides
the full-size content host by 20 logical pixels. The default and zero duration are instant. Modal
retains presented visibility and its focus scope until the exit sample reaches zero. Reversals
retarget from the current sample and a stale zero sample cannot hide a logically reopened modal.
`ModalController::open_state()` exposes the logical state for coordinated application entrance
motion; it is distinct from presented visibility during exit. The internal content host preserves
viewport-relative percentage sizing. Applications still must not override backdrop visibility.


Measured virtual lists apply intrinsic row corrections only in an effectively visible layout.
A hidden ancestor's zero Taffy size is not a valid row height: measuring it caused configuration
dialogs to fail on dismissal/reopen. While hidden, retain measured corrections or source-reset
estimates; the next visible pass remeasures rows before presentation.

### Reactive text weight

`Text::weight` accepts the same owned or borrowed reactive cell inputs as font size. A weight
change dirties text shaping and layout, so mounted glyphs and measured bounds agree without
recreating the element. Rebinding removes the prior source. This replaces the former value-only
attribute and is the root fix for application-level semantic weight settings.

## External native component libraries

StyleExt::layout_direction binds the existing Taffy direction on one layout node. It controls
inline positioning and the reserved vertical gutter, while text bidi and descendant directions
use their own native bindings. Dynamic direction changes invalidate layout on that same node.

StyleExt::align_self exposes the native Taffy per-item cross-axis override. It must preserve
parent and sibling alignment while tracking reactive replacement sources. This is required for
native CSS-equivalent items such as a vertical separator in a centered horizontal toolbar.
A surface can supply `BuildContext::provide_svg_descendant_style` on its actual native owner.
The direct SVG width and height project into Taffy while the widget's authored style and state
subscriptions remain live. A direct pointer default participates only when the SVG leaves its
policy at `Inherit`. The optional currentColor scope includes nested SVGs and uses the nearest
native text-color declaration. Explicit SVG colors and always-inherit mode still take precedence.
Owner cleanup and reparenting retire the old projection. Moving an SVG out of color scope
releases the old color subscriptions and restores its black default. Stable layout reuses the
scope match. Updating just color does not write Taffy style. This fixes the need for callers to
mutate each supplied child or wrap it in a library-owned SVG adapter.

`LayoutTree::is_svg` reads native SVG identity through actual root aliases. Visibility and
asset availability are separate. Registration is part of leaf construction, and ordinary
removal and candidate rollback retire the same identity record. Component selectors can
inspect their authored children without a duplicate icon registration or a paint probe.

`provide_svg_child_placement` supplies direct-child fallback dimensions, a default grid
row span and a physical painted offset. Explicit SVG sizing and row declarations keep
their original bindings. The offset composes in parent coordinates with the authored
transform and participates in native bounds, hit testing and paint. It never contributes
to Taffy measurements. A stable match uses the existing SVG scope revisions. These
defaults let structural grid components style arbitrary SVG children at their real root.

`provide_svg_descendant_size(owner, Option<[width, height]>)` supplies fallback dimensions to
all SVG descendants, including aliased and nested roots. The nearest provider wins. Authored
per-axis dimensions (including zero and reactive sources), direct-child placement and forced size
retain priority. Clearing a provider or reparenting restores the applicable outer defaults; invalid
sizes reject replacement atomically. The shared SVG scope caches ancestry by tree/registry revision,
so stable frames add no tree walk. This fixes missing descendant styling without mutating caller
widgets or introducing a component-specific wrapper.

`provide_svg_descendant_defaults(owner, SvgDescendantDefaults)` additionally supplies optional
fallback flex-shrink and pointer policies throughout a native SVG subtree. Each nonempty field
resolves from its nearest provider; a provider with only one field does not mask outer fields.
All sizes and shrink factors must be finite and nonnegative, and invalid replacement is atomic.
Explicit SVG dimensions, explicit `flex_shrink` (even 1.0), explicit pointer policies, and direct-child
rules retain precedence. The flex declaration marker belongs to the shared native Style and is set
by StyleExt, so generated component-root aliases and concrete SVGs take the identical path. A
failed-first alias regression protects this boundary; no SVG-only setter override is retained. `Svg::inherit_flex_shrink` withdraws that SVG's explicit declaration and
unsubscribes its old source without writing into the caller's state. The existing descendant-size
API updates only the size field. Owner removal/reparenting restore native or outer defaults.
This fixes missing descendant selector semantics at the SVG leaf, without mutating authored
children or retaining per-component SVG wrappers. The existing ancestry revision cache is shared;
equal provider updates do not invalidate layout, hit testing or paint.

The renderer Git dependency on Tileink is pinned so an external native library can resolve it
without a specific sibling checkout. Local source work must use an explicit Cargo patch.

`Text::underline` binds an optional validated `TextUnderline`. Its offset is measured from each
shaped baseline and its span follows glyph advances, including RTL and wrapped lines. Underlines
use the current text brush, respect TextOverflow clipping and remain in the same retained scene.
Toggling decoration marks paint dirty only: it never changes measurement, reshapes text, or adds
line space. This supplies native link decoration without drawing a guessed line under a widget box.

`BuildContext::provide_text_underline` adds a separate, owner-scoped line decoration to in-flow
Text. Unlike text color inheritance, every origin keeps its own paint and can contribute a line
alongside a descendant's local underline. Setting a leaf's local underline to None removes only
that leaf's declaration. Absolute positioning and `set_text_decoration_boundary` stop outer
lines at the boundary. Declarations on the boundary still apply inside it. The explicit boundary
represents atomic inline content in native layout.

A scoped underline uses the same shaped baselines, clipping and clamp marker as a local one.
Updates invalidate decoration paint without changing Taffy measurements or the text source.
Identical local and scoped strokes are painted once so fractional coverage stays stable.
Text retains only its current sources. Scope changes, reparenting and changes to normal flow
update those subscriptions. Candidate rollback restores the normal-flow revision alongside
the topology revision. Stable frames reuse the match. A window with no underline sources
performs no underline ancestry traversal. This removes the need for components to wire a
decoration signal into each authored Text child.

### Independent text editing surfaces

`Text::editing_handle()` shares the Text's existing buffer, selection and content-authority cell.
It materializes a pending property before editing and preserves measurement/paint invalidation.
That path shares the ordinary property preparation routine; applying it early must not silently
consume the only dirty flag that would rebuild cached text. Insert/action/replace operations update
that buffer in place; only content changes invalidate text measurement. Visual cursor movement
uses Cosmic Text's shaped/bidirectional layout and retains the preferred x across vertical moves.
A buffer edit supersedes earlier pending content dirtiness; a later reactive property write still
takes authority back. Handles do not route input, manage history or supply browser input policies.
For example, Cosmic Backspace is a Unicode codepoint operation; a web-style surface must implement
its platform-specific emoji deletion policy above this primitive. External source replacement,
readonly/disabled policy and IME transactions belong to the input surface, not every Text node.

Buffer serialization must retain line endings even when every paragraph is empty. Treating all
empty paragraphs as an empty string discarded real blank lines during style rebuilds. The fix
removes that incorrect early return and has LF, CRLF and mixed-ending regression coverage.

Rect border_widths accepts a plain value or one reactive four-edge source. The static path retains
no new source allocation. A source publication marks a separate geometry/layout synchronization bit;
before Taffy, valid widths commit to painted geometry and all four layout borders together. Paint
retries while this bit is pending, so it cannot combine new border paint with an older content inset.
Invalid widths reject before layout without overwriting the last committed geometry; later valid
values recover. Color/radius/focus changes do not trigger width synchronization. Rebinding, static
assignment and actual unmount retire the source. This supports connected groups without mutating
live widgets from observer callbacks or rebuilding content when sibling membership changes.


Rect::background_clip is an optional background-only paint policy. BorderBox retains the existing
default; PaddingBox fills only the inner border contour without changing Taffy border/padding,
semantic bounds, pointer targeting, child overflow clipping, shadows or the separate liquid-glass
material. A reactive replacement invalidates the existing color recording cache, not layout.
Brush/image coordinates retain the original box mapping; this is a clip policy, not background-origin.

Inner corner axes subtract the corresponding horizontal/vertical border independently, clamping
at zero. Uniform circular controls stay one SDF background draw, without another widget or mask.
Unequal borders use elliptical paths clipped to the padding rectangle, preserving partial curves
when an opposite thick border cuts through their centers. Do not normalize those inner radii to
fit a smaller rectangle: that changes the prescribed curve. Curve subdivision respects renderer
float32 coordinate precision for very large finite geometry. The policy follows the corner-shaping
and background-clip definitions in https://www.w3.org/TR/css-backgrounds-3/ .

Padding-box paint cannot omit an equal-colored border, since the background never covers that
edge. A fully transparent solid border must remain a layout inset without a border draw or border
image synchronization. These guards are shared by the ordinary and material border paths.
This fixes the shadcn Button translation's missing bg-clip-padding at the paint boundary, preserving
its 32px border/hit box while reducing the visible default background to 30px, rather than shrinking
the control or compensating with different padding/font sizes. The standalone component uses this
opt-in policy; default Rect paint is not globally changed.

### Shared UI font metrics and baselines

Text drawing, underlines, selection and caret geometry use Tileink's `text_layout_runs` view of
one retained shaped buffer; pointer selection uses its `text_hit`. Font ascent/descent are rounded
before the upper half-leading is floored. Glyph advances, fractional line heights and line tops
remain exact. The renderer carries the resolved baseline plus glyph offsets to both raster and
outline paths without the former logical-Y truncation. Pixel alignment still fits presentation
transforms, independently of logical measurement and hit bounds.

Custom UI text geometry can use the re-exported `gfx_ui::text::{text_layout_runs, text_hit}`.
The raw Cosmic buffer remains the shaping/content source, but its raw line_y is not the UI paint
baseline. Do not add local vertical offsets to compensate for a different baseline calculation.
This is a shared metric/placement root-cause fix. Retained caches follow their existing text/size/
DPI invalidation; unchanged font images remain reusable.

External editors read the prepared default fallback line height through TextEditHandle::line_height.
It borrows the same retained buffer as editing, without shaping, allocation or an independent
metric source. Normal-font resolution, reactive pixel line heights and edited content remain
coherent; shaped runs still own their individual line boxes. A widget which switches to natural
single-line control metrics must not continue feeding caret/IME geometry from a separate CSS
paragraph-height cell. The regression checks normal/pixel/font/source changes without losing the
edited buffer; this supplies the actual shared authority rather than a component font-size ratio.

Empty paragraphs own a caret line box even when later paragraphs contain glyphs. Caret lookup
uses a single visible-run pass, with the fallback line height only before the initial shape.
Previously the special case for an entirely glyph-free buffer left intermediate empty lines
without a caret. Centered text hit testing also resolves the nearest physical glyph edge; clicking
before its first glyph must select its start, rather than the old buffer hit path's end fallback.

Caret geometry is isolated from pointer/word-selection policy. At a soft wrap or BiDi boundary,
one byte index can have two visual positions: resolve its Before/After affinity before accepting
a paragraph endpoint. RTL logical start is the glyph's physical right edge. Inside ligatures,
caret positions follow the same grapheme advances as the shared hit tester; empty lines honor
text alignment. The former first matching glyph-edge lookup placed a wrapped cursor on the prior
line and RTL cursors on the wrong side. Failing-first real shaped-buffer tests cover those root
causes, including centered empty text; the geometry preserves line height and does not reshape.


Rect shadow geometry accepts a plain RectShadow or a reactive StateCell/DerivedCell through the
same setter. One optional source is authoritative; unconfigured rectangles allocate no shadow
source. Geometry publication invalidates paint and authored-geometry validation, never Taffy layout,
semantic bounds or child identity. Replacement, clear and actual unmount retire the previous source.
This supports real CSS shadow transitions (offset, blur and strength), rather than animating only
color around fixed geometry or rebuilding a widget for every sample.

Ordinary Rect/Callout opacity uses an unclipped group whose work bounds follow all descendant
paint, including overflowing controls, labels, rings and shadows. Its retained revision depends on
alpha; child paint/transform revisions carry their own changes. Layout bounds, even expanded for
the surface's own effects, cannot define an implicit subtree clip. Explicit clipping and backdrop
sampling keep their independently authored boundaries. Invalid authored geometry still fails
before paint, including while hidden; a later valid publication recovers through the normal frame
path.


### Outer box shadows

`RectShadow::new(...).outer()` selects Gaussian outer-shadow paint. `std_dev` is the actual
Gaussian sigma in this mode (CSS blur radius / 2). An output-only even-odd clip knocks out the
unshifted rounded border box after filtering; a translucent background must never expose a
shadow-colored interior. The filter source remains opaque before a solid color's alpha is
applied, preserving faint coverage precision. Bounds expand with positive Kurbo Insets and
include the complete blur halo. A hard zero-sigma outer shadow remains active under group opacity.

This fixes the underlying semantic mismatch in translating CSS box shadows: analytic SDF drop
shadows use exponential decay and include the caster interior. The default `Drop` mode continues
to represent that separate effect. Both modes share authored validation, reactive paint-only
invalidation, resource ownership and opacity bounds. CSS outer spread preserves square corners
continuously with the small-radius correction from CSS Backgrounds 3 §6.1.1. Regression checks
cover halo/knockout geometry, zero blur, collapsed spread, opacity bounds, and actual native
Gaussian/hard-shadow pixels at 1x, 1.25x and 2x DPI. The standalone Button acceptance also compares
24 normal/disabled states to installed-browser pixels on white and gray canvases.


## Gaussian Rect backdrops

`Rect::backdrop_blur` accepts a static/reactive finite nonnegative Gaussian sigma in logical window
units. The rounded border box is the output clip, not the sampling crop: the kernel still reads
its required backdrop halo. Fill, border and descendants stay sharp. Zero records no filter;
`clear_backdrop_blur` retires the source, as does node unmount. Publications dirty paint/validation
without touching layout. This material is independent of liquid glass.

For a Rect-owned opacity scope, backdrop capture occurs before that surface's own isolation.
Ordinary ancestor opacity remains isolated. The retained background cache stores unfiltered input
history and filtered background separately from current foreground/fade. A Rect paint cache records
whether its backdrop is delegated to that scope; switching opaque/fading modes cannot double-filter
or drop the backdrop. Native immediate/retained pixel regressions exercise all three supported DPI
cases, live background and foreground changes, and opacity-mode round trips. This fixes composition
at the primitive boundary instead of substituting tint/blur-strength animations for source opacity.


Backdrop capture also precedes the Rect's own shadow paint. An outer shadow must remain visible
outside the border box without bleeding back into its transparent interior through Gaussian
sampling. The failed-first native regression preserves the shadow and requires an unchanged
uniform interior; moving capture before own paint fixes the ordering instead of hiding the shadow.


### Zero-extent structural scene owners

The first scene finalization registers a visible widget even when its size and position remain
the initial zero values. A neutral portal owner can legitimately be 0x0 at the origin and still
own visible, focusable descendants. Depending only on geometry-change dirty bits omitted that
owner from the Scene, so semantic traversal and live-ancestry focus validation discarded its
complete subtree. Initial registration now also follows the existing UNINITIALIZED bit; ordinary
settled frames keep their geometry-only update path and require no extra hash lookup. This is a
scene-registration root-cause fix, not a nonzero-size or offset workaround in Dialog.


### Initial viewport for dynamically built responsive controls

`BuildContext::viewport_size()` reads the current frame's logical window extent, not the
component's containing block or previously committed element bounds. It returns None until a
native/headless frame has supplied that input. The renderer publishes finite non-negative,
fractional logical dimensions before dynamic construction; zero is a valid minimized extent.
Invalid input fails without replacing the last valid size. Headless semantic frames supply the
same input before their dynamic safe phase.

Newly mounted controls must seed breakpoint state from this value when available, then use
`on_viewport_resize_before_layout` for later changes. That event deliberately means changed
window extent; registering a new listener after a resize does not replay the event. Seeding is
necessary for popups, retained content and factories mounted after the window's first frame.
This fixes the missing initialization input at its ownership boundary without synthesizing
resizes, repeating callbacks for existing controls, or changing Taffy/layout geometry.


### Owner-scoped next-frame callbacks

`BuildContext::frame_callback(owner, callback)` returns a reusable `FrameCallbackTrigger`.
`request` coalesces pending delivery and wakes the window; `cancel` invalidates the exact request,
including a request already copied into the current delivery snapshot. A cancel/re-request inside
another callback therefore runs in the following frame, never through the older copied entry.

The renderer drains one callback snapshot before animation sampling/layout when advancing a real
frame. Stabilization retries and offscreen-only relayout do not advance it. Work scheduled by
callbacks or later preparation stays pending for the following real frame, and the recording
barrier preserves ready work alongside pending dynamic mutations. Optional deadlines use the
native idle wake schedule, never decorative animation tracks. Headless semantic frame helpers perform the same once-per-frame delivery.

The element-owned cleanup lease exclusively owns application callback resources; external trigger
handles access them weakly. Removal, failed construction and window/context teardown release the
callback even if a handle is retained. Queue delivery releases internal borrows before invoking or
dropping application code, drains remaining callbacks after errors/panics, and consumes failed
requests once. These are ownership/scheduling invariants, not component-specific timing fixes.


### Native inheritable text declarations

`BuildContext::provide_text_style(owner, source)` accepts a TextStyle value, state or owned derived
source and provides optional application-authored Text declarations at an existing local owner.
`provide_base_text_style` supplies the owner's theme foundation; `provide_default_text_style`
supplies its component recipe independently. At each owner, authored Some fields overlay the
component defaults, which overlay the base Some fields. Missing properties continue through
outer native layout ancestors. A local default still wins over an inherited parent declaration.
Explicit Text setters retain highest per-field priority. Registration order does not change this
cascade. Each source can change without replacing descendants. Theme foundations must use the
base layer: registering a theme on a component's aliased root must not replace that component's
recipe. This fixes same-owner declaration ownership rather than depending on registration order. This fixes family-only root
customization erasing a component's unrelated size, line height and weight: callers need not repeat
or copy the component recipe to change one property.
The registry owns any derived producer while Text caches retain only its current value and native
subscriptions. Rebinding/unmount releases captured producer resources even when Text is retained.
Rebinding replaces only the selected authored/default source and releases only that producer.
Both sources share one teardown registration per owner. Failed construction rolls
back that registry entry. Invalid initial metrics reject replacement before changing live ownership.

### Composed default text recipes

A component and its wrappers can point to the same actual native root. The component updates
its default text recipe through `provide_default_text_style`. Each wrapper reserves a
`BuildContext::text_style_overlay(&root)` slot and owns its `TextStyleOverlay` handle. At each
owner the sparse fields apply in this order: base, component defaults, registered overlays,
then authored declarations. An explicit Text field remains the final override. Rebinding or
clearing a slot preserves its order and the other sources on that owner.
A selector that discovers a target through the current layout tree can reserve the same lease via
`BuildContext::text_style_overlay_at(id)`. This keeps independently owned selector recipes from
replacing the target's own default or authored declarations. Use an ID from the current context
and hold the lease only while the selector matches. It shares normal validation, precedence,
candidate rollback and native owner retirement.

This fixes independent recipes replacing each other when a render adapter and its wrapped
control share an owner. Text, currentColor and complete-style readings use the same ordered
source list. `TextStyleOverlay::underlying_color` reads lower layers on that owner and the
ordinary inherited sources. A color transition can use that input without reading its own
animated declaration. The interface uses the existing native Motion and style cache protocols.

The owner retains overlay sources and their derived producers. Dropping a handle retires its
slot. Removing a native owner, abandoning a candidate, or closing its window releases all of
that owner's slots even if another component retains their handles. Initial validation rejects
an invalid replacement before publishing it. Stable frames reuse the existing read cache.

### Window/body text scope and physical text roots

Window/body text is explicit: `provide_window_base_text_style` installs the theme foundation,
and `provide_window_text_style` overlays app-authored fields. Local owner declarations always
take priority per field. Neither API guesses a body from the highest layout widget, and
`provide_base_text_style(owner, ...)` remains local. Nested surface themes must not change the
window's text. Window layers own reactive producers until replacement or window teardown.

`set_text_style_inheritance(&widget, TextStyleInheritance::Window)` keeps that widget's own
declarations and then continues directly to the window/body scope. This fixes real document-body
portals inheriting a logical Card's font, weight, alignment or color. It changes only inherited
text ancestry, not layout, visibility, hit testing, bubbling, ownership or drop. Generic native
rendering portals retain `NativeAncestors`. An Ancestors-only reading excludes the owner's
declarations but still honors its physical parent choice. Text leaves, full-style readings and
currentColor readings all use the same source list; there is no per-component text cascade.
An application using physical roots must install its intended body declarations explicitly;
a popup never invents a font size, family or foreground as a compensation.

Policy changes invalidate the shared registry revision. Stable frames still reuse source lists
and subscriptions. Clearing a root restores native ancestry. A single owner teardown lease
covers declarations and ancestry policy through any reset/rebind sequence, and candidate
rollback removes both. Window declarations cannot be published during a dynamic candidate
transaction: they have no candidate-local owner and could otherwise escape failed construction.
Invalid initial values reject before replacing a layer. Reactive invalid winners reject preparation
and recover through the existing pending-source protocol. This is an opt-in text-scope root-cause
fix, not a change to generic Portal layout or an official Taffy/Cosmic fork.

Text records authored setters independently of current values, so an explicit 16px value still wins
against a 14px inherited declaration. `inherit_text_style()` retires authored per-property state
subscriptions and resumes ancestor defaults; it preserves content authority, selection and underline.
Inherited font/line sizes must be finite and positive and tracking finite. A reactive invalid winning
declaration rejects preparation and remains pending until corrected; explicit child declarations shield
their fields. No previous valid value is silently rendered as a fallback for an invalid inherited value.

`TextStyle::line_height` preserves its declaration as `TextLineHeight::Pixels`,
`Multiple` or `Normal`. Pixels remain exact logical lengths; `f32::into()` denotes that same
pixel policy. A unitless Multiple inherits unchanged and resolves against the actual Text leaf's
effective font size, including a live explicit font-size binding. Computing that ratio into pixels
at a component/ancestor froze leading when a caller changed only font size. This fixes declaration
ownership at the native cascade, with no per-component offsets or Taffy changes.

The cached rule is applied even when ancestor declarations are unchanged. Stable frames neither
walk ancestry nor reshape text; unchanged values and color-only changes preserve measurement.
Normal reuses the existing native font-metric path. Explicit Text line-height setters shield
all three inherited policies; `inherit_text_style` retires old bindings and resumes the rule.
Scope removal/reparenting restores the ordinary 24px leaf default. A finite ratio and font size
whose product overflows or underflows to zero reject preparation until corrected. Declaration
readers expose the uncomputed policy rather than resolving it using the reader owner's font size.

`TextSpanStyle::line_height` uses the same Pixels/Multiple/Normal declaration. A missing
inline declaration inherits the owner's rule and computes unitless leading at that span's font
size. Normal uses the shared font-metric policy after span family/weight/stretch/style overrides.
A rule change must invalidate rich formatting even when its owner's computed pixel height is
unchanged; an explicit child pixel setter shields the ancestor rule, and clearing it restores
inheritance. Known local invalid products reject RichText construction; inherited/runtime products
and missing normal metrics reject preparation before replacing characters or selection.

Logical content and typography prepare independently. `editing_handle()` still materializes
pending characters before fonts/layout exist; its rich attributes are resolved in ordinary
preparation. Explicit edits retain buffer authority through that delayed formatting. Font-only
updates apply validated attributes to the existing lines without reconstructing property strings
or edited characters. Stable/color-only frames neither prepare runs nor reshape glyphs.

Selection publication follows consumption of prepared input flags. A callback can publish a newer
source value or edit, and those new flags/authority remain pending for their own preparation.
Clearing flags after those callbacks lost a newer replacement; the focused regression covers
both the retained source and the actual buffered characters. This is an ownership fix, not a
second text buffer or a callback retry loop.

Ancestor sources are cached by tree topology and registry revision. Source identity comparisons avoid
replacing subscriptions when unrelated dynamic children change. Values use native property-owned
subscriptions and only allocate a cleanup lease when a Text first uses a provider. Unscoped text does
not register inheritance subscriptions or walk ancestors. Actual owner removal cancels every lease,
including when an application retains its Text object. No application callback/window is retained by
that cache. Reparenting and source replacement discard old subscriptions and restore window defaults
when no provider remains.

Resolution compares effective attributes before invalidation: font changes update measurement,
whereas a color-only change invalidates paint without resetting shaping or Taffy measurement. Text
preparation resolves defaults before buffer/layout work. A source/registry change after preparation
rejects recording until the next stabilized preparation; it cannot present mixed old font geometry
and new inherited paint. All layout remains on the unmodified official Taffy dependency.


## Window-local shared indexes and real dynamic surfaces

`BuildContext::window_shared(create)` initializes typed state once per Scene, layout-tree scope
and type. Scene owns the Rc; the public handle is Weak so retaining a widget/handle cannot by
itself retain window resources after teardown. An explicit upgrade follows ordinary Rc ownership.
No process-global registry is involved, and equal numeric IDs across windows are unrelated.
Window state is independent of node removal and is not part of a dynamic candidate transaction;
per-candidate membership must use actual owner teardown leases. This supports native structural
style indexes without retaining component callbacks/models in a global map.

DynChildren/DynSlot expose their actual root Rect through `surface` / `surface_mut`. Background,
radius, border and shadow changes therefore use the same native/layout root, preserving ordinary
child ownership and identity. This replaces the need for component-specific extra paint/layout
hosts, not the existing child-mutation or clip policy. Tests cover independent windows/trees,
creation/teardown and actual dynamic-child layout with the shared surface.


`Rect::ring(width, brush)` is an outside-only paint declaration, independent of layout borders and
of `Rect::shadow`. It follows the resolved surface corners and ordinary opacity/retained scene;
width/color bindings invalidate paint, never Taffy border reservations. Zero width skips painting,
invalid widths fail preparation, and clearing releases the old sources. This allows a CSS ring and
Gaussian box shadow to coexist on one native root without a decoration/layout wrapper.

`StyleExt::justify_self` and `justify_items` expose Taffy's existing grid inline-axis fields through
ordinary reactive layout bindings. None restores the item's inherited/default alignment; changing
alignment reuses the same tracks and node IDs. These are direct official-Taffy properties, not
manual positioning or component-local grid compensation.


A surface child-clip declaration is native paint/input policy, independent from merely publishing
`semantic_clips_children` metadata. Rect declares/resolves it; Widget aliases forward it and generated
hierarchies honor it without callers adding a wrapper or `#[clip]`. DynChildren/DynSlot use that
same surface authority and Rect padding-box geometry for their owned child pass. External static
children receive the declared boundary through generated traversal. Clip toggles request redraw,
not layout; changed border/radius/layout values use their existing validation/invalidation paths.

`FrameCallbackTrigger::request_after(delay)` restarts one delayed reservation. A zero delay means
next real frame; request() brings a delayed reservation forward and coalesces ready delivery.
Cancellation covers both future deadlines and already-copied callbacks. Overflow rejects the new
deadline without changing the previous reservation. Callback resources remain element-owned.

Future reservations are ordered by deadline and request sequence. Native pacing sleeps until the
first deadline; future-only work is not a recording-barrier redraw source. A due deadline becomes
ready exactly once and owns a new redraw invalidation, so a failed frame cannot repeatedly be
resurrected by polling the same deadline. Delivery still occurs once before a real frame's layout,
never during stabilization retries. Reentrant reservations wait for the next callback snapshot.
Automation counts delayed reservations as non-idle without requesting continuous presentation.
This is the actual timer scheduling seam used by hover delay/rest/close logic; no dummy animations,
worker threads or per-frame timer polling are needed.


### Owner-scoped descendant preferred size

Use `LayoutTree::set_owned_child_sizes` when a containing recipe supplies the preferred
dimensions of particular descendant nodes, such as an important size rule for a direct status
graphic. Resolve the component's structural selector before passing its matching live elements.
The projection changes width and height together and preserves authored reactive dimensions,
min/max/flex constraints and independent alignment declarations. Withdrawing an owner immediately
reveals the latest underlying size, even if it changed during the override.

Finite nonnegative logical sizes are validated before replacing any rule. Moving a target out
of the owner's subtree or retiring either endpoint automatically releases the declaration.
Construction candidates use the same isolation as alignment. This fixes the underlying limit
of direct-SVG-wide rules, which cannot select one status graphic among arbitrary siblings,
without changing Taffy or reassigning a child's authored size sources.

### Owner-scoped inflexible children

LayoutTree::set_owned_inflexible_children applies the containing recipe's flex-none
rule to its resolved descendant IDs. It projects zero grow, zero shrink and auto basis
together. Preferred size, min/max, cross-axis alignment and the caller's authored flex
bindings remain available. Removing the declaration reveals the latest flex values.
The atomic child-style registry handles invalid targets, reparenting, retirement and
construction isolation. This lets a slot-based recipe control its direct flex items even
when callers mount custom native roots. Taffy still calculates their normal flex layout.

### Native text-color readings and SVG currentColor

BuildContext::text_color_reader(owner, TextColorScope) creates an owner/window-scoped reading
from the same declaration registry and logical ancestor collector as Text. Ancestors excludes the
owner, so a component can animate its own color without feeding that paint back into its inherited
resting value. SelfAndAncestors includes an SVG's own color declaration. None preserves a consumer's
ordinary default. The returned source is context-owned: observe/bind it and publish declarations
through provide_text_style instead of assigning the reading's output.

Consumers call prepare in their native preparation hook. Topology/registry revisions cache source
lookup; unrelated structure preserves subscriptions and unchanged frames do not republish values.
Only effective color changes request work. Font metrics are not consumed or validated by this
color-only reading. Dropping the reading, removing the node, construction rollback and window
teardown retire its watches; callbacks copied before retirement/rebinding cannot resurrect work.
Preparation settles source feedback before returning, with a bounded error for cyclic application
feedback. Pending changes prevent an inheriting SVG from recording an outdated currentColor.

Svg::inherit_current_color(ctx) opts into that reading. current_color(value_or_state) returns to an
explicit value and retires inherited observation; opting in again retires that old scalar binding.
The SVG default is black when no color is declared. A non-solid native text brush has no CSS color
representation and keeps that default; explicit SVG color remains available. CurrentColor changes
invalidate parsed SVG paint/cache only, independently of Taffy measurement or glyph shaping.
Changing color ownership must invalidate old parsed paint even when the new scalar equals the
black default: comparing only after resetting the scalar lost that transition. A failed-first
regression and actual GPU immediate/retained captures cover that root cause.


BuildContext::scale_factor() and SceneCtx::scale_factor() expose the current window's physical
backing pixels per logical unit. This read-only metadata follows child/transformed scene contexts
and round trips into a BuildContext unchanged; an element affine scale is never monitor DPI.
External anchored-surface adapters use it for CSS-compatible device-pixel positioning while
preserving fractional intrinsic measurement and ordinary Taffy layout. This supplies the missing
coordinate-system input, rather than hard-coding a 1x monitor or adding component offsets.


ImageBrush::dimensions reads the same lazily decoded pixel cache as painting, including clone
sharing and cached errors. It does not register/upload resources or decode a second buffer.
Already-decoded in-memory images are immediate; file-backed brushes may decode on this explicit
read. Application loaders still own asynchronous IO policy and can publish validated pixels.
Image widgets can decide cover geometry and error fallback before recording instead of guessing
an aspect ratio or discovering a bad file inside the GPU recording path. Errors preserve the
same authored path and decoder cause used by resource registration. The metadata/clone/error
regression fixes the missing primitive rather than adding a component-specific decoder cache.


### Alignment overflow policy

Unqualified prelude alignment helpers (`align_center`, `align_end`, `justify_center`,
`justify_flex_end`, and their start/alias counterparts) preserve the ordinary CSS keyword's
default overflow policy. They use official Taffy `CENTER`/`END`/`FLEX_END` constants rather
than silently adding `safe`. Explicit safe alignment remains available through Taffy's
`SAFE_*` constants.

Using safe alignment moved overflowing line boxes to the start edge: a 20px line inside a
32px control with 8px vertical padding and 1px borders started at y=9 instead of CSS y=6.
Non-shrinking main-axis children also lost their requested centered/end alignment. The
regressions run the real official Taffy algorithm for both axes. This fixes gfx_ui's style
mapping; Taffy's dependency, algorithm and storage stay unchanged. Components must not add
per-size text translations to compensate.

### Text content-box coordinates

Text uses the **resolved official Taffy layout** for padding and layout-border insets.
Glyph paint, underlines, clipping, wrapping width/height and selection hit/paint origin
share that content box; semantic bounds and layout size remain the outer border box.
Fractional insets remain fractional, and zero content extent stays a finite zero bound.
Glyphs, underlines and their clip are recorded in content-local coordinates, then instanced
from the resolved content origin. Pixel alignment fits that content origin just as it fits
an independently positioned child. This also prevents fractional local clip edges from
changing when the same text is represented by a padded leaf versus a padded container.
A content-origin-only change updates the instance transform without reshaping or rebuilding
glyph data; content-size changes retain the existing safe single-line resize optimization.

This fixes the root cause of shifted Select GroupLabel text (layout included padding while
paint and selection ignored it). Components must not add wrappers or glyph translations
to compensate. No Taffy algorithm or dependency is patched.

The native GPU regression compares a padded Text with a Text in an equivalently padded
container at 100%, 125% and 200% DPI, with pixel alignment enabled/disabled, immediate
and retained recording, constant-size inset moves, fractional extents, clipped glyphs,
underlines and selected-text paint. The origin/extent tests fail on the original border-box
implementation; the fractional raster comparison also catches recording content with a
nonzero local origin instead of instancing a content-local scene.


### Shaped text ellipsis

Text::ellipsize and TextStyle::ellipsize expose TextEllipsize::End(NonZeroUsize).
This is a per-logical-paragraph visual-line budget. With TextWrap::None, the width owns
one visual line. It is not a global multi-child CSS line clamp: multiple paragraphs each
receive their own budget, and independent Text children do not share a formatting context.

The existing Cosmic Text layout algorithm shapes the virtual ellipsis, preserving the original
Buffer text, rich-span metadata, grapheme boundaries and bidirectional runs. A virtual glyph has
an empty source range at its truncation boundary. Pointer hits, selection and copying use the
same buffer; copying the complete selection retains the complete original text, not a rewritten
truncated string. An explicit accessible name is never replaced by display truncation.

Policy-only updates relayout without rematerializing plain property text, which would flatten
an edited rich buffer. The final resolved content extent prepares bounded glyphs before hit
and selection geometry, including unwrapped text whose intrinsic measurement has no width.
Ellipsizing forces content clipping and makes glyph caches size-dependent. Reactive policy
changes after layout reject stale recording and request preparation again. The unclamped path
retains its former cache and preparation behavior.

Failed-first semantic tests cover real two-line height and visible ellipsis, complete copy,
short/unwrapped text, inherited/explicit/live policies, Unicode hit boundaries, rich spans,
logical-paragraph scope and resizing through zero extent. Actual immediate/retained GPU
comparisons at 100%, 125% and 200% DPI use a separately shaped literal ellipsis reference,
with padding, fractional insets and both pixel alignment policies. The virtual glyph is drawn;
it cannot disappear merely because its source range is empty. Selection is compared only
when source buffers are identical, because the literal reference has an extra source character.
This supplies the missing shared text primitive rather than a component-specific string cutter.


The shared Cosmic Text dependency is pinned to official merged revision
5ea7aae78611652a6c88ba84d8ef3e3099fb32cf, matching Tileink's source identity.
The 0.19.0 registry algorithm incorrectly reintroduced a discarded soft-break space
at the start of the final ellipsized line. An independent Inter browser/native capture
showed its extra 3.9375px indent and one fewer visible character. The failed-first
Word/WordOrGlyph source-boundary regression reproduces this without a particular font.
[Upstream fix #535](https://github.com/pop-os/cosmic-text/pull/535) removes that cause;
no local whitespace rewriting, glyph translation, dependency fork or Taffy change is used.

### Prepared text range geometry

`Text::range_rects(TextSelection)` queries the current prepared glyph view without shaping,
allocating a selection model, changing the user's selection or taking a mutable buffer borrow.
It returns window-space logical line boxes before clipping, not glyph ink bounds. Reversed
ranges work; empty/collapsed ranges are empty. Invalid UTF-8 cursors, hidden text, and pending
local content, metric, ellipsis or layout changes return None. Ancestor changes become visible
through the normal layout preparation transaction. Paint-only invalidation keeps geometry usable.

This is the shared seam for native inline interaction. Query and selection paint use the same
layout-run highlight algorithm, including bidi fragments and ellipsized views. The failed-first
width-change regression caught valid source indices returning stale line boxes. Refusing those
pending local layouts fixes that cause; callers must prepare layout rather than force shaping
or temporarily replace the active selection to obtain rectangles.

### Retained rich text declarations

`Text::rich_text` accepts a validated `RichText` value, State or owned Derived, with the same
binding ownership as plain `Text::text`. A Text has one source enum: changing between plain
and rich drops the former subscription. A retired plain/rich producer cannot overwrite the
replacement. The immutable source contains ordered TextSpan declarations, not a second editor.

Missing span metrics/font declarations inherit the resolved Text defaults; explicit values
survive theme/font changes, wrapping and ellipsis. Font size and line height are independent
logical-pixel declarations, and letter spacing uses the same em units as Text. Application
metadata survives as glyph metadata. CSS whitespace collapse and navigation remain the
paragraph adapter's responsibility. Changing rich declarations is a content update, not a
paint-only hover mechanism. Selection, editing and range geometry reuse the same buffer.

The old imperative-only rich path lost span styles when a font rebuild reconstructed plain
text. Keeping the declarative source fixes that root cause. Imperative edits still take buffer
authority until the bound source changes, matching plain Text. Rich materialization uses the
ordinary exact-source line splitter, then maps span attributes in a linear line/span pass.
Cosmic Text's rich setter assigns LF endings, including the final paragraph; that would corrupt
TextEditHandle::text and later edits. Using its exact plain source lines preserves CRLF, empty
paragraphs and span boundaries without implementing a shaper or allocating one buffer per span.
The existing selection clipboard policy continues to normalize line boundaries to LF.

Release regressions cover metadata, explicit/inherited metrics, weight/color, resize/ellipsis,
source replacement and old-producer detachment, owned-derived lifetime, Unicode/CRLF boundaries,
editing authority and rejected non-finite/invalid span metrics. The shared source implementation
lives in elements/text/content.rs, independently of painting and interaction.

### Rich span colors reach native paint

Rich or imperatively edited source uses Tileink's immutable prepared TextLayoutRun extraction.
Each contiguous visual-line/metadata/color span retains its exact existing glyph keys and UI
baseline. Explicit RGBA8 span colors select their own brush; None uses the current inherited
Text brush. Ordinary property-backed plain labels keep the uniform layout path. Glyph extraction
reuses the same prepared source buffer; there is no source clone, per-span shaper or extra editor.

The root cause was the uniform TextLayout recording path: shaping retained color attributes,
but recording supplied one brush for the entire layout. An actual GPU regression first painted
red, blue and inherited-green spans all green. The new painter retains span color identity in
both immediate and retained recording at 100%, 125% and 200% DPI. The test uses CanvasSurface's
canonical physical size so fractional backing extents remain exact. The inherited/global Text color
retains its paint-only path; changing rich source declarations
keeps the existing content-update contract.


### Per-span interaction paint retains source layout

`Text::span_paints` accepts an immutable, validated `TextSpanPaints` value, State or owned Derived.
Application metadata identifies each affected source span. A color override replaces its authored
or inherited color; an optional underline adds baseline-relative decoration. Missing entries keep
authored paint, and clearing the palette removes its decorations. Metadata zero also addresses
ordinary plain Text. Duplicate metadata is rejected before installing a replacement binding.

This is a paint-only property: pointer/focus interaction must not rewrite rich declarations,
shape source again, discard range geometry or change global block-clamp boundaries. Both glyph
paint and per-span underlines use the same prepared metadata and clamp filter. Underlines split
at visual lines and authored-color boundaries, respect bidirectional glyph positions and retain
source colors when only a decoration is overridden. A global Text underline remains independent.
Bindings retire the previous producer through the ordinary property lifecycle.

The missing shared paint seam previously required replacing styled source to change one inline
link's appearance. The API fixes that cause rather than allocating Text nodes per word. Release
regressions verify stable source/range geometry, paint-only invalidation and producer retirement;
actual immediate/retained GPU captures verify independent span colors, added/cleared underlines
and unchanged source glyph allocations at 100%, 125% and 200% DPI.


### Global block line clamp

`TextEllipsize::LineClamp` is distinct from paragraph-local `End`. Intrinsic height counts the
first N visual lines across hard breaks and empty paragraphs, using their actual metrics. The
shared buffer keeps every source line and untruncated glyph position, with an unbounded shaping
height. Width changes prepare one new projection; paint-only hover changes retain it.

The final line keeps its original soft-wrap boundary. A separately cached ellipsis uses block
font defaults and the target UI baseline. Only complete source grapheme/shaping clusters that fit
beside that marker reach paint, through Tileink's prepared-glyph filter; no source copy, hidden
character insertion, per-span reshaping or pixel-clipped half glyph is used. RTL and mixed runs
preserve visual placement and original metadata/color order. Underlines use the same projection.

The caller owns overflow clipping. An explicit taller box can reveal later lines while the marker
stays on its original budget line. Horizontal overflow without another visual line creates no
block marker. These behaviors follow actual browser probes, including an empty second line and
mixed 21px/27px lines. `line_clamp_marker` reports prepared window-space geometry and the unchanged
source cutoff cursor, and marker hits resolve to that cursor. Pending source/layout changes make
this geometry unavailable; selection and copying still address complete original text.

Two failed-first regressions also fixed shared selection causes uncovered here: a handle created
after layout must inherit the prepared content origin immediately, and a range on one hard
paragraph must exclude earlier/later paragraphs before resolving its glyph highlights. This is
shared geometry correction, not an Item-local position or selection workaround.


### Text geometry shares the complete content affine

Source ranges, block markers, carets and pointer hits use the same content-to-window affine as
glyph paint: the complete world transform followed by the resolved border/padding inset. Range
queries report logical window-space bounding rectangles before ancestor clipping; input applies
the inverse matrix before glyph or virtual-marker hit testing. Invalid/noninvertible transforms
publish no prepared ranges, marker or caret and accept no text pointer hit. Layout metrics remain
local, and changing only the affine never reshapes the source or ellipsis.

The previous origin-only path ignored ancestor zoom and could map a marker hit onto the following
paragraph. Failed-first coverage includes a 125% ancestor scale/translation, a handle allocated
before the transform changed, and a singular transform. Existing handles refresh during layout,
paint, hit testing and accessor use; late creation observes the same prepared content matrix.

Selection paint now clips local line boxes before transforming them, and owns retained slot 2;
glyph paint retains slot 1. The selection scene cache depends on its local boxes, brush and DPI,
not its world matrix. Moving/scaling an unchanged selection updates node transforms rather than
replacing either local scene. Actual GPU coverage verifies selected bounds with padding and 125%
ancestor zoom at 100%, 125% and 200% DPI, in immediate and retained recording. This fixes the shared
geometry cause rather than adding per-component scroll/zoom offsets.


### Prepared inline fragments retain their affine

`Text::range_geometry` returns a read-only `TextRangeGeometry` snapshot: complete source-local
line fragments and their content-to-window affine. It shares `range_rects` readiness and UTF-8
validation, keeps hidden unclamped source ranges, and does not allocate a selection model or
reshape glyphs. `range_rects` converts that same snapshot into window AABBs without a second
allocation. A later source/layout change requires a new snapshot. `contains_point` tests each
original fragment through the inverse affine, excluding wrapped-line gaps and rotated AABB
corners; invalid/noninvertible matrices accept no hit.

`SceneCtx::projected_child_ctx` deliberately replaces its inherited matrix with a complete source
matrix and resets its parent origin. Together with `update_scene_rect`, this lets an independent
native semantic/input leaf project a prepared text range without a second Taffy text box. The
leaf keeps an empty layout footprint and must not bind the source's interaction transform again.
The source already includes that motion. Native semantic bounds can use the union of projected
fragment AABBs while pointer hits retain exact individual fragments.

This fixes the representation boundary: an external paragraph previously had only window AABBs,
which cannot recover precise hits after rotation. The failed-first Release regression covers
wrapped text, padding, rotation, stale source rejection and unchanged source text. The external
native inline-link regressions also exercise projected semantic bounds under parent rotation
and presentation motion, verifying that source transforms are applied exactly once.


### Inline font content differs from selection leading

`Text::inline_range_geometry(range, font_system)` uses the same prepared source widths,
UTF-8 validation and complete content affine as `range_geometry`, but returns the inline
owner's font-content height rather than full selection line boxes. Use the same FontSystem
that prepared the Text. The resolved default face, weight and size provide ascent/descent;
styled child glyphs can move the shared line baseline without enlarging their owner's font
box. Ascent and descent follow the shared UI policy of independent logical-pixel rounding
before DPI and affine projection. Generic family aliases can be absent in fontdb even when
shaping succeeded; in that case the existing prepared glyph face supplies the font metrics.
No probe string, second buffer, glyph shaping or selection mutation is required.

The root cause was conflating text selection leading with an inline anchor's font content.
For example, a 14px Inter link in a 21px line has a 17px font box, with 2px top leading.
The implementation derives those extents from the font rather than encoding that example
as a component offset. Focused Release regressions cover wrapping, larger styled children,
source/selection/glyph-allocation preservation, stale geometry and invalid UTF-8 cursors.
The external component suite additionally checks 24 actual browser measurements across six
sizes, two weights and inherited versus larger child fonts. Ordinary selection geometry
continues to cover the full line height.


### Opt-in native geometry readers

`Widget::geometry_handle(ctx)` allocates a weak, window-local reader of the actual native root.
Motion target-scroll sources may additionally request a lazy layout reader on that source. It
publishes transform-free Taffy bounds and root identity through the existing geometry pass, using
f64 sums and no pixel fitting. It installs no layout/shaping pass and allocates no reactive state
for ordinary geometry readers. Target offsets subtract the content root's committed layout origin;
presentation motion cannot feed back into scroll progress. Hidden/pending layout waits. Source or
actual native-owner retirement invalidates readers and releases source observers immediately,
including retained widget/control values. The existing public `snapshot(tree)` behavior remains
nonreactive and continues to report the complete unfitted presentation transform.

`GeometryHandle::snapshot(tree)` returns that source's last committed border box, padding box,
child-clipping declaration and complete world affine, before ancestor clipping and paint pixel
fitting. It does not turn a transformed box into an AABB or derive a viewport from a descendant's
intrinsic height. This supplies the missing representation needed for external focus-reveal and
other owner-relative geometry without component offsets or a second layout.

The source is allocated only when requested. Unobserved primitives install no geometry callbacks
or watchers, and scene traversal skips publication before any extra Taffy lookup. Observed sources
publish with their existing native geometry pass, before descendants. Reads are nonreactive and
run no layout, shaping or data work. Pending local layout/position, pending ancestor Taffy layout,
hidden sources and noninvertible transforms return None. A new reader registered after committed
geometry can read it immediately; UNINITIALIZED tracks paint caching and must not block a
semantic-only prepared layout.

A live foreign layout tree is an error, including colliding numeric element IDs. Readers retain
neither the widget nor its event resources. Rust primitive destruction, native-node removal and
whole-window context teardown all retire the source. ElementBase's paint/property clones do not
copy geometry-source ownership: a retained rendering copy must not keep a dropped widget's
snapshot alive. Native geometry still comes from the original primitive. Failed-first Release
regressions cover rotated/scaled ancestry, fractional borders/padding, late registration, motion,
ancestor relayout, visibility rebinding, singular matrices, window collisions and all retirement
boundaries.


`Text::translate` exposes the same element-local affine declaration as the geometric primitives.
It uses only the shared POSITION_DIRTY channel; reactive scrolling/motion must not dirty source
text, Taffy measurement, shaped glyph runs or the line-clamp marker. Prepared content geometry
already includes this local matrix, so every paint/input/range consumer receives it exactly once.
A failed-first Release regression caught the missing text declaration and checks live translation,
rotation, retained glyph pointers/redraw state and singular-transform rejection. This closes the
primitive API gap rather than implementing scrolling with text replacement or changed line metrics.

### Observing pending native child transactions

`BuildContext::has_pending_widget_mutations()` reads the existing window-local safe-phase queue.
It allocates nothing, performs no mutations and does not flush, reorder or submit work. A nested
factory can submit children for a later safe phase even after its parent has committed; the
reading stays true until those children commit or their owner retires. This lets an independent
composite apply its one-time default value to the committed collection rather than an incomplete
parent-only view. It is a current observation, not a reservation against later application work.
This fixes the collection-initialization boundary; frame-count delays and duplicated child trees
are not required. The regression exercises nested commits and retirement through real hosts.

## Committed text fragments and automatic RTL caching

After final layout, Text commits the actual content-box dimensions to its shared shaped buffer
before range geometry or paint consumes it. Intrinsic no-wrap measurement may have used an
unconstrained width; exposing those fragments until paint misplaced right-aligned selection and
inline geometry. Stable dimensions reuse prepared lines, so this fixes the lifecycle root cause
without adding a second shaper or a layout offset.

A retained single-line/no-wrap scene may ignore size changes only when its actual prepared
paragraph is physically left-aligned. Omitted alignment is size-dependent for RTL paragraphs.
The cache reads the prepared run's base direction rather than treating None as Left. This fixes
stale recorded glyph positions for automatic RTL text without changing authored source bytes.

Motion layout projection keeps an optional correction record on the real native root. Rect paint,
rounded pointer geometry, child clips, ring/backdrop silhouettes and CSS Outer-shadow offsets/blur
resolve from the same projection. Nonuniform corrected corners use native ellipse paths; circular
corners retain SDF drawing. This changes presentation only, preserving Taffy size and authored
reactive styles. Clipping and opacity capabilities pass through Motion<W> without another node.


Motion presentation overrides resolve above authored root Style values without replacing their
reactive cells or watchers. Numeric size/spacing overlays enter the ordinary Taffy style transaction;
paint overlays stay on the native surface. An owned auto-size layout result is animation output,
not a new authored endpoint. Retain the natural authored measurement separately and restore live
bindings after ownership ends. Layout geometry must not feed its sampled output back into a driver.


### Owner-scoped child alignment

External component selectors use `BuildContext::set_child_alignments(owner, declarations)` to
place descendant elements without rebinding their authored `align_self`. Each call replaces
that owner's declarations atomically. Targets must be live descendants of the owner; duplicate,
foreign-window and construction-boundary violations fail before mutation. The last installed
owner wins, while updates preserve that owner's precedence. Clearing/reparenting/removing it
reveals previous owners and then the latest authored value, including reactive changes made
while the rule was active. Empty/default rules add no nodes, bindings or per-frame traversal.

The tree layers only the alignment field over normal `set_taffy_style` writes. Manual style
patches use `authored_taffy_style`; `node().style()` remains the effective committed layout.
Owner/target removal retires links; topology reconciliation runs once before layout, not once
per node insertion. Candidate layout may clean its own nodes but defers unrelated committed
style changes until after the construction transaction. This closes a failed-first regression
where candidate preparation unexpectedly published a pending reparent cleanup.

This is the shared placement seam for direct-child data-slot selectors such as MessageContent's
end alignment. It preserves external widget identity and current bindings, without modifying
Taffy or saving and restoring stale authored values in individual components. Regressions cover
live binding restoration, unrelated fields, layered ownership, invalid atomic replacements,
reparenting, teardown, foreign windows and candidate rollback/isolation.
### Reading inherited text declarations

`BuildContext::text_style_reader(owner, TextStyleScope)` observes the same real native ancestry
as Text, resolving each optional field independently. Missing declarations remain `None`; the
reader does not insert leaf font defaults or shape, walk or mutate Text descendants. Consumers
prepare the reader before using its reactive source. `Ancestors` excludes the owner's declaration
so a computed local default cannot feed back into its own inherited input; `SelfAndAncestors`
includes it. This fixes external component recipes that unconditionally replaced an inherited
alignment while applying their unscoped direction default.

The complete-style and currentColor readers share one ancestry/subscription protocol. Stable
frames reuse sources and subscriptions. Source replacement, reparenting and owner/window removal
retire prior observations; copied stale callbacks cannot request a frame after retirement.
Complete-style readings validate the resolved fields before publication, preserve the last valid
value on error and can retry after the source is corrected. A correction back to the last valid
value still requests a recovery frame, without republishing unchanged geometry. Color readings
still ignore unused
font metrics. Publications release source/cache borrows before notifying dependants and settle
reentrant source changes with a bounded feedback error. This is native cascade resolution, not a
component-specific offset or a separate layout/font engine.
### Logical inline text alignment

TextStyle.align_direction and Text::align_direction optionally declare the inline edges used by
logical Start/End alignment. Start remains logical through nested styles; resolve it only at the
actual Text leaf. A nested LTR declaration therefore reverses an inherited RTL Start without
replacing explicit Left, Right or Center. An omitted alignment uses logical start when an edge
direction exists. With no edge declaration, the prior paragraph-auto/default and paragraph-End
semantics remain intact, including buffer-authored Text. The direction is an alignment input;
it does not force a bidi base direction, alter text source or patch the official text shaper.

The field inherits and retires through the ordinary native text-style protocol. A local Text
setter shields it independently until inherit_text_style clears authored declarations. Updates
must preserve plain/rich content and buffer-owned edits/selection. Text's size-sensitive glyph
cache uses the resolved physical/paragraph alignment, so logical right alignment invalidates on
width changes and logical left alignment keeps its existing fast path. This fixes frozen RTL
physical fallbacks at the native alignment boundary, without component offsets or Taffy changes.

### Intrinsic layout for SVG and raster content

Validated SVG documents and raster content participate in native leaf measurement. The layout
tree owns a private tagged context. Text retains its shared shaped buffer and line limit.
Replaced content stores its natural dimensions. The official Taffy measurement/cache path
handles both.
No SVG path parsing, text shaping, ancestry walk or document allocation is added to stable frames.

`Rect::image_content(true)` measures its authored image brush as replaced leaf content.
It gets the dimensions from the shared decoding cache when the image changes. Image changes
with the same natural dimensions leave layout intact. A non-image brush or disabling the
setting withdraws the measurement. Definite axes and authored aspect ratios retain precedence.
Ordinary rectangle background brushes have no intrinsic layout contribution.

This fixes the root cause of images shrinking during concurrent presence of a fallback in a
flex row. A surface that only painted an absolute image child contributed an empty minimum.
The same measured leaf now owns the image contribution and keeps it as long as Motion
retains the surface.

A document-size change installs its new context once and invalidates layout; equal-size source
changes invalidate paint only. The SVG's natural aspect ratio participates only while a host
layout axis remains automatic and no caller aspect ratio is present. Explicit paired axes and
scoped size pairs retain their authored proportions. Returning from a scoped fallback to auto
restores document measurement, including non-square and fractional viewports. The source body's
width/height describe its parsed viewport; native host layout declarations remain independent
from DOM presentation attributes. This boundary must be kept explicit in browser comparisons.

This fixes the root cause of Default EmptyMedia SVGs collapsing to zero, rather than assigning
a component-specific fallback size. Committing a validated document also requests a native
redraw: dirty paint flags alone do not wake an idle window. Parse failures commit nothing and
do not request a frame. Native node/candidate retirement clears either context through the same
existing Taffy ownership path.

The failed-first regressions cover absent content, changed and invalid documents, live host axes,
scoped fallback withdrawal, same-size paint updates, stable layout caches, min/max constraints,
zero width and one automatic axis. SVG viewport sizing follows the general relationship between
intrinsic dimensions and the host in [SVG 2](https://www.w3.org/TR/SVG2/coords.html#IntrinsicSizing).
No Taffy or Cosmic fork, font metric compensation, or component geometry adjustment is involved.

Verification for the 11dd5559 checkpoint: 1,774 SDK library/integration Release tests in 38 suites
(three existing ignores), four documentation tests (one existing ignore), formatting and strict
all-target Release Clippy. The native Empty regression independently failed on the preceding
f9120a83 Git dependency before adopting this SDK change.

A subsequent failed-first regression covers finite positive viewport dimensions whose f32 quotient
becomes infinity or zero. Such an unrepresentable natural ratio is not projected into Taffy;
the valid intrinsic dimensions remain available. Clamping the ratio would invent proportions.
This fixes numeric-domain ownership at the SVG boundary without changing Taffy or caller ratios.

Final verification including numeric-domain regression: 1,775 library/integration Release tests
in 38 suites (three original ignores), four documentation tests (one original ignore), formatting
and strict all-target Release Clippy all pass.


## Requested text weight and physical font face

Native text declarations retain the requested family and weight. Fontdb's normal query selects
the available family/style/stretch/nearest weight. For a static font whose selected face has a
different weight, preparation passes that face's actual weight to Cosmic shaping; it does not
change Text properties, inherited declarations or computed-style readings. This fixes Cosmic's
default-family fallback skipping a loaded named static family at a missing exact weight (for
example, Consolas/600 incorrectly shaping Segoe UI instead of a Consolas face). There are no
font-name exceptions, synthetic registry faces, dependency forks, or geometry compensations.

Variable fonts retain their requested weight so the shaper can use the wght axis. A missing
family or unreadable/invalid selected font retains ordinary fallback behavior. Resolution is
part of typography preparation, not stable-frame rendering: it adds no per-frame font scan or
watcher. Exact-weight selections do not reopen font data.

Rich spans first inherit the authored defaults, then resolve each physical face independently.
A default static-family 600 resolved to 700 must not make a span switching to a variable family
inherit 700 instead of its authored 600. Ordinary property text, explicit plain buffer replacement
and password masks share the resolver. Standalone measurement resolves against its supplied
font system too. The synchronous set_buffer API reuses only the last prepared face weight when
font inputs are unchanged; dirty font declarations retain the existing preparation path. It must
not mark all typography dirty merely to resolve a weight: doing so erases manual spans added
after the replacement. mark_edited retains buffer content authority. Characters, span metadata,
selection and logical declarations are preserved. This adds one optional weight per Text, with no
per-frame work or new font registry.
Normal line metrics already use Fontdb's selected face and now agree with the actual glyph family.

The native buffer exposes resolved shaping attributes; use Text::get_font_weight or TextStyleReading
for declarations. This is a general font-selection root-cause fix over the official Cosmic API.
It does not add optical sizing/opsz support, and that separate browser-fidelity gap remains open.


### Independent physical layout roots

BuildContext::set_window_layout_root(surface, true) opts an actual surface into viewport layout
without changing logical Taffy ownership. It leaves the parent's physical flow/hidden walk, not its
event/lifetime/visibility ancestry. Native scene traversal enters matching window coordinates
before the surface's own presentation, including aliases, Motion and dynamic hosts. Custom manual
scene adapters use SceneCtx::layout_child_ctx. Generic #[portal] remains attached-layout by default.
Source popup positioning and physical-DOM accessibility still need separate integration evidence;
this seam alone does not prove complete document.body Portal fidelity. See
[the layout-root contract](window-layout-roots.md) for projection, scene, invalidation, candidate,
retirement and integration requirements.

### Owner-scoped child widths

Use StyleExt::default_width for a component's default sizing and StyleExt::width
for an explicit inline choice. Both may be live bindings. Clear the explicit
binding with StyleExt::clear_width to reveal the current default.
LayoutTree::set_owned_child_widths applies normal selector widths to chosen
descendants while preserving their height and other properties. Normal rules
yield to explicit widths, including explicit auto and active Motion width.
Existing fixed child size declarations retain priority over both. Each call
replaces that owner's size declarations, including a previous fixed-size rule.

This keeps container selector projection in the native layout transaction.
The previous fixed-size API projects both dimensions and cannot express the
width-only cascade that retained Field children require. Rules preserve the
latest underlying declarations while active and retire with reparenting,
candidate rollback, or unmount. The official Taffy engine receives the resolved
style through the existing layout update path.

### Owner-scoped child horizontal margins

Use `LayoutTree::set_owned_child_horizontal_margins` for container selector rules
that target specific descendants, including authored wrappers with no component
registration. The pair declares physical left and right sides independently.
Negative lengths and percentages are valid. Explicit widget margins, including zero
and auto, and active Motion margins take precedence on their own side. Clearing a
side's explicit binding lets the parent rule apply again. Unspecified sides and
vertical margins keep their original bindings.

An owner replaces its declarations in one validated operation. Overlapping
declarations preserve owner order per side. Reparenting, unmount, and failed
construction retire the old rules through the shared child-style transaction.
Component libraries resolve authored inline direction and source child membership
before submitting the physical declarations to Taffy.
