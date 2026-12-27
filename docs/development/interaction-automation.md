# Interaction, Automation, and Accessibility

Input semantics, deterministic UI automation, and native accessibility integration.

Gallery automation (`GFX_UI_AUTOMATION_TEST`, `GFX_UI_GALLERY_CAPTURE`, or
`GFX_UI_GALLERY_CASE=column-reorder`) does not open Devtools automatically. Inspect mode
consumes pointer input; attaching it during a component gesture can prevent the drag from
starting. Interactive Gallery launches still open Devtools. The focused column-reorder case
shares the full scenario's gesture and animation assertions. The row-reorder gesture
waits for source-extraction layout motion before snapshotting its destination. Reading
coordinates mid-animation races the next dispatched pointer event on faster or slower
backends and can place it outside the final row; this is an automation geometry barrier,
not a change to drag behavior.

See [macOS and Metal](macos-metal.md) for AppKit event mapping and the
`logical_size`, `resize_logical`, and `screenshot_logical` Retina APIs. Physical
resize/capture APIs retain their existing units. Native VoiceOver publication is
currently unavailable; internal semantic automation works on macOS.

## Events and Interaction

`BuildContext::keyboard_observer` opts an owner into a lazy window input source. Its disabled
initial handle shares pointer observers' revision, teardown and resource guarantees. Key input
arrives after focus availability validation and before shortcuts or raw handlers consume it;
native input/window cancellation is explicit. Observers never consume keys or synthesize clicks.
Motion tap enables only its focused owner's observer and uses the independent `KeyboardPress`
machine for Enter/repeat/up/blur. Space activation stays with the component. Upstream press supplies
default focusability and retains its added tabindex after cleanup, so native tap follows that rule
while retaining authored tab-stop and activation policy. Keyboard-only feedback creates no timer.

Optional Motion feedback registrations own individual `HandlerLease`s. Dropping one invalidates
that observer in existing immutable dispatch snapshots; pruning releases its callback while other
component registrations and their group scope remain alive. Group removal/window teardown still
invalidates all of that owner's old views. An observer pair must check both groups when recovering
from render-action reconfiguration. Ordinary handler groups retain constant-time callback counts
and allocate no optional lease state. This fixes feedback removal without retiring authored input.

Register events in `setup_events`, which requires `&mut BuildContext`:

```rust
fn setup_events(self: &mut Box<Self>, ctx: &mut BuildContext, args: Self::EventArgs<'_>) -> ... {
    self.bg.on_clicked(ctx, MouseButton::Left, move |event_ctx| {
        checked.set(!checked.get_val());
        event_ctx.request_redraw();
        Ok(())
    });
    Ok(())
}
```

### Conventions

The scene's mouse input vocabulary contains down, up, move and wheel events. Native boundary
crossings use the actual cursor position and the existing move/hit-test path to reconcile hover;
unused enter/leave tags must not create a silent scene-dispatch branch.

Native keyboard, IME, wheel, pointer, focus-cancellation, command and accessibility callback
failures return through `WindowEventVisitor` to the runner's event error policy. The visitor still
finishes accessibility synchronization requests and consumes a pending native-drag request before
returning a failure; a failed event cannot start that native modal loop. Do not log-and-continue or
discard an input `Result` inside the visitor. This fixes silently successful native dispatch.

Native callbacks that cannot return `Result` queue a `NativeFailure` with its original error chain.
Required native geometry/DPR and IME operations return errors to the event/frame boundary;
unavailable IMM contexts or not-ready composition data remain optional protocol states. Logical
caret/window coordinates use the checked scale, and `EventCtx` native geometry/IME helpers are
fallible. Resize automation waits only after a successful native application or accepted sizing
transaction, never after a failed OS call. Failed semantic publication also returns to the frame
caller after retiring the already-presented frame's timing and redraw epoch.

Typed drag events preserve genuinely absent target positions, but a failed target layout lookup
returns an error instead of an absent size. Motion hooks follow the same rule. A geometry failure
still retires the preview, active feedback, and auto-scroll, and notifies the source of failure;
cleanup errors remain inspectable alongside the original error. This repairs the error boundary
rather than attempting a drag against fabricated geometry.

- After mutating state, the framework usually marks dirty automatically; call `event_ctx.request_redraw()` when an immediate redraw is needed.
- Component-level events (e.g. `RadioEvents::on_select`) are exposed as optional callbacks via `EventArgs` to keep components reusable.
- Position-dependent logic uses `on_pos_update` plus `EventCtx::global_pos` / `local_pos`. A
  window-edge-constrained surface must also use `on_viewport_resize`: it runs post-layout whenever
  the logical client extent changes, even when the anchor's own geometry is unchanged. Write
  results to `x` / `y` state, not `inset_*` (see Layout → `x` / `y` vs `inset`).
- Responsive structure uses `on_viewport_resize_before_layout`. It receives the new extent before
  Taffy and may select compact/expanded state for that same transaction, but it must not depend on
  new committed element positions. Keep geometry clamping in the post-layout viewport hook.

- `DragStarted::start_x` / `start_y` and `modifiers` retain the matching primary-button press
  origin and modifier state. Use them for gestures whose transaction semantics are chosen at
  pointer-down, such as selection marquees; `x` / `y` remain the position where motion first
  crossed the drag threshold.
- `DragEnded::cancelled` distinguishes a real primary-button release from capture cancellation
  caused by focus loss, modal replacement, or automation reset. Transactional gestures must
  restore presentation state instead of committing when it is true; ordinary continuous controls
  may keep their last published value and use the event only for cleanup.

An application that can veto native window closure installs `AppRunner::on_close_requested`.
Returning `false` leaves the native window and its automation channel open; returning `true`
closes it through the ordinary `App::close_window_by_id` path. Callback errors also preserve the
window and are reported by the runner. Programmatic `Window::close` remains unconditional so an
application can close after its own custom confirmation flow without triggering a second prompt.

Interactive controls use semantic activation rather than duplicating raw mouse and keyboard
handlers. Register `on_activated` to receive primary-pointer clicks, Enter, and Space through one
callback. Space owns a press-to-release transaction: moving focus before release cancels activation
instead of transferring it to the newly focused control.
Active-descendant children such as non-editable Select and editable ComboBox options are the one
focus-policy exception: register `on_activated_preserving_focus`. It keeps pointer and native
accessibility activation but adds `FOCUS_PRESERVING` instead of `FOCUSABLE`, so pointer down cannot
blur and close the owning popup before the matching release, and the option does not enter Tab
traversal. It removes a `FOCUSABLE` policy installed earlier by custom row setup; registering an
ordinary `on_activated` later intentionally restores focusable activation. Do not combine ordinary
`on_activated` with `preserve_focus_on_pointer`; focusable wins over that standalone flag by design.
`on_mouse_up` is delivered to the component that received the matching press even when release
happens outside its bounds, so pressed visuals must be cleared there. During bubbling, `MouseUp.id`
is the current owner, while `press_target` remains the original press owner and
`released_over_target` reports whether release still hit that owner. Components that need complete
press/release transactions must use those routed fields instead of duplicating geometry tests.
Scene registration retains the element's shared interaction and bubbling flag cells, so changes
are immediately visible to event routing. Layout finalization must not collect a second list of
bubbling handles: that unused list previously allocated and cloned handles during every resize
before being discarded without any processing.
Bind availability with `Widget::set_enabled`; disabled widgets are excluded from pointer hit
routing, focus traversal, and activation. An explicit `PointerEvents::Auto` declaration can
retain a disabled surface's cursor geometry without enabling input or clicking through to an
ancestor. Its geometric ancestry still counts as inside an overlay for dismissal. Ordinary
hit queries retain the availability gate; Scene's native pointer query handles cursor-only
surfaces in the same painter-order pass. Custom hit implementations record availability with
`BoxHitTestResult::add_for_input`, as primitives and generated components do. Reactive controls own the corresponding
watch and update their interaction handle when availability changes. Tab and Shift+Tab traverse
enabled focusable widgets in layout order. `InteractionHandle::set_tab_stop(false)` excludes a
roving composite member from sequential traversal without disabling pointer/programmatic focus,
activation, or its accessible focusability. Tab from a focused non-tab-stop member continues from
its actual layout position; it never restarts the scope. If no sequential target remains, Tab clears
focus. This policy is independent of `set_focus_target`, availability, and event-handler lifetime.

Rounded `Rect` geometry has one normalization contract shared by background/border paint, clip
layers, opacity sample regions, default shadow geometry, focus borders, and hit testing. Negative
or non-finite fixed corner values are errors; oversized finite corners clamp independently to half
the shortest side. Explicit pill mode resolves all four corners to exactly half the shortest side.
Never rely on a renderer-only clamp: automation clicks and pointer routing must observe the same
resolved shape that is painted.
Per-corner Devtools overrides compose before validation. Only the effective fixed values are
validated; an explicit replacement is not an implicit repair of its original value. Unoverridden
pill corners resolve using the actual paint/clip size after pixel fitting, never a prior logical
measurement. Inspector snapshots continue to describe authored values.

`Widget::contains_point` and `Clippable::get_clip_region` return `errors::Result`. Invalid geometry
propagates through handwritten and generated component traversal instead of becoming a fabricated
miss or clip. Immutable `Shape` predicates remain boolean: the rounded hit rectangle is created
with `interaction::hit_test::rect::Rect::try_new` and keeps validated private geometry. Empty shapes
contain no points. Its distance calculation uses f64, preserving finite f32 extremes and rejecting
non-coordinate probes before SDF min/max could hide NaN. Icon and Svg use their real transformed
layout box and inherited clip; neither keeps the old unconditional hit implementation.

Paint validation, primitive pointer projection and clip regions share one affine-inverse contract:
forward coefficients, the nonzero determinant and the computed inverse must be finite. A small
nonzero determinant is not a singular transform, so no epsilon cutoff may hide small valid scales.
Invalid/unrepresentable transforms report `InvalidTransform` from drawing and fallible geometry
queries. Clip bounds remain half-open and are checked in f64 before narrowing coordinates to the
Shape API; otherwise an outside negative fraction can underflow onto the included zero edge. A
non-finite pointer coordinate never reaches a custom Shape predicate. Circle hit distances also
remain in f64 so squaring a finite small/large radius cannot create a rectangular hit area. These
are shared numeric contracts, rather than painter- or fixture-specific adjustments.

Finite collapsed presentation has no pointer or clip interior and is a valid empty draw, not an
invalid inverse request. The logical owner remains visible/focusable and keeps keyboard focus and
semantic ownership. Inherited rank loss is retained before affine composition so rotated rounded
products cannot create false text/caret hits. Pointer targets reconcile to a miss and recover when
the real transform regains area. Non-finite data remains an error. See [Motion](motion.md).

`Focused::related_target` is the previous native focus owner captured before replacement. A
visible-modality-only notification names the still-focused owner. It remains unchanged when the
event is retargeted to an ancestor and during reentrant focus requests: it is event provenance,
not a later query of mutable scene state. Render adapters compare it with the actual focused
owner to avoid treating a modality update as another focus transfer. Delayed focus-open policies
can then distinguish another enabled trigger from unrelated controls without guessing.

`Focused::focus_visible` distinguishes input modality: pointer focus is `false`, while Tab focus is
`true`. A focused control can receive `Focused` again when only that value changes, so handlers must
treat it as a focus-state notification rather than assuming every call follows a blur. Use
`Focused::is_focus_visible()` for keyboard-only affordances. `Toggle`, `Checkbox`, `Radio`,
`Slider`, `DropdownButton`, `Tabs`, and `TreeView` render a shared `FocusRingStyle`; pointer clicks
keep those rings hidden. Reactive disabling hides a ring immediately and restores it if the same
control remains keyboard-focused when re-enabled. For collections the ring follows the actual
focus owner, not the selected tab or activated tree node: Tab moves focus, while Enter or Space
performs activation. Arbitrary `Tabs` slots and `TreeView` rows expose availability through their
`InteractionHandle`; their dynamic rings poll that handle during layout, so disabling a pooled item
cannot leave a stale ring without requiring every item type to expose an enabled `StateCell`. Use
`FocusRingStyle::border_radius` when a control has asymmetric corners; invalid widths and radii are
sanitized to zero.

Use `EventCtx::request_focus(id)` for programmatic keyboard-visible focus. The request is committed
after the current event or render-hook transaction finishes, then emits the same `Blurred` /
`Focused` sequence as Tab navigation. Hidden, disabled, missing, detached, and non-focusable
targets are rejected. A retained Taffy node is live only when its ancestor chain reaches the
current UI root. Multiple requests in one transaction coalesce to the last target.
`request_clear_focus()` follows
the same deferred path. This keeps focus rings, input cleanup, Space activation capture, and user
callbacks synchronized without re-entering the callback that requested the change. Focus callbacks
may redirect focus and may base that decision on arbitrary application state, so a repeated
owner/request tuple is not itself proof of a cycle. The dispatcher allows up to 256 focus
transitions in one transaction; finite stateful chains settle normally, while callbacks that still
have not settled at that bound return an error instead of hanging the UI thread. If the originating
event, raw keyboard/IME handler, render hook, or focus callback fails, any request that has not yet
committed is discarded; it cannot leak into the next unrelated input or frame. Retryable render
attempts retain their request until the containing stabilization transaction succeeds or terminates.
After layout hooks settle, an observable request forms a barrier before scene recording, present,
or screenshot readback: focus callbacks run first and the same stabilization transaction retries.
Idempotent or unavailable requests do not form a barrier, so a persistent no-op request cannot
create a render loop.

Before dispatching raw keyboard or IME input, gfx_ui revalidates the retained focus owner against
the live hierarchy. If that element becomes detached, it or one of its ancestors becomes hidden, or
the element becomes disabled/non-focusable, the owner receives normal `Blurred` cleanup and the
current payload is discarded. A blur callback may focus another control, but that new owner starts
receiving input only from the next transaction; the key or IME payload that discovered stale focus
is never retargeted.

`BuildContext::focused_element()` and `SceneCtx::focused_element()` read the same committed focus
owner; querying either never dispatches pending requests. Deferred retained-row adapters must
compare that owner with the originating element before requesting replacement focus, so a newer
user focus move is not overwritten by a late collection commit.

`SemanticRole::Toolbar` maps directly to the platform Toolbar role and remains exposed without an
action or focus target. Composite keyboard policies are authored separately; the role does not
make the container clickable or focusable. This lets selected-value chip groups preserve native
assistive-technology navigation mode without pretending to be an ordinary Group.

Virtualized component internals can use `SceneCtx::request_focus(id, focus_visible)` after the
target has completed scene layout. The modality argument must come from the existing logical focus
owner so recycling does not manufacture a keyboard ring. `TreeView` stores focus by stable node ID:
if flattening rebinds that node to another pooled row, focus follows the node; if collapse removes
the node from the visible flat-row projection, or data removal removes it, normal blur cleanup runs
and focus is cleared. `VirtualTreeView` instead keeps one stable tree-root focus owner and publishes
the highlighted recycled row through active-descendant semantics, so viewport recycling can never
move keyboard focus onto a different logical node.

Focus transaction policy and its domain tests live in `scene/scene/focus.rs`; event bubbling and
pointer press/release ownership live separately in `scene/scene/event_dispatch.rs` and
`scene/scene/pointer.rs`. Pooled `Tabs` delegate ownership and deferred requests to
`TabFocusController`. Each `TreeView` pool entry is a `RowSlot` containing its row, guide, focus
ring, and binding, so adding or removing slot state cannot desynchronize parallel vectors.

`gfx_components::button::Button` is the reference control contract: its model accepts reactive
availability, its palette covers every visual state, and its activation callback is input-source
independent. New controls should follow the same state priority (`disabled` > `pressed` > `hover` >
resting) and keyboard semantics.

Pointer press/release and uncaptured move/wheel callbacks can change geometry while the pointer
remains stationary (for example, a Slider thumb follows a move or content scrolls underneath it).
Coalesce one pending hover refresh for that input transaction. Preserve primary drag capture's
hover policy until release; a remaining Right button alone does not own primary capture. After a successful frame commits layout and focus dispatch,
re-hit-test the actual painter/clip/portal/modal-aware path and emit only Hovered/HoveredOut. This
fixes stale hover at the input/geometry boundary; it must not synthesize MouseMove, Dragging,
activation or press/release events, change capture ownership, or re-hit-test on unrelated market
and animation frames. Failed/deferred frames retain the pending refresh; input cancellation
clears it. Repeated refresh against the same hit path is idempotent.

### Window pointer observation

`BuildContext::pointer_observer(owner, callback)` observes only real moves after normal target
and deferred focus dispatch. `WindowPointer` borrows the actual frontmost hit, tree ancestry,
position and `buttons` slice; moving does not allocate a button collection. It creates no hit
surface. Failed hit geometry propagates its error instead of notifying a move against stale
geometry from the previous input.

`pointer_button_observer(owner, callback)` observes global held-button transitions, including
presses/releases on blank space. Its `PointerButtonEvent` contains event-time geometry and the
post-transition held-button snapshot. `Pressed { first: true }` starts the mouse pointer;
`Released { last: true }` ends it. Releasing Left while Right is held does not end that transaction.
Standard and `Other` buttons follow the same rules; duplicate downs and unmatched ups create no
transition. `Cancelled { button: Some(_) }` retires one button; `None` retires the whole observed
state on focus/capture loss or reset. Cancellation never becomes a real final release. Ordinary
routed mouse events and their press-owner semantics remain unchanged.

Both handles start disabled, use the same copied-dispatch revision protection, and retire
callback resources with the owner/window even if external code retains a handle. Button cleanup
can reach live hidden/disabled owners; unmounted owners cannot receive it. Independent observers
and queued button snapshots still drain when another observer or raw/focus callback fails.
Physical cleanup is a dispatch barrier before paint/capture even when there is no routed press
owner or pending focus event. Its drain does not consume the 256-step focus/activation budget.
These are input-transaction fixes, not component-local multi-button tracking workarounds.

### Commands and shortcuts

Use `gfx_ui::Command` when one application action is exposed from more than one surface. A command
owns one reactive label, enabled state, optional checked state, discovery keywords, zero or more
`Shortcut` values, and a handler. `Command::shortcut` and `Command::shortcuts` append equivalent
gestures while removing duplicates; presentation controls show the first gesture as the primary
shortcut.
`with_label_state`, `with_enabled_state`, and `with_checked_state` attach application-owned state
without a synchronization callback.
Buttons, ActionMenu rows, keyboard routing, programmatic invocation, and `UiAutomation` invoke that
handler instead of copying the action or availability state.

Page commands can opt out of keyboard dispatch while a text field or editable combo box owns
focus with `allow_shortcuts_in_text_inputs(false)`. The focused semantic ancestry is checked before
the key transaction is consumed, so text entry still reaches its editor. This policy affects only
keyboard shortcuts; explicit controls, command automation and programmatic invocation retain their
normal availability. Modal boundaries still apply independently.

Register a command once at the containing layout scope with
`widget.register_command(ctx, &command)`. Do not register it separately from every control that
shows the command. Resolution walks from the focused element toward its nearest registered
ancestor; a disabled local command falls back to the next enabled ancestor. The active modal focus
scope is a hard boundary, so a window-root command cannot execute through a dialog unless the
dialog also registers it. Two different commands cannot own the same shortcut at the same scope;
setup reports that conflict instead of depending on registration order. Plain Tab and Shift+Tab
are reserved for focus navigation and registration rejects them; modified gestures such as
Ctrl+Tab remain available to Commands.
Command registration is event behavior: `drop_events` removes commands owned by the same element,
so a dynamically rebound widget can install a new definition without retaining stale shortcuts.

Shortcuts match one exact logical or physical key plus exact modifiers, on non-repeating key-down
only. If a platform key event matches distinct logical and physical bindings in the same scope,
the logical binding wins deterministically; physical bindings remain the fallback for layouts whose
logical key differs. After owning key-down, command routing also owns repeat and release so focused
raw handlers never receive a partial key transaction. When the platform supplies a physical key
code, that press identity owns the transaction even if releasing a modifier changes the key-up
event's logical character (for example `Shift+1` changing from `!` to `1`). Logical identity is the
fallback only when no physical code is available. A fresh non-repeat press retires a stale
transaction whose release was lost while the window did not own input. Concurrently held command keys retain
independent transactions; pressing a second shortcut cannot expose the first shortcut's release to
the newly focused raw input owner. Native window focus loss cancels every owned pointer, keyboard,
and shortcut transaction and clears retained modifiers; input resumed after refocus therefore
cannot be consumed by a key transaction from the previous focus session. Logical character
shortcuts are case-normalized by constructors and deserialization, so persisted profiles cannot
bypass the same matching and deduplication invariants. `UiAutomation::invoke_command` resolves by
`CommandId` through the same focus/modal route without synthesizing a platform chord. Event
callbacks use `EventCtx::invoke_command(id)` for the same routed lookup without retaining a concrete
`Command`; nested invocation still respects the currently active modal boundary and disabled local
commands fall back to an enabled ancestor. Focus requests made by a nested command remain part of
the surrounding event transaction. A checkable command toggles before its handler so the handler
sees the requested state, but restores the prior checked value if the handler fails. This command
layer centralizes application action semantics; it is not a workaround for platform keyboard input.

`ModifiersState::ALT_GRAPH` is a layout modifier, not an application `Ctrl+Alt` chord. On Windows,
the native backend collapses the operating system's synthetic Ctrl + right-Alt implementation into
that one logical modifier before command or raw-key routing. Character controls must ignore the
preceding identity event and consume the later committed text event, so entering layout characters
such as `@` or `€` cannot invoke Ctrl+Alt shortcuts or emit terminal control bytes.

`Command` shortcut values are application defaults. Each window owns a `Keymap` of explicit user
overrides keyed by stable `CommandId`; use `BuildContext::keymap()` during setup or
`EventCtx::keymap()` during interaction to `set`, `unbind`, or `reset` bindings. An absent override
uses each scoped command definition's defaults, while an empty override intentionally leaves the
command without a shortcut. Mutations validate the complete affected scope before committing:
reserved Tab navigation and same-scope conflicts return an error without changing the previous
binding. Overrides apply to every scoped definition with that ID, request a redraw, and immediately
drive shortcut routing.

Persist overrides as a versioned `KeymapProfile`, never by serializing Command definitions.
`Keymap::profile()` returns entries in stable CommandId order and preserves an explicit unbind as
an empty shortcut list. `Keymap::apply_profile()` validates version, duplicate command entries,
reserved focus navigation, and every same-scope conflict before replacing any override; invalid
or partially incompatible input leaves the prior keymap unchanged. Unknown command IDs remain in
the profile so temporarily unavailable application/plugin commands do not lose their settings.

A focused control may temporarily call `InteractionHandle::set_key_capture(true)` when its job is
to interpret raw keys rather than activate commands, navigate focus, or dismiss a modal. Capture
has priority over those framework routes but never bypasses focus availability validation. It is
transactional control state: clear it on key release, cancellation, blur, disabled/hidden focus
cleanup, and pooled-row identity changes. Do not use key capture as a permanent global shortcut
layer; ordinary application actions continue to use Command routing.

Discovery surfaces must enumerate commands through `EventCtx::command_catalog()` before changing
focus or activating another modal scope. The returned `CommandCatalog` uses the same focused-owner,
modal-boundary, owner-availability, and duplicate-ID fallback rules as invocation. Disabled
commands remain in the snapshot for presentation, but when a disabled local definition shadows an
enabled ancestor with the same ID, the catalog contains the enabled ancestor because that is what
ID invocation executes. `Command::keywords` adds discovery-only search terms; stable command IDs,
labels, and keywords are metadata, not parallel action handlers.
Each `CommandCatalogEntry` pairs the retained command definition with the shortcuts effective in
that window snapshot. Presentation surfaces must read shortcuts from the entry, not from
`Command::shortcut_bindings()`, which intentionally remains the immutable application default.
The public `CommandCatalog::from_entries` and `from_commands` constructors enforce the same unique
CommandId projection: first position determines presentation order, while a later enabled
definition replaces an earlier disabled definition for that ID.

`gfx_components::CommandPalette` is the product discovery surface. The application registers the
ordinary command and shortcut that call `CommandPaletteController::open`; the component must not
reserve a hidden global shortcut. `open` snapshots the catalog before the palette modal changes the
focus route. Search filters label, ID, and keywords, keeps disabled results visible, and presents
live label, enabled, checked, and window-effective primary-shortcut state. Activation invokes the retained command
snapshot directly because resolving its ID after modal activation would correctly stop at the new
modal boundary. The palette closes only after successful invocation. Arrow/Home/End navigation
skips disabled results, Enter invokes the highlighted command, Escape follows Modal dismissal, and
pooled rows read their current `VirtualListRowBinding` at dispatch time.
Palette and KeybindingEditor searches keep catalog order for equal metadata scores using stable
sorting; they do not maintain a second ordinal solely to restate that order.

Button hover, press, and focus feedback are configured independently with the first-class
`gfx_ui::MotionPolicy`. Each value is stored as `Option<MotionPolicy>`: `None` omits that
feedback and its dedicated hooks, `Instant` updates the visual state without allocating an
animation, and `Animated(duration)` uses the animation manager. Builder methods accept either a
transition or `None`.

Component implementations should use the shared `VisualProgress` driver rather than building
duplicate 0..1 animations; Button and `WindowTitleBar` intentionally share this path. Toggle
checked-state motion, tab-indicator movement, tree expansion, and dropdown opening use
`MotionPolicy` directly: `Instant` applies the endpoint synchronously, while
`Animated(Duration::ZERO)` normalizes to the same allocation-free path.
Callback-safe controllers that must reset or retarget outside an `EventCtx` use a retained
`NumberMotion`; they must not synthesize input events. `ItemFeedback` and `StarToggle`
share this path so hidden, disabled, and pooled-rebind cleanup can synchronously settle stale
progress.

Checked appearance in Checkbox and StarToggle is model state rather than optional pointer feedback.
Their `checked` event configuration uses `MotionPolicy` directly: `Instant` settles the accepted
boolean without an animation, and `Animated` retains the transition. An omitted checked visual
cannot represent the component's public state and is not a supported configuration.

`SplitPane` exposes its divider as `SemanticRole::Splitter` with an explicit visual orientation and
a writable normalized numeric range. Side-by-side panes publish a vertical splitter; stacked panes
publish a horizontal splitter. Automation `set_value`, arrow/Page/Home/End keyboard input, and
application controller animation all resolve through the same split constraints. Automation that
observes the final animated layout must call `wait_until_idle`; real divider drags deliberately
bypass animation so the pane boundary remains attached to the pointer.

Binding direction changes preserve the currently displayed value. Playing backward at the
initial endpoint is a visual no-op and cancels any delayed forward transition still queued there;
playing backward from a completed forward transition begins at the final endpoint without exposing
an initial-value frame. This endpoint contract prevents inactive press feedback and completed hover
feedback from flashing during hover-out.

`VisualProgress` automatically cancels and resets component feedback when effective visibility
becomes false. Hidden nodes do not advance animation callbacks, so leaving a reverse transition
running after its owner closes would keep automation non-idle forever and restore stale visual
progress on the next open. Component-specific visibility hooks only clear their additional logical
owners, such as an option row's pointer-highlight ownership.

`Toggle`, `Checkbox`, and `Radio` use semantic activation, so primary-pointer clicks, Enter, and
Space share one change callback. Binary controls toggle once per activation; activating an already
selected radio is an idempotent no-op. `DropdownButton` follows the same activation and availability
contract. Dropdown row keyboard policy remains application-defined because static and virtualized
panels accept arbitrary row widgets.

`ActionMenu` supplies the keyboard policy that raw Dropdown deliberately omits. ArrowUp/ArrowDown
wrap through enabled non-separator items, Home/End select an endpoint, ArrowRight opens a submenu,
and ArrowLeft closes the current menu. Keyboard or accessibility trigger activation focuses the
first operable item; pointer activation leaves pointer focus behavior unchanged. Check items toggle,
radio items sharing one selection state are mutually exclusive, and ordinary item activation closes
the complete nested menu chain only after the application callback succeeds. A failed check/radio
callback restores its previous state and leaves the menu open; Command rows use the Command
transaction's equivalent checked-state rollback. ArrowLeft closes only the current submenu and
restores focus to its opener. Expanding a submenu does not invoke the menu's application action
callback.
`ActionMenuRows::command` binds the row's live label, shortcut text, availability, checked
indicator, and activation to one `Command`. Command rows do not also call the menu's legacy
index-based `on_activate` callback.

`ContextMenu` reuses ActionMenu rows and command activation. Secondary-pointer down opens at the
pointer and focuses the first enabled item; the ContextMenu key and Shift+F10 open below the focused
target. Reopening an already-visible menu updates its point immediately. The point remains in
window coordinates and is re-clamped on viewport resize. Escape, outside pointer dismissal, item
activation, focus restoration, disabled-item skipping, and nested submenu behavior use the same
ActionMenu/Scene paths.

Applications can own one `gfx_ui::history::History` per document or editing scope. It records
reversible diffs with bounded entries, explicit groups and per-gesture merge keys. Its Undo/Redo
commands bind live labels and availability to Button/ActionMenu models and register through the
existing focus route. See [application history](application-history.md) for callback contracts,
failure recovery and the distinction between executing and recording an already applied edit.
The native `history` example verifies application and Input histories in the same window.

Text `Input` registers `edit.undo`, `edit.redo`, `edit.cut`, `edit.copy`, `edit.paste`, and
`edit.select_all` at its own focus scope. Native editing keys, platform-primary shortcuts,
`UiAutomation::invoke_command`, and controls bound through `Input::edit_commands()` use the same
editing operations. Undo history stores both text and selection snapshots, is bounded to 100
entries, clears its redo branch after a new edit, and is reset by application-owned value
replacement so it cannot restore stale model content. IME commits are one history transaction.
An explicit edit Command or native Undo/Redo/Cut/Copy/Paste key supersedes and clears unfinished
IME preedit even when the edit is a no-op. The event path must cancel the native composition too;
clearing component state alone can hide preedit while allowing a late platform commit. Ordinary raw
text keys still wait for IME commit.
Disabling the Input also disables every exposed edit Command, including a
command invoked directly by an external Button after focus has moved. Command-availability
observers may synchronously invoke another edit: nested refresh owns the newest snapshot, and an
older refresh must not overwrite it after the callback returns.
Standalone reactive editors use `Input::bind_enabled`, which updates the interaction handle and
Input-owned edit commands through one binding. Composite editors may use the same underlying
contract internally, but must not publish a partially disabled state.
Input-based composites such as ComboBox must bind their component availability to the embedded
Input's edit commands as well as its interaction handle; disabling only hit testing leaves direct
command presentation and invocation inconsistent.
Input owns the `Text` pointer cursor. Gaining focus and every pointer or keyboard editing gesture
restart the window-owned caret blink timer, so focus transferred from another control cannot inherit
a hidden caret phase. Composite editors that appear beneath the current pointer must additionally
set the native cursor during activation because their static cursor was absent from that event's hit
test. A single Input press collapses the selection at its text hit; nearby presses within 500 ms use
the standard sequence: double press selects the Unicode word-bound segment and triple press selects
the logical line. `edit.select_all` remains the explicit complete-value operation. A composite
control's gesture that makes an Input visible is not counted as a press inside that Input.
Keyboard, IME, command, semantic-value, and application-owned content transactions reset a pending
pointer click sequence before changing selection or text, so an intervening edit can never promote
the next independent press to a double or triple press.
During a captured Input selection drag, entering either horizontal edge zone starts the shared core
`EdgeAutoScroll` animation against the padded content viewport. The animation retains the latest
window-coordinate pointer, so scrolling continues without another mouse-move event. Input consumes
each animation tick only after positioning the translated Text, then re-runs Text-owned hit testing
at that pointer; the selected range therefore advances through newly revealed glyphs. MouseUp,
cancelled DragEnded, blur, disable, hidden layout, semantic value replacement, and teardown all stop
the runtime without clearing the retained selection or resetting the authored scroll offset.
`EdgeAutoScroll::build` and `DragAutoScroll::new` take a callback returning `anyhow::Result<()>`.
A failed scroll callback leaves the sample time and pending tick uncommitted and reports its
actual error through an owner-scoped frame reporter. A successful retry clears that reporter;
teardown retires it with the animation callback. This fixes error loss at the animation boundary,
including Input, DataGrid and virtual-list reorder scrolling, without a silent callback adapter.
Auto-scroll options carry valid private numerical fields: `edge_extent(...)` and `max_speed(...)`
return `Result<Self>` and reject bad configuration before construction/registration. Valid subpixel
edge extents are preserved, and zero speed explicitly disables motion. Construction and target
registration remain infallible because they consume that validated configuration. Live `update`
returns the real query/geometry error and cancels motion on failure; a genuinely unpublished area
remains inactive. Velocity uses the actual positive half-extent in f64 rather than an epsilon
replacement. Input reads this live geometry before committing IME cancellation or selection changes,
and a drag/drop failure follows the existing failure-total session cleanup. These fix the source
error boundary and mutation ordering rather than adding a temporary error adapter.
The reporter belongs to the active auto-scroll operation: stopping/cancelling or starting a new
operation clears its old failure. A reusable animation template must not keep a cancelled
operation's error alive until widget destruction. Late inactive samples remain inert.

Standalone read-only `Text` opts into the same selection engine with `text.selectable(ctx)` during
event setup. Pointer press and drag update the Text-owned range, double press selects the Unicode
word-bound segment, triple press selects the logical line, and the focused Text owns scoped
`edit.copy` / `edit.select_all` shortcuts.
NumericField validation messages and KeybindingEditor save/conflict diagnostics enable this
read-only Text behavior during their event setup. Diagnostic selection remains available when
editing a numeric field is disabled; copying cannot mutate its draft or committed value.
`Text::selected_text()` and `Text::selection_handle()` expose the same UTF-8-safe range used for
paint and clipboard output; controls must not recreate selection rectangles from layout runs.
Applications may add editor-style separator characters through
`Text::additional_word_separators`; those characters subdivide only the default Unicode segment,
and pressing a separator selects that character alone. `Text::word_selection_rule` is the complete
override seam for language-aware, regex-backed, or domain-specific selection. An override returning
`None` keeps the caret collapsed, while a nonempty result must contain the hit UTF-8 character and
use valid character boundaries. Invalid override ranges safely fall back to the Unicode rule.
Additional separators remain configured but do not alter an installed override.

An Input retains its selection when focus moves away but paints it only while focused. This lets an
explicitly bound Edit button or ActionMenu row receive focus before invoking Cut or Copy without
destroying the target range. Such controls intentionally keep their Input-specific command enabled;
keyboard and ID-based command routing remain scoped to the currently focused Input through the
command registry.

`ComboBox` keeps focus in its editable Input while the popup is open. Typing and IME commits filter
rows, ArrowUp/ArrowDown update highlighted state, and non-repeating Enter commits the highlighted
enabled visible option. Pointer option presses preserve Input focus so a visibility change cannot
invalidate the matching release. Selection writes the Input value and selected index before calling
the application callback, and resets the Input caret to the committed value's end so a shorter
selection cannot retain an invalid cursor from the filter query. Editing again clears the previous
selected option. Tab remains the global focus traversal key and blur closes the popup.
Pointer hover updates the same highlighted index used by Arrow navigation, including for custom row
types. The standard row animates pointer hover and press, while keyboard or programmatic highlight
uses the highlighted endpoint immediately; moving the pointer must not leave active-descendant and
the visible highlighted row out of sync. Pointer hover never changes the dropdown scroll offset;
only navigation/restoration that must expose a logical target performs scroll-to-item.
Scrollbar thumbs are non-focusable, focus-preserving drag surfaces. Pressing or dragging one must
not blur an editable input or a Select trigger, and therefore must not close its owning popup.
Dropdown hover-only scrollbars use the same ScrollArea lifecycle as other scrolling surfaces.
Pointer reveal belongs to the complete clipped viewport, including content and scrollbar chrome;
only leaving that complete area begins the delayed hide. Wheel activity uses the same delayed
reveal and hide transition. ScrollArea owns input routing;
Dropdown, Select, ComboBox, and ActionMenu must not install another scroll target or reproduce its
sensitivity and offset algorithm. A short wheel-idle boundary is required because platform wheel
messages do not always provide an end phase. Repeated wheel messages reschedule the idle/hide
deadline without restarting a pending show delay.
Zero paint alpha must not remove thumb geometry or its hit-test region. A configured show or hide
delay is animation-manager work, so `wait_until_idle` includes the delay and fade. Pointer exit
cancels a reveal still inside its show delay. Closing or hiding the panel cancels all scrollbar
motion at the visibility boundary so an animation owned by an invisible node cannot keep the
window permanently non-idle.
ComboBox exposes `EditableComboBox`/`ListBox`/`ListBoxOption` semantic roles; ActionMenu exposes
menu, menu-item, menu-checkbox, and menu-radio roles.
The focused ComboBox publishes its highlighted option through reactive
`semantic_active_descendant`; snapshots discard targets that are not currently exposed semantic
descendants of that composite control. Decorative menu separators call
`exclude_from_semantics()`, which excludes the complete decorative subtree even if its reusable row
setup attached a name or interaction handler.

`ListBox<Row>` keeps keyboard focus on its semantic `ListBox` root and publishes the highlighted
enabled row as its active descendant. Pointer hover and bounded Arrow/Home/End/Page/typeahead navigation
move that highlight; only pointer activation, Enter, or non-repeating Space changes selection.
Single selection replaces the previous index. Multiple selection toggles the activated index and
supports Ctrl+A over visible, enabled rows. Rows use focus-preserving activation and pointer-down
requests focus for the root, so clicking an option cannot move Tab focus into an active-descendant
row. ListBox-owned mutations normalize selected indices to sorted, unique, available in-range
values.
Typeahead state belongs to one interaction session: ListBox clears it on blur, and transient
selection controls clear it when their popup closes, even when the configured timeout has not
elapsed.
Standard ListBox option presentation is bound only after the caller finishes assembling the item
vector. Sorting or reordering descriptors must therefore move label, availability, typeahead text,
highlight state, and multi-selection state together instead of retaining a construction-time
index.

`VirtualListBox` preserves the same interaction contract over recycled rows. Focus and selection
are logical indices, while active-descendant resolves that index to a currently materialized row.
Its public component ID is the viewport focus owner and publishes both the live logical item
count and `scroll_to_index`; callers never need an internal pooled-content ID.
Wheel, semantic-delta and index scrolling schedule a hover refresh against the committed scene.
This keeps a stationary pointer on the newly exposed content even when pooling preserves row IDs;
it does not synthesize pointer movement or drag samples. Keyboard reveal does not request it, so
navigation retains its own highlight ownership.
Pointer activation records the logical index at mouse-down and accepts the later activation only if
the slot still represents that index; wheel scrolling between press and release cannot select the
new item recycled into the same widget. Accessibility activation intentionally reads the current
binding because it has no pointer press transaction. Data shrink or replacement normalizes
selection and clears an unavailable highlight, and keyboard navigation queries the shared fixed or
variable extent index to scroll the logical item into view before semantics exposes its new pooled
row. Focus and keyboard reveal retain a logical request until current source extents, row
measurements and the owning ScrollArea viewport are committed; they must never calculate their
final offset against the previous layout. A collapsed/unpublished viewport preserves the intent.
Removing the source item, replacing its selection model/events, or transferring highlight ownership
cancels it. A completed reveal is consumed once, so subsequent ordinary scrolling stays independent.
Source remapping snapshots the old highlight before publishing selection: application observers
already publish highlights in the new source coordinates and must not be remapped again.
Page navigation waits for current extents, and uses the number of real rows intersecting the viewport rather than a
fixed-height estimate. Hover ownership also follows a
rebound pool slot: wheel scrolling can change its logical index without producing another native
`Hovered` event because the physical element ID is unchanged. The binding watcher migrates the
highlight only while the pointer still owns the value it published; keyboard or application
highlight changes take ownership and must not be overwritten by a later row rebind.

The DataGrid native example parses `GFX_UI_DATA_GRID_HEIGHT_MODE` once at startup and shares that mode
between the visual model and automation. An absent variable selects precomputed heights; explicit
values must be `fixed`, `precomputed` or `measured`. Unknown or non-Unicode values fail startup.

`DataGrid` exposes `Grid`, `Row`, `ColumnHeader`, and `GridCell` semantic roles. Its root publishes
the complete logical row count and handles `scroll_to_index`, while only viewport rows appear as
semantic children. Without a cell-selection model, row activation and Arrow/Home/End/Page
navigation reuse VirtualListBox policy unless an editable column opts into internal cell mode, and
selection callbacks map view indices back to source
indices so sorting cannot change product identity. With `DataGridModel::cell_selection`, the grid
owns Arrow, Home/End, Ctrl/Cmd+Home/End, Page, Shift-range, Ctrl/Cmd+A, and Ctrl/Cmd+C behavior
while Enter and Space retain row activation. Focus remains on the virtualized body and
active-descendant resolves to the currently live `GridCell`; dual-axis ensure-visible runs before
the next semantic snapshot. Pointer cell selection does not implicitly select its row; automation
therefore uses ordinary cell clicks and keyboard input
rather than a parallel grid API. Column headers use semantic activation for the
ascending/descending/unsorted cycle.
Body-cell pointer drags extend the rectangular selection through the same stable source-row and
logical-column model. Range lookup uses the virtual extent index and column window, so crossing a
pool-recycling boundary cannot transfer the anchor to a different item. Each drag sample reads its
committed viewport before changing scroll or selection. Failed live layout reads propagate through
the event transaction; unavailable scene geometry, an inactive drag, and an empty viewport perform
no range update. Invalid coordinates are rejected before either scroll axis is changed. This fixes
the former zero-width recovery and partial mutation at their shared input boundary.
`DataGridCellEditor`
columns reuse one grid-owned semantic TextField: F2 or same-cell double click starts editing,
Enter/Shift+Enter commit and move vertically, Tab/Shift+Tab commit and traverse editable cells in
visual row-major order, and Escape cancels. The focused composite Input marks Tab as captured so
window focus traversal cannot consume it; ordinary Input and every other focus target retain normal
Tab navigation. Validation/commit rejection keeps the editor focused. Editor
commit receives the source index even while the grid is sorted. Editor teardown on scroll, sort,
column reorder, source invalidation, or external selection movement prevents a pooled cell's old
geometry from becoming an editing target.
DataGrid coordinate headers expose native `RowHeader` semantics for row `0` and body row numbers;
column letters remain separate activatable drag handles above the sortable product headers.
UiAction regressions must start row reorder gestures inside the fixed row-number gutter and column
reorder gestures inside the letter band. Whole-row and whole-column selection must not scroll to a
far range endpoint, because coordinate-header activation does not target that endpoint.
A row gutter exposes `RowResize` and move wording only when row reordering is configured; a
non-editable row-only grid does not expose column-letter selection activation backed by an
otherwise unused internal cell-selection state.
For the native accessibility adapter, a Grid's logical item count is emitted as `row_count`, not
the list-only `size_of_set` property.
Application-owned sort state is canonicalized against the installed columns before header binding
and after every external update. A missing or non-sortable target becomes unsorted so the indicator,
public state, and row permutation cannot disagree.
Sortable headers also publish keyboard-visible focus feedback. Sorting resets the transient
view-index highlight because retaining it would transfer active-descendant ownership to a different
source row; source-index selection remains unchanged.
Non-sortable headers install no pointer press or activation hooks, because those hooks themselves
publish clickable interaction flags; a passive `ColumnHeader` must remain non-clickable.

`DataGridEvents::row_enabled` is re-evaluated when the items state invalidates. Its result must be
written to the pooled row's real interaction flag as well as the selection policy, so automation,
native accessibility, pointer dispatch, and disabled foreground paint agree. Rebinding a pool slot
also clears press feedback owned by its previous logical row. Disabling the same logical row clears
press as well: its slot may not rebind, and a later re-enable must not resurrect an obsolete gesture.

Each column resize hit target has the stable automation ID `<column-id>-column-resize`. Resize must
use `Dragging::total_dx`, which includes movement before the platform drag threshold; subtracting
the `DragStarted` coordinate loses that initial distance. Header cells, pooled body cells, and total
horizontal content width must all settle in the same awaited drag transaction. The DataGrid example
asserts all three through `UiAutomation`. It also guards horizontal wheel bubbling, native disabled
row semantics, and the visible row/cell pool bound.
Row-drag automation must inspect the live overlay rather than only the landing result: its cell text
is clipped to the row strip, and its top and partial trailing edges remain outlined until landing
motion releases the frontmost preview.

`Tabs` slots and `TreeView` rows are semantic controls. Tab reaches each visible item, and a
primary-pointer click, Enter, or Space selects or expands it through the same activation path.
`VirtualTreeView` has one Tab stop on its stable root; Up/Down/Home/End move the active descendant,
Left/Right traverse or collapse/expand hierarchy, and Enter/Space activates the highlighted node
without making the semantic Tree container invokable. Recycled pointer rows validate that press and
release still resolve to the same logical index before activating.
Within `Tabs`, Left/Right wrap focus in visual order and Home/End move to the first or last available
slot. Arrow navigation skips disabled or hidden slots and leaves selection unchanged until Enter or
Space activates the focused slot.
Both pointer activation and external `selected_index` writes retarget the same indicator motion
from its currently sampled x/width. The retained indicator uses the actual finite zero x-scale at
the hidden zero-width endpoint; native empty-presentation handling preserves its logical owner.

`SegmentedControl` has one focusable group root and semantic radio-button children. Pointer-down on
a child requests non-focus-visible focus on that root, so immediate Arrow navigation works without
painting keyboard focus chrome. Left/Right and Up/Down immediately move exclusive
selection with wrapping, Home/End choose the first or last available item, and every movement skips
disabled items. Pointer and keyboard activation share the state-first/rollback mutation path;
external item or selection writes normalize silently and must not invoke `on_change`. Automation
targets the group by its application ID and individual choices by their model-provided accessible
names and checked state.

`Filter` keeps that radio-group interaction for inline choices and delegates additional choices to
standard `ActionMenu` radio rows. The overflow therefore inherits Arrow/Home/End navigation,
disabled-row skipping, focus restoration, portal placement, and Escape dismissal; do not install a
second menu handler in an application wrapper. Both paths publish the original source index through
one state-first/rollback transaction. Give the Filter root an application automation ID, query
choices by their accessible labels and checked state, and query the overflow trigger by the
`overflow_accessible_name` supplied to `FilterModel` when the default name is not specific enough.

`EventCtx::request_focus_with_visibility(id, false)` is the composite-control pointer path. Use it
only when pointer interaction must establish a keyboard owner while suppressing keyboard-only focus
chrome; ordinary keyboard and accessibility navigation continue to use `request_focus(id)`.

`Pagination` Previous/Next buttons use ordinary button keyboard semantics. A boundary action emits
nothing. In known-total mode, an allowed action changes the externally shared page state before
`on_page_change`; callback failure restores the exact previous page. In cursor mode, an allowed
action reports the adjacent requested page without changing the provider-owned `PaginationWindow`.
The provider must publish a loading window before work begins and a ready window only after it has
accepted the returned rows and cursor capabilities. A loading window disables both actions.
`StarToggle` follows the state-first/rollback contract for `on_change`.

`Slider` owns one normalized state path for pointer, drag, and keyboard input. Bind it with
`SliderModel::new(&progress)` and optionally `.enabled(&enabled)`. Tab focuses the slider, Arrow keys
adjust it, Home/End select the bounds, and key repeat is intentionally accepted for continuous
adjustment.

### Modal focus scopes

`gfx_components::Modal` owns its `open` state and must be wired with `ModalEvents`. Its visibility
hook activates a Scene focus scope after layout, when descendant availability is authoritative.
Opening captures both the previous focus owner and its `focus_visible` modality, then focuses the
configured initial target or the first enabled focusable descendant. Closing restores the captured
owner and modality; nested modals unwind in LIFO order. A removed or unavailable restore target is
resolved at dispatch time, then falls back to the newly active scope's configured initial target or
first enabled focusable descendant. Hook maps do not define callback order, so scope nesting is
derived from layout-tree ancestry; removing an outer scope before its descendant transfers the
restore chain to that descendant. Each scope retains its configured initial target so it receives
the intended focus if an inner scope was observed first and the outer scope only becomes active
after that inner closes.

The top visible scope is a hard interaction boundary. Tab and Shift+Tab wrap inside it,
programmatic focus outside it is rejected, pointer targets outside it are ignored, and semantic
snapshots expose only its subtree. This is the root interaction fix that makes background controls
inert for pointer, automation, and native accessibility at the same time; do not reproduce it with
per-page disabled states. Escape dispatches `DismissRequested` only to an opted-in top scope and is
consumed for the complete key transaction. Backdrop dismissal uses the modal scrim without moving
focus before the close transaction. Modal content is a pointer boundary, and dismissal uses the
normal transform-aware scene hit route rather than an axis-aligned layout-bounds approximation.
Changing the active scope invalidates pointer presses captured in the previous scope generation.
Their next move or release emits only matching cleanup (`MouseUp` and, when needed, `DragEnded`),
so a background press cannot start, resume, or activate after a modal transition. The transition
also immediately retires the previous hit domain's hover owners and cursor, even when no subsequent
`MouseMove` occurs. Those `HoveredOut` callbacks and the focus move form one deferred render barrier:
they run after the current handler but before scene recording, presentation, or screenshot readback.

Modal roots publish `SemanticRole::Dialog` plus `semantic_modal(true)`. The latter maps to the
native AccessKit modal property. Applications must provide an accessible name and should select an
initial focus target that explains or completes the dialog's primary task.

### Non-modal dismiss scopes

Popover and dropdown panels use Scene dismiss scopes, not modal focus scopes. A dismiss scope stores
only its static tree root and policy: it does not own a widget, erase its type, trap Tab, filter the
semantic tree, or block ordinary background interaction. Popover registers its neutral wrapper as
the scope root so both the trigger and sibling portal panel belong to the scope without altering a
composite trigger's internal children. The top live nested scope receives Escape or an outside
pointer press first. Nesting is derived from layout-tree ancestry because visibility hook order is
not stable. A top scope that opts out of a dismissal source shields outer scopes from that source
rather than dismissing through it.

An editable composite that keeps focus on its Input may call `attach_panel_to_trigger` from its
`setup_events` implementation. That late composition intentionally replaces the default sibling
relationship after the component macro has installed it, making the visible ListBox options real
semantic descendants for `active_descendant`. Calling it from `WidgetInit` is too early and the
default hierarchy will overwrite that relationship.

A manual Popover anchor is geometry only. It must be excluded from semantics and must not register
activation; the owner opens, moves, and closes the panel through `PopoverController`. Tooltip
owners instead call `TooltipController` with an element or window-coordinate point; no structural
trigger or activation semantics are created. Sparkline keeps the complete plot as its pointer hit
target while its current raw sample supplies that point.

Sparkline input is opt-in. `None` has no pointer, focus, keyboard, or semantic contract. `Pointer`
maps the plot-wide mouse position to the nearest original sample by X and clears the active index
on hover exit. `PointerAndKeyboard` uses that same index for ArrowLeft, ArrowRight, Home, and End,
shows the shared keyboard-visible focus ring, and requires a localized accessible name. State is
updated before `SparklineEvents::on_active_index_change`; no-op moves do not emit, and callback
errors propagate through the originating event transaction. Pointer projection, marker paint, and
the Tooltip point anchor use geometry rebuilt from the same committed layout extent, including
after responsive resize; an already-open Tooltip republishes that rebuilt point during the same
layout callback. Programmatic series replacement rebuilds geometry and republishes a still-valid
open sample through the cached-geometry controller path; an invalid sample closes the Tooltip.
Neither path may masquerade as user input.

The standard Tooltip starts reveal after its configured delay and animates opacity plus a short
placement-relative translation over its configured transition duration. Repeated `show_at` calls
while it is open follow the new anchor without restarting either clock; hide invalidates any stale
delayed-open callback. Screenshot automation that expects the visible surface must advance or wait
past both the show delay and transition, then await the normal deferred render barrier.

An outside pointer press is consumed together with its matching release. This prevents the control
revealed by closing a portal from receiving the second half of the same transaction. Closing can
restore the focus owner and input modality captured on activation; unavailable owners are resolved
through the same deferred focus transaction as modal restoration. Use
`EventCtx::activate_dismiss_scope` only for statically owned transient UI. Modal dialogs must keep
using focus scopes because they require a hard pointer, focus, and accessibility boundary.

A non-modal scope may explicitly allow a peer control as a pointer target. That peer receives its
normal press and release while the current scope stays open, so adjacent menus can switch on
activation without closing when merely hovered. All other outside presses still dismiss and consume
the complete transaction. Peer targets belong to the active scope and expire when it closes.

### Programmatic UI automation

Automation and semantic protocol enums that are expected to gain capabilities are
`#[non_exhaustive]`. Keep naturally closed sets such as `ResizeEdge` exhaustive, but mark new
public action, result, error, role, value, condition, and source enums non-exhaustive before they
ship. Output-only snapshot and report structs follow the same rule so adding diagnostic or semantic
fields does not break external destructuring.

Use `Window::spawn_automation_task` for reproducible input, integration tests, and
application-defined automation. `UiAutomation` sends actions back to the UI thread, and every
awaited operation completes after the action has been processed. Native platform input and
`UiAction` use the same mouse, keyboard, drag, focus, and redraw dispatch path.

A renderer `Deferred` result is not action completion. The runner retains the action and its
completion at the head of that window's FIFO until the scheduled surface retry presents
successfully. A deferred `render_frame` completes from that present; snapshot, element, and
screenshot actions resume afterward so they observe the presented geometry and pixels. Later
actions cannot overtake the deferred head, and closing the window completes every retained request
with `WindowClosed`.

High-level `click`, `drag`, `press_key`, and `type_text` operations are atomic UI-thread actions:
another automation request cannot interleave between their press and release. If an intermediate
callback fails, owned pointer or keyboard state is canceled without synthesizing a click or
activation. Dropping an awaited future before dispatch cancels its queued request; this is what
prevents a timed-out scenario step from changing the UI during failure capture. Explicit low-level
`mouse_down`, `mouse_up`, and `key` actions remain available when a caller intentionally needs to
construct a transaction across awaits. For a held-pointer screenshot, use `mouse_down_at` and
`mouse_up_at`: each sets the logical pointer position and dispatches its edge in one UI-thread
action, so a native move cannot replace the intended position between separate actions.

Use `AutomationScenario` to group named, time-bounded steps. On failure it captures the semantic
tree, screenshot, action order and outcomes. Reports contain no timing samples. `Window::spawn_automation_test` closes the target
window and returns failure through `AppRunner::run`; `spawn_automation_scenario` leaves the window
open for local inspection. An operation-level `.timeout(...)` never extends the enclosing scenario
step deadline; cold-start scenarios must set `AutomationScenario::step_timeout` to at least their
longest startup wait. The button example contains a reusable scenario.

Run the real scenario using:

```powershell
$env:GFX_UI_AUTOMATION_SCENARIO='1'
cargo run --release -p gfx_components --example button
```

Run the same scenario as a self-closing CI test whose process status reflects the result:

```powershell
$env:GFX_UI_AUTOMATION_TEST='1'
cargo run --release -p gfx_components --example button
```

Attach stable IDs and accessible names through the shared `Widget` API. Standard controls already
publish their role and live state (`checked`, `selected`, `expanded`, or `value`); applications own
window-unique automation IDs and product-facing names:

```rust
button
    .automation_id("run-button")
    .accessible_name("Run backtest");
slider.automation_id("risk-slider");
```

`UiAutomation::semantics_snapshot` returns the visible semantic hierarchy with logical bounds,
parent/child IDs, role, focus/disabled state, and control-specific values. `find_by_id`,
`find_by_role`, `find_by_name`, `find_by_text`, and `find(AutomationSelector)` reject both missing
and ambiguous matches. Selectors combine exact ID, role, accessible name, text/value, and
`within(parent_id)` hierarchy constraints. Combine role and accessible name when a role is not
unique:

```rust
let run = ui
    .find(AutomationSelector::by_role(SemanticRole::Button).named("Run backtest"))
    .await?;

let input = ui
    .wait_for_id("symbol-input")
    .enabled()
    .timeout(Duration::from_secs(5))
    .await?;
input.type_text("AAPL").await?;

let results = ui.find_by_id("results-list").await?;
results.scroll_to_index(2_500).await?;
let row = ui
    .wait_for(
        AutomationSelector::by_role(SemanticRole::ListItem)
            .named("AAPL")
            .within("results-list"),
    )
    .await?;
row.click().await?;
ui.wait_until_idle(Duration::from_secs(2)).await?;
```

Scenario steps are ordinary async Rust, so optional UI should use an explicit branch rather than
turning normal absence into an action failure:

```rust
if let Some(dialog) = ui.try_find_by_id("welcome-dialog").await? {
    dialog.click().await?;
}

if ui.exists(AutomationSelector::by_text("Retry")).await? {
    // One or more matching controls are currently visible.
}
```

`try_find` returns `None` for a missing target or missing `within` ancestor, but still rejects
duplicate target matches because an element handle must remain deterministic. `exists` answers
whether at least one match is visible and therefore accepts duplicate targets; it still rejects an
ambiguous `within` ancestor because that hierarchy constraint is invalid. A previously returned
handle can call `element.exists()` before conditionally reusing it. It can also reuse its selector
directly through `element.wait()`, `element.expect()`, and `element.wait_for_absent()`.

Immediate assertions follow the same absence rules. A positive `expect` reports a normal
expected-versus-absent mismatch when either the target or its `within` ancestor is missing.
`expect_absent` succeeds when there are zero matches, including a missing ancestor, and reports
presence even when several nodes match; absence assertions never require a unique target.

Use `find_all` to enumerate repeated controls and `count` when only their cardinality matters.
Matches follow depth-first semantic tree order, derived from `roots` and `children` rather than the
snapshot vector's storage order. Returned handles carry `AutomationSelector::nth(index)` and
re-evaluate that occurrence before every action:

Selector resolution uses one `AutomationSnapshotQuery` per observed snapshot. It owns the node-ID
index, automation-ID index, and semantic tree order for that observation. Multi-target operations
such as `wait_for_all` and `wait_for_any` must share that query context rather than rebuilding the
indices for every target.

```rust
let rows = ui
    .find_all(
        AutomationSelector::by_role(SemanticRole::ListItem).within("results-list"),
    )
    .await?;
if let Some(first) = rows.first() {
    first.click().await?;
}
assert_eq!(ui.count(AutomationSelector::by_role(SemanticRole::Dialog)).await?, 1);
```

A missing target or missing `within` ancestor produces an empty collection/count of zero, while an
ambiguous ancestor remains an error. `nth` is zero-based and also works with `find`, waits, and
actions. Because it intentionally tracks the current tree position, prefer stable automation IDs
when items can reorder between locating and interacting.

`WaitForElement` can wait for visible, enabled, focused, clickable, checked, selected, expanded,
exact/substring/approximate/ranged value, writable-value capability, or logical item count state. It
observes coherent snapshots
without blocking the UI thread and renders only when UI work is pending. After an unmet snapshot,
the future sleeps until that window receives input, application state, automation, resize, or frame
work; idle waits do not wake the event loop on a timer. A missing `within`
ancestor remains pending because a dialog or virtualized parent may appear later. Use
`wait_for_absent` or `wait_for_id_absent` when completion means that every matching node has
disappeared:

```rust
ui.wait_for_id("job-status").value("Ready").await?;
ui.wait_for_id("job-detail").value_contains("completed").await?;
ui.wait_for_id("volume").value_near(0.75, 0.001).await?;
ui.expect(AutomationSelector::by_id("confidence"))
    .value_in_range(0.9, 1.0)
    .await?;
ui.wait_for_id("results-list").item_count(2_500).await?;
ui.wait_for_id_absent("loading-overlay").await?;
```

Concurrent waits are safe: a semantic snapshot that renders pending work wakes other waiters but
carries an internal source ID so it cannot wake itself and spin through animation frames. Window
close wakes every remaining waiter with `WindowClosed`.

When several controls must be ready together, use `wait_for_all`. It evaluates every target against
one snapshot and returns element handles in declaration order, so a test cannot accidentally
combine states observed from different rendered frames:

```rust
let ready = ui
    .wait_for_all([
        AutomationWaitTarget::new(AutomationSelector::by_id("symbol-input")).value("AAPL"),
        AutomationWaitTarget::new(AutomationSelector::by_id("run-button")).clickable(true),
    ])
    .timeout(Duration::from_secs(10))
    .await?;
ready[1].click().await?;
```

When a workflow can finish through several outcomes, use `wait_for_any` instead of racing separate
wait futures. Every candidate is evaluated against the same semantic snapshot, and the returned
index identifies the branch. Declaration order is deterministic priority when one frame satisfies
multiple candidates:

```rust
let outcome = ui
    .wait_for_any([
        AutomationWaitTarget::new(AutomationSelector::by_id("job-status")).value("Ready"),
        AutomationWaitTarget::new(AutomationSelector::by_id("job-status")).value("Failed"),
        AutomationWaitTarget::new(AutomationSelector::by_id("permission-dialog")),
    ])
    .timeout(Duration::from_secs(10))
    .await?;

match outcome.index() {
    0 => ui.find_by_id("open-results").await?.click().await?,
    1 => ui.find_by_id("retry").await?.click().await?,
    2 => outcome.element().click().await?,
    _ => unreachable!(),
}
```

Both combinators reject an empty target set before accessing the window. Missing targets remain
pending; an ambiguous selector remains an error instead of silently choosing a target. Even when
an earlier `wait_for_all` target is missing, every remaining selector is validated against the same
snapshot so ambiguity cannot be hidden behind pending state. Timeout diagnostics list every
selector and condition involved.

`value_contains` is case-sensitive and only matches semantic text. `value_near` uses an inclusive
absolute tolerance, while `value_in_range` includes both finite numeric bounds. Empty text
matchers, negative/non-finite tolerances, and unordered/non-finite ranges fail immediately with a
typed configuration error instead of timing out.

`AutomationElement` re-resolves its selector for every query and action, so relayout and
virtualized slot recycling cannot leave a handle pointing at stale coordinates. Element handles
also provide `hover`, `drag_to`, `scroll`, `scroll_into_view`, focus-before-input `type_text`, and
semantic `set_value` without synthesized keys.
Device `Wheel` callbacks receive the current logical pointer `x`/`y` and `ModifiersState` together
with their deltas. Automation `set_modifiers` followed by `scroll` traverses this same event path;
applications implementing Ctrl+wheel zoom must anchor from those event coordinates and consume
the wheel remainder so a surrounding `ScrollArea` cannot also move.
Primary pointer release also forwards the current `ModifiersState` through both legacy `Clicked`
and semantic `ActivationSource::Pointer`. Native and automation input must populate the same value;
controls such as multi-select trees must not infer modifiers from an unrelated keyboard callback.
Native accessibility `Activated` is coordinate-free and may invoke a control with empty painted
bounds. A registered legacy `Clicked` handler also requires the real finite center of nonempty
bounds. When both contracts are registered, construct both events before dispatch: missing click
geometry rejects the invocation rather than synthesizing `(0, 0)` or invoking only one handler.
`scroll_into_view` uses the standard ancestor `ScrollBar` semantic `ScrollBy` handler and moves by
the full content-space distance on each attempt, independently of device wheel sensitivity. The
destination is kept inside the half-open right/bottom hit-test bounds so a successful scroll can be
followed immediately by a center-point click. A subpixel miss above or left requests at least one
pixel-aligned step (or one complete subpixel viewport extent), preventing fractional offsets from
repeating without visible progress. Custom scrolling widgets that participate in this contract
register `Widget::on_scroll_by`; raw wheel input remains on `on_wheel` and may apply the component's
configured sensitivity. Imperative scrolling can retain the public
`ScrollControllerX` or `ScrollControllerY` from the corresponding scrollbar; changing its offset
schedules a frame when the clamped, pixel-aligned visual offset changes. The `set_offset` return
value reports that same painted-pixel change, so semantic adapters must not
unconditionally request a frame after a no-op index/offset request. Wheel input automatically
scales each device delta by 10% of the live axis viewport, clamped to 40-120 content pixels;
`ScrollBar::sensitivity` remains an explicit fixed override and `automatic_sensitivity` restores the
default. Semantic `ScrollBy` remains unscaled. `scroll_to_index` asks a virtualized collection to
materialize an item that has no bounds yet; `VirtualList` publishes its
live logical item count and resolves the target through the same fixed/variable extent index used by
layout. Custom virtual collections expose
the same contract with `semantic_item_count` and `on_scroll_to_index` rather than adding
automation-specific application commands.

`ScrollArea` installs both wheel and semantic `ScrollBy` handlers on its clipped viewport during
`build`, once per scrollbar state. Virtualized controls compose their content inside `ScrollArea`
and read the area's controllers; they must not install a second scroll target or own parallel
scrollbar state. The handlers may coexist for two
axes: each consumes only its matching delta, so diagonal and deterministic two-axis scrolling
update both controllers without duplicating offset arithmetic. A handler reads
`EventCtx::remaining_delta` and reports its actual same-direction consumption with
`EventCtx::consume_delta`; `event` itself remains the original input so visual/activity observers
do not depend on callback order. For device Wheel input, any non-zero boundary remainder continues
to the nearest enabled, visible `SCROLLABLE` layout ancestor. A fully consumed delta stops there,
and each axis chains independently. Explicit `BUBBLE_WHEEL` takes precedence over that ancestor
search and sends the remainder to the direct parent, preserving generic Wheel observers; a parent
that still leaves a remainder applies the same propagation rules. Semantic `ScrollBy` carries the
same remainder through the controllers selected for one automation transaction and then through
enabled, visible semantic scrolling ancestors. `scroll_into_view` prefers the viewport's unified
handler over its axis child controls, so unsupported or exhausted axes cannot trap convergence at
the inner level.

`BuildContext::set_scroll_parent` separates scroll continuation from logical ownership. The default
`ScrollParent::Layout` keeps ancestor chaining. `WindowRoot` routes portal backdrops and inner
boundary remainders directly to the actual window root, skipping covered logical parent panels;
a window root without its own scroll handler has no document scroll behavior. `None` contains
unconsumed scrolling. A subtree's own handler still receives input before either boundary applies.
Device target selection, explicit Wheel bubbling, semantic remainders and reveal planning use
this same route. This fixes portal input leaking into a scrolling logical parent rather than
adding a popup-specific scroll handler.

`BuildContext::set_document_scroll_lock(owner, locked)` independently owns a user-input lock at
the window root. Locks compose across logical owners and survive popup remount/animation; the
component must reconcile each logical open/mode change, releasing at exit-start. Actual owner
removal clears its registration. Hidden, disabled or detached owners cannot lock the document.
The lock also gates direct queued Wheel/semantic callbacks, while internal popup scrollers remain
operable and application-owned controller setters remain independent. Neither registration adds
frame polling or layout work; live availability is checked only on scroll input/reveal.

Application-owned `ScrollAreaController::{scroll_to, scroll_by, ensure_visible}` and semantic
`ScrollBy` dispatch share the same `ScrollController` range/clamping implementation. The area-level
API uses positive offsets toward the right/down; semantic event deltas retain their content-motion
sign described above and convert once at the axis controller. `ensure_visible` validates that the
target belongs to the area's content subtree and uses the area's effective post-gutter viewport,
not its outer border box. Its `EventCtx` path requests presentation when movement occurs, so an
atomic Automation click cannot complete with a changed logical offset but stale visual geometry.

Logical scroll offsets may retain fractional input so high-resolution devices accumulate motion
without rounding in the wrong direction. Scene placement, public offset observation, and redraw
scheduling remain pixel-aligned: changes within the same painted pixel neither notify
`watch_offset` nor schedule an otherwise empty frame. A request that does not hit a scroll boundary
consumes its original input delta exactly; sensitivity conversion must not manufacture a tiny
floating-point remainder and move an outer scroller.

Scroll controllers reject non-finite offsets. Thumb geometry clamps its configured minimum length
to the live viewport, so a very small dropdown cannot paint or hit-test the thumb outside its clip.
Use `wait_until_idle(timeout)` after hover/open/close animations before taking a visual assertion;
it advances pending frames until no redraw or running animation remains. Finite animations settle
normally; intentionally repeating animations keep the UI non-idle and therefore produce
`IdleWaitTimeout` at the caller's deadline instead of returning a partially animated frame.
`AutomationElement::click` uses normal pointer hit testing; portals are tested before the ordinary
tree and local overlays follow their painter order, so both block covered controls exactly as they
do for a real user. A portal hit keeps its logical owner ancestry for focus-scope filtering and
event bubbling. The action returns `ElementNotHit` when the resolved element does not own the
center press. `AutomationElement::focus` uses the same deferred focus transaction as Tab
and programmatic focus, and reports focus redirection instead of typing into the wrong control.

Model setters do not implicitly present their resulting layout. Before a new coordinate-based
gesture after changing text, content or responsive structure, resolve a fresh element snapshot;
that query commits the pending frame. Reusing an older input rectangle can press outside the
visible input when another bound label reflows its parent. Keep this barrier before the gesture,
rather than inserting extra frames between its raw pointer samples.

Pointer positions use logical UI points. `resize` uses physical pixels, matching `WindowConfig`,
and waits for the real platform resize plus surface update. `resize_from_edge` changes the target
physical client width or height while preserving the opposite edge's screen coordinate. A
successful native size change reuses the redraw paired with `WM_SIZE`; a constrained no-op requests
its own redraw. Awaited completion still occurs only after the applied extent is presented.
The no-op path checks the last successfully presented extent, rather than merely the configured
GPU viewport: a failed resized frame must not acknowledge a subsequent same-size request.
Win32 edge automation queues a tagged begin message on the owning UI thread, then drives the real
native sizing loop after `WM_ENTERSIZEMOVE`. Each UI thread has an owner controller, while a
process-wide reservation protects the shared desktop cursor across independent event loops.
Overlapping requests return a busy error instead of racing cursor workers. Widened edge
arithmetic rejects unrepresentable screen targets before any cursor mutation. There is no polling
worker or timeout that pretends native entry/exit succeeded. Native input counts are checked;
partial input requires button-up cleanup, and cursor restoration runs after the actual sizing
call returns. Primary and cleanup failures retain their causes. An early failure retires the
caller while backend ownership remains until real native exit and cleanup. Only the matching
tagged final result plus an actually presented final extent acknowledges success. This also handles
a constrained no-op using its already-presented viewport without manufacturing another frame.
An empty final native client fails explicitly; it cannot leave a positive resize waiting for an
extent that the renderer is unable to present.
These changes replace the source of premature completion and silent native failures, rather than
adding retries or a temporary fallback.
`WindowConfig::min_width` and `min_height` are also physical client-area pixels; zero leaves that
axis at the platform minimum. Programmatic resize clamps the requested client extent before native
sizing, and Win32 converts the same configured client minimum to its outer tracking extent in
`WM_GETMINMAXINFO` after preserving `DefWindowProc`'s baseline. Human edge drags and automation
therefore share one minimum-size contract, while a width-only minimum cannot weaken the operating
system's height minimum.
Surface timeout or occlusion defers rather than completes that transaction: the framework retains
the work for a scheduled retry or the next native expose, and automation never reports the
unpresented extent as complete.
`screenshot` uses physical pixels from
the render target's top-left corner, renders a new frame, and waits for its GPU pixels. The result
contains tightly packed, straight-alpha sRGB RGBA8 window content; transparent pixels do not
include the desktop behind the window. Invalid, overflowing, and out-of-bounds regions return a
typed `UiAutomationError`; `screenshot_full` captures the complete current render target without
requiring its dimensions. Both regional and full capture resolve and validate their regions inside
the frame transaction after pending viewport and swapchain resizes have been applied, so bounds
errors report the size that is actually presented. Store
`UiAction` values in a `Vec` and call `UiAutomation::replay` when
an exact action stream must be recorded and replayed. Use `enqueue` only when completion ordering
is intentionally unimportant.

### Native platform boundary

gfx_ui does not depend on a general-purpose window/event-loop crate. Public input values
(`Key`, `KeyInput`, `Ime`, `ModifiersState`, `MouseButton`, and `CursorIcon`) live under
`gfx_ui::input`; DPI-aware geometry lives under `gfx_ui::platform`. Widget, automation, renderer,
and multi-window code must use these platform-neutral types rather than Win32, AppKit, Wayland, or
X11 types.

The native backends are Win32 and AppKit. Windows uses `window/platform_window.rs`,
`window/platform_event_loop.rs` and their helper modules; macOS selects the matching AppKit modules
under `window/macos`. The build validates the complete platform/backend contract before compiling
the library: Windows selects DX12 or Vulkan, and macOS selects Metal. Unsupported targets,
missing/multiple backends and backend/platform mismatches are explicit build errors. This removes
the unbuildable Linux window/event-loop placeholders. A future Wayland/X11 port keeps the public
input vocabulary, renderer, widgets and `UiAutomation` independent of that native implementation.

Win32 consumes a framework redraw epoch only after `BeginPaint` acquires its paint context.
Failure is reported as `NativeFailure` and leaves the pending epoch owned by the renderer;
acknowledging an unrelated system paint never invents a framework redraw. Every `BeginPaint`
is paired with `EndPaint`, whose documented return is always nonzero. This fixes the native
transaction boundary instead of suppressing an error and losing its queued frame.

Every HWND owns a strong callback context from `WM_NCCREATE` through `WM_NCDESTROY`, independently
of the Rust window owner. Dropping the last window `Arc` on a worker posts destruction to the
creation thread, carrying the complete logical window ID so an old request cannot destroy a
reused handle. A native destruction failure keeps the callback context alive and reports the
actual failure. Creation initializes the RAII window before subsequent fallible setup, so that
same teardown owns rollback. Retired windows reject geometry/IME/window-state operations and raw
window-handle borrowing; minimize/maximize/query/toggle operations return `Result` at `EventCtx`.
This fixes native lifetime ownership and removes the redundant generic creation guard.

Inline modal callbacks catch application panics before they cross `WindowProc`. They stop
delivering into partial application state and resume the original panic payload only after the
native operation and callback scope have ended. AppKit pointer-exit events retain their actual
coordinates; they cannot fabricate a distant point that teleports a captured drag or auto-scroll.
Native window titles reject embedded NUL at their encoding boundary instead of truncating them.

Win32 subscribes to one-shot `TrackMouseEvent(TME_LEAVE)` on client motion and rearms after
`WM_MOUSELEAVE`. Leave samples the real client pointer position so hover can retire even without
capture; native tracking/conversion failures are reported, without fabricated coordinates or
invented last-error codes for `ScreenToClient`.

Window reveal is a fallible backend contract: Win32 checks `UpdateWindow` before `Window::open`
commits its state or launches automation. `ShowWindow` returns previous visibility, and neither
`UpdateWindow` nor `InvalidateRect` promises a last-error code; their failures report the actual
operation without attaching an unrelated thread-local error. AppKit's reveal bridge is infallible
and implements the same common contract. System cursor resources are loaded before replacing the
accepted handle, and `WM_SETCURSOR` reapplies that accepted resource. Native mutex poisoning is a
failure; it must not recover partially published state or unwind through a foreign callback.

HWND redraw timers own an accepted logical deadline. Timer creation/cancellation errors propagate
through `NativeFailure`, while stale `WM_TIMER` messages cannot revive cancelled work or consume a
later deadline. A due timer is cancelled successfully before its one-shot redraw is sent. Early
wakes rearm the remaining interval, including deadlines beyond User32's maximum interval. The
interval calculation respects the native 10ms minimum, maximum and upward millisecond rounding;
this timer is distinct from the event loop's precise kernel deadline scheduler. Native destruction
retires the logical deadline while User32 retires the HWND's timers. These changes fix ownership
and error boundaries, without falling back to immediate redraw.

Native mouse capture belongs to one HWND until its last physical button is released. A button-up
from an old window cannot release another owner's capture. `WM_CAPTURECHANGED` cancels outstanding
pointer presses and drags once; normal final release still completes its click. Capture cancellation
preserves keyboard activation, focus and modifiers, while focus loss and automation reset cancel
both input domains. Native UI Automation publication, focus and activation errors return to the
frame/window callback boundary; COM action delivery reports real queue/wake failures, with a retired
application treated as the handler's normal end of life.
Cancellation dispatches every pending scene cleanup event and preserves all failures in order:
a failed `MouseUp` cannot skip the matching `DragEnded`. Ordinary input groups still stop on a
failed handler. Native menu publication owns its label sample across the foreign call, rather
than holding a reactive source borrow through possible native re-entry.

AppKit menu labels/IDs and native keyboard/IME/command payloads carry explicit UTF-8 byte lengths.
Interior NUL is preserved in both directions instead of being removed or truncating a C string.
Missing or invalid text payloads report `NativeFailure`; valid empty text and events without a text
payload keep their distinct protocol meaning. This fixes the bridge representation rather than
repairing application text. Fixed-coordinate automation uses `mouse_down_at`/`mouse_up_at` so native
pointer motion between awaited screenshots and presses cannot replace the requested endpoint.
The DataGrid scenario deliberately displaces the pointer before its fixed-position column press
and keeps the complete drag/landing and pixel assertions.

AppKit validates marked-text selection in UTF-16 units before replacing its native composition.
Out-of-range, overflowing and split-surrogate selections report a native failure while retaining
the accepted text/selection; valid selections convert to UTF-8 byte boundaries. Commit and unmark
retire the native selection with the marked text. No range clamping or half-surrogate encoding
repairs are used.

Element and coordinate automation drags preserve both their original handler failure and every
required pointer-cleanup failure. Interpolation widens finite coordinates before subtracting and
uses the authored final endpoint, preventing overflow and cancellation from changing the drag.
An action visitor stores its actual completion directly: a repeated visit cannot replace a
consumed action's result after that window closes. Missing and closed targets remain distinct
outcomes, without a fabricated "target did not consume action" fallback.

The Win32 mouse decoder owns the press/release event and the corresponding native reply together.
A `WM_*BUTTONDBLCLK` message is the second press in a complete double-click transaction. Consumed
left, middle and right button messages return zero; consumed `WM_XBUTTONDOWN`, `WM_XBUTTONUP` and
`WM_XBUTTONDBLCLK` return TRUE as required by the [Win32 mouse protocol](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-xbuttondown).
Do not dispatch a decoded mouse event and then pass it to `DefWindowProc`: that loses the handled
acknowledgement. Unknown messages and invalid side-button IDs remain owned by the default procedure.


Keep native handle types and OS error types inside a backend. Shared APIs use
`raw-window-handle`, `anyhow::Result`, `gfx_ui::platform` geometry, and `PlatformWindowId`.

Detached inspectors and utility control surfaces may opt into `WindowFlags::ALWAYS_ON_TOP` when
they must remain available while an ordinary application window has focus. The native backend maps
that platform-neutral request to its topmost-window facility and keeps the utility surface outside
the primary content rather than treating topmost status as an overlay.

Linking `gfx_components` registers one detached Devtools window for the complete application; no
Cargo feature is required. `AppRunner` creates a shared `DevtoolsSession` on the first runtime open
and then attaches it to every application window reached by `App::visit`; applications do not
construct, place, or route events to the inspector. The core type-erases only that concrete Window
at the registration seam, then visits it alongside application windows for native events, redraw,
accessibility, automation, and idle scheduling while it exists. It remains excluded from the
application's open-window lifetime and close callback. The application chooses visibility by
calling `AppRunner::open_devtools_on_start` or sending `DevtoolsCommand::{Open, Close, Toggle}`
through its ordinary message sender; the framework does not install a global shortcut. Closing
deactivates the session, restores and discards transient overrides, detaches application targets,
and drops the host/session. Reopening creates a fresh detached window and session without sharing
the application window's cancellation scope. Every window now creates a fresh child scope per
open; Devtools follows that same invariant. Native input and `UiAutomation` obtain their executor
from the target window, so automation cannot accidentally create application-scoped tasks from a
window-local callback. See [window task scopes](window-task-scopes.md). When closed, frame and pointer routing contains only
dormant `Option::None` checks; no trace, override, geometry, or target work runs. The command
message channel remains registered so an application can reopen Devtools at runtime, adding one
empty channel drain and lifecycle checks to application-message dispatch. An application may
configure `AppRunner::devtools_shortcut` when the same lifecycle shortcut must remain active after
the detached window receives focus. Inspect mode remains continuous while Devtools is open:
pointer movement publishes the hover target and complete widget-trace tree, while primary
activation replaces the selected target without ending inspection. Hover and selection are
independent overlays and may identify different nodes.

The detached Layout tab edits the selected element through typed transient overrides. Continuous
values use the shared `Input`; properties accepting multiple units pair it with a unit `Select`
(`px`/`%` for lengths and `px`/`%`/`fr` for grid tracks), while discrete Taffy values use a
`Select` directly. Validation follows each
property rather than imposing one global numeric range: margins, insets, and grid line indices may
be negative, whereas sizes, padding, borders, gaps, tracks, and flex factors may not. Grid exposes
single-track template/auto row and column sizing plus independent row/column start/end line
placement; line values are integral and `0` restores auto placement. Multi-track, repeated,
`minmax`, named-line, and span values stay visible through the inspected element but their scalar
editor is disabled, preventing a partial projection from destructively replacing the authored
value. An empty grid-track list remains editable and uses `0px` as the seed for creating its first
track. Overrides retain authored units and apply above the captured style until the target is
restored. The override layer preserves Taffy semantics: container-only properties such as
`justify-content` do not synthesize children or free main-axis space, so selecting `center` on a
leaf or an already centered/no-free-space container can correctly produce no visible movement.

Core owns the numeric editor order in `DEVTOOLS_LAYOUT_EDITOR_PROPERTIES` and keeps each numeric
property's label, units, validation flags, and computed-scalar accessors in one descriptor table.
Component libraries consume that catalog when wiring their static rows; they must not duplicate a
parallel property array. Static child fields remain explicit where the component macro requires
them, but adding or reordering an editor property must have one authoritative catalog.

Win32's native move/size transaction owns a nested `DefWindowProc` message loop. Cross-thread
application events therefore wake both the normal thread queue and, only while that transaction is
active, its controller HWND. The HWND wake is a bounded scheduling boundary rather than an input
callback: it handles at most one queued application event and reuses the ordinary refresh/animation
deadline. Sub-10-ms frame deadlines use the event loop's high-resolution modal deadline worker, not
`SetTimer`, whose 10-ms floor cannot preserve a 144-Hz cadence. Application and deadline wakes are
typed separately so only the latter receives dispatch headroom. Custom-title-bar moves enter their
native loop from the runner after releasing the per-window visitor borrow, keeping the same full-app
dispatcher as edge resize. Do not replace this with a periodic resize timer or render directly from
the window procedure; both would duplicate layout and presentation work during an active edge drag.

Both Win32 scheduling paths require independently owned, unnamed high-resolution waitable timers.
Creation, arming, waiting, resetting, cancellation and thread startup errors are reported; there
is no standard-resolution timer or millisecond wait recovery. Relative deadlines round upward to
100 ns ticks, use -1 for an already-due wait, and reject native-range overflow. A modal worker
failure or panic retains its first typed cause and wakes the application; scheduling and normal
event-loop waits observe that terminal failure. Runner shutdown joins the worker and reports
teardown errors alongside an earlier run failure. Partial construction uses RAII handle owners.

Modal target retirement and background HWND posting share one gate. `WM_DESTROY` retires the
controller before native invalidation, even when the Rust window owner still exists; a closed
owner is cancellation, rather than a failed post to a stale HWND. Stable `PlatformWindowId`
also accompanies each deadline and active target: handle reuse cannot
let an old owner's cleanup cancel a replacement window or deliver the old owner's deadline to it.
Each message accepted by the Rust queue is not replayable: if the subsequent native wake fails,
send returns that error with its
original source and the loop retains the failure. Closed-loop errors remain distinct. These
changes fix the scheduling/error and ownership boundaries, without a coarse timing workaround.

Custom title bars set `WindowFlags::HIDE_TITLE_BAR` and call `Widget::on_native_window_drag()` on
their draggable region. This registers a pointer-only native chrome capability; pointer-down
routing turns that capability into the native move request in the same transaction. The region
remains targetable outside a client-area modal, while staying excluded from focus and semantics;
ordinary controls must never opt into it. Starting the native move on pointer-down keeps the
pressed sequence intact for human and programmatic drags.
On Windows, the queued mouse press retains whether it came from `WM_*BUTTONDBLCLK`. Once the
UI hit test selects the native drag capability, the deferred request carries that exact marker
into `WM_NCLBUTTONDOWN` or `WM_NCLBUTTONDBLCLK` with `HTCAPTION`. Windows therefore owns caption
double-click maximize/restore and the restriction on nonresizable windows. Ordinary controls still
receive two complete press/release transactions and never request native chrome behavior. This
fixes the lost double-click identity at the input boundary; it uses no custom click timer or
extra application callback. AppKit continues to use its retained originating `NSEvent`.

The Windows desktop regression `tests/windows_titlebar_double_click.py --exe <sample.exe>
--output <artifact-directory>` sends real native pointer input to its own child window. It checks
maximize and restore twice each, verifies that content double clicks do not maximize, and requires
a single-press caption drag to restore and move the window through distinct screen positions. Use the
compiled `custom_title_bar` example or an application with a disposable profile. Semantic automation
does not generate `WM_LBUTTONDBLCLK` and cannot replace this check. The script uses only Python's
standard library, restores the cursor, and closes only the child it launched.

Each backend must enter the OS move loop rather than updating coordinates itself, so system behavior
such as Windows Aero Snap remains available. The complete example includes native minimize,
maximize/restore, close, resize, and Snap behavior:

On Win32, the top-level window owns the client-sized surface. Build pipelines and prepare the
first frame while hidden, then show the window and redraw its exposed DWM backing before returning
to the event loop. Native move, resize, maximize, restore, and Snap use that same window.

Use `gfx_components::window_title_bar::WindowTitleBar` when applications want the standard gfx_ui
chrome. It centralizes native drag/control behavior and the reversible minimize, maximize, and close
button hover/focus animations; the application supplies its title, SVG icon, palette, and close
callback. The three controls use semantic activation and keyboard focus, while the drag region stays
pointer-only so Enter or Space can never start an OS move loop. Its default desktop geometry is a
32-logical-pixel bar with 46-pixel control targets, a 16-pixel app icon, and a 13-pixel title; apps
may override those metrics through `WindowTitleBarStyle` when their platform or density requires it.

```powershell
cargo run --release -p gfx_components --example custom_title_bar
```

---

## Native accessibility bridge

The semantic tree is the single source of truth for both `UiAutomation` and operating-system
accessibility. Do not build a second component hierarchy for a native adapter.

On Windows, `window/platform_accessibility.rs` translates the latest immutable semantic snapshot
to AccessKit and handles `WM_GETOBJECT` for the controller HWND. On macOS,
`window/macos/accessibility.rs` subclasses the AppKit content view before the window is shown and exposes
the same snapshot through `NSAccessibility`. AccessKit provides native tree navigation, focus,
hit testing, property updates, and supported control actions on each platform.

Native providers must never retain or read widget `Rc<RefCell<_>>` state. UI Automation may invoke
a provider from another thread. The adapter owns only thread-safe AccessKit state; Focus, Invoke,
Expand, Collapse, and SetValue requests are queued as platform-neutral accessibility actions and
executed on the owning UI thread through the normal focus, activation, or value transaction.
Cross-thread actions must use the waking event-loop path; writing only to the window-event channel
can leave an action pending forever while the Win32 loop waits without a deadline.

Native Invoke actions are advertised only when an enabled element registered an `on_clicked` or
`on_activated` contract. A raw `PRESSABLE` element remains available to pointer automation but does
not claim a native action that would be a no-op. Invocation dispatches the legacy `Clicked` and
semantic `Activated` events that the element actually registered. ExpandCollapse additionally
requires `semantic_expandable`, which binds the live state to that invocation contract;
`semantic_expanded` alone deliberately exposes read-only expansion state.
An invokable element whose semantic role remains `Generic` is published as an AccessKit `Group`
rather than a filtered `GenericContainer`; this preserves native Invoke without guessing that every
legacy click handler represents a button.

Accessibility is lazily activated. A window that has not received a native accessibility query
performs no per-frame semantic snapshot or conversion. The first request receives AccessKit's placeholder root
and queues an immediate UI-thread refresh; after activation, each successful presented frame sends
an incremental update containing only changed nodes. Raise queued UIA events only after releasing
adapter and tree locks because raising an event may synchronously re-enter `WM_GETOBJECT`.

The bridge owns each published tree, its traversal order, and its concrete focus as one value.
Before the first publication there is no full snapshot. An empty semantic snapshot still publishes
the window root and focuses that root; subtree removal publishes the new focus together with the
new nodes. This removes the former partial-state focus fallback at its ownership source.

Once accessibility is active, input callbacks, native accessibility actions, automation actions,
and application-message handlers that may change semantics schedule a frame even if they changed no
visual property. Publication still occurs only after that successful frame; never publish an
immediate semantic-only snapshot with stale bounds. Inactive windows retain the zero-work fast path.

Semantic bounds are logical client coordinates. The platform bridge converts them to physical
client pixels using the current DPI; the native adapter converts client-relative coordinates to
screen coordinates. Publish only after a successful frame transaction so geometry, focus, values,
and child relationships describe one coherent layout.

Semantic containers that visually and interactively clip descendants must call
`semantic_clips_children(true)`. This publishes AccessKit's native child-clipping contract so an
off-viewport pooled row cannot participate in UI Automation hit testing outside its scroll
viewport. `TreeView` and `VirtualList` set this on their roots; `VirtualTreeView` inherits the
contract from its internal VirtualList. Custom clipped collections must do the same.

Registering `Widget::on_set_value_requested` is the only way to advertise a writable semantic
value. `Input` routes replacement text through the same `on_change` validation state as keyboard
and IME edits; `Slider` routes numeric replacement through its normal finite `0.0..=1.0`
normalization. `ProgressBar` remains read-only. A custom control must publish `semantic_value` and
handle the setter through its normal model update path; never mark a value writable without an
effective handler. Numeric controls must also publish their real domain with
`semantic_numeric_range`; native adapters never infer a `0..=1` range from a Slider or ProgressBar
role. The standard normalized Slider and ProgressBar explicitly publish that domain.

DockWorkspace headers publish stable `dock-pane-header-{DockPanelId}` automation IDs, panel content
uses the application's `dock-panel-content-*` IDs, the reserved destination uses
`dock-drop-preview`, and splitters publish `dock-splitter-{DockNodeId}`. Header pointer drags freeze
the original pane hit regions at drag start, resolve left/right/top/bottom against those regions
while the preview layout moves, and commit through `DockLayout::dock`; controller calls use that
same mutation. There is no center placement, tab-group automation ID, or merge action.
Pane headers and the detached drag header remain generic draggable regions; they must not publish
`Tab` or `TabList` after tab groups have been removed.
Split pointer drag, keyboard arrows/Page/Home/End, and semantic SetValue all update the same split
fraction and `on_layout_changed` callback. The real detached pane follows the pointer. Entering an
edge immediately exposes `dock-drop-preview` as a zero-main-axis stroke; after candidate dwell, the
candidate layout, stroke, and pane expand together. Moving to another destination first reverses
the current reservation and pane size, then starts the latest queued destination. Mouse release
retains `dock-drag-pane` until the real pane reaches the target position; automation may assert its
immediate presence and subsequent absence. These presentation states must never become additional
sources of docking state. Automation must hold a candidate through dwell and transition before
release, and wait for idle before capturing the post-drop hierarchy.

Dynamic hover cursors set by `EventCtx::set_cursor_icon` belong to the current frontmost
hover target. Retain them across same-target hit tests, pointer presses, and stationary hover
refreshes until a handler replaces them. A changed hover owner, enabled state, declared cursor,
removal, or modal boundary retires that override. Resolving the static fallback before every
callback caused a visible Crosshair → Default → Grabbing transition on chart drag start; retaining
the valid hover cursor fixes that root cause and avoids redundant native cursor allocations.

`EventCtx::set_cursor_icon` during an active drag establishes a captured cursor override. Pointer
hit testing continues to update the hover path, but must not apply cursors from elements beneath
the captured drag until the primary press ends or the capture is invalidated. This prevents a
`Grabbing` cursor from flickering through pane and splitter cursors on every move.

### Typed drag/drop and reorder

Use `gfx_ui::drag_drop::DragDropContext<T>` when a drag transfers application data rather than
directly changing one control value. Attach `DragSource<T>` and `DropTarget<T>` to existing widgets;
do not add component-specific rectangle scans. Scene retains the leaf-to-root hit path for the
current pointer event, and `DragDropContext` resolves targets from that exact path. Consequently
clips, portals, modal scopes, paint order, real input, and `UiAction::Drag` share one target model.
Equal-priority nested targets choose the deepest/frontmost target; explicit priority is the only
supported ancestor override.

Once pointer capture has become an active drag with a published preview, hit testing omits that
preview subtree and continues the ordinary painter-order traversal beneath it. Ordinary captured
drags such as sliders and splitters have no preview and retain their normal hit path. This is required when
an automatic preview or component-controlled preview surface keeps the source under the pointer: the presentation must not shield a valid
drop target. The resulting underlying path still uses the normal portal, clip, modal, and z-order
rules; do not replace it with registered-target rectangle scans.

The source observes `Started`, every captured `Moved` sample, and one final `Dropped`, `Cancelled`,
or `Failed` phase; this is sufficient to drive one pointer-following visual without installing a
second raw drag hook. Targets observe `Entered`, `Over`, `Left`, and `Dropped`. Target-active state,
edge auto-scroll, and session ownership must be cleared before an error escapes a callback. Cleanup
continues even if a `Left` callback fails, and a failed target drop reports `Failed` to the source.
Continuous edge auto-scroll uses the shared core `EdgeAutoScroll` runtime rather than a
target-specific timer or mouse-move loop. It is animation-driven, so it continues while a captured
pointer is stationary; leaving, dropping, or cancelling must cancel that animation immediately.

`DragDropEvent::grab_offset` is the pointer's offset from the source layout origin at the moment
the framework publishes `Started`. This is intentionally the same origin used by `DragMotion`, not
the earlier pointer-down sample before the drag threshold. A target that commits free placement
subtracts this offset from `local_position`, so the authored object's origin matches the visible
preview immediately before mouse-up. Falling back to the raw target-local pointer position causes
a release-time jump and is not an acceptable landing implementation.

Application-owned screen-space constraints such as alignment snapping use
`DragPreview::translate_presentation_by` from the source `Moved` callback. `DragMotion` has already
published that sample's raw pointer translation before the callback runs, so each `Moved` callback
adds the complete constraint delta for that sample rather than a delta from the previous sample.
The method updates the motion model and exposed affine together; writing
`presentation_transform()` directly leaves the landing origin stale and causes a release-time
jump. A modifier change between pointer samples may add only the difference between the currently
applied and newly desired constraint because no raw pointer translation was republished.

Removing a captured source is a cancellation boundary. The source's element-unmount cleanup must
survive ordinary event-handler teardown, clear the preview and active target, stop auto-scroll, and
deliver `Left`/`Cancelled` before the layout node's removal finishes. Components must not depend on
a later `DragEnded`: reconciliation may already have removed that handler.
Targets own the same automatic unmount lifetime. Removing the active target clears feedback and
auto-scroll, emits one `Left`, and clears only target ownership; the captured source transaction
continues. Disabled targets remain in the geometric hit path but are ineligible for resolution,
matching ordinary Scene interaction availability.

`ReorderController<T>` owns stable `ReorderId` lookup and before/after/index mutations over a bound
`State<Vec<T>>`. Pointer targets use the target midpoint selected by one-dimensional
`ReorderAxis`; `DragAxis::Both` is reserved for auto-scroll and is not an ambiguous reorder axis.
`ReorderOperation` is the shared final-index transaction after source extraction, and
`ReorderInteraction<T>` exposes the same dynamic source/target and commit path to specialized order
stores. DataGrid columns use that adapter over `ColumnWindow`; they must not duplicate midpoint or
forward-index correction in header events.
Keyboard, commands, accessibility,
or application code may call the same controller methods. IDs must remain unique after external
state replacement; mutations validate that invariant rather than silently moving an arbitrary
duplicate. The runnable `gfx_components/examples/drag_drop.rs` includes a UiAction regression that
performs the real pointer drag. `ReorderMotion` observes post-layout position changes and applies a
post-layout FLIP transform. `DragMotion` and `ReorderMotion` update that same motion channel during capture;
cancel and failed drop animate back to the reserved slot, while successful drop retargets from the
current visible sample when the authoritative order produces its new layout.
`DragMotion` observes layout changes only while dragging or landing; treating every attached source
as an idle reorder participant would animate all pooled rows during ordinary resize. `ReorderMotion`
intentionally opts into idle FLIP because its attached stable items are the reorder participants.
`DragPreview::presentation_active` exposes the complete frontmost lifetime, including landing, so
components can bind preview-only clipping or decoration without guessing from pointer phases.
VirtualList visits its detached reorder placeholder outside the declared component hierarchy, so
its hit-test path must explicitly honor the placeholder's display state. Retained bounds from a
hidden landing placeholder must never cover the row that now occupies that slot.
Components that own their preview geometry, such as DockWorkspace, use
`DragPreviewController` to enter the same frontmost preview pass and dismiss it only after landing
or cancellation cleanup. They must not append a second preview from their ordinary `render` path.
Virtualized reorder sources resolve `VirtualListRowBinding` at drag start, while targets resolve it
for each delivery after edge auto-scroll recycles pool slots. The source payload itself remains
stable for the complete transaction. If external data removes that stable source during capture,
keep its physical preview row detached in the spare pool slot until the transaction ends; never
rebind the preview element to the replacement item at the deleted index.

Text editing and DataGrid copy propagate clipboard transport failures through their ordinary
command/input error channel. Cut writes the selected text successfully before deleting it; a
failed write or read leaves text and selection unchanged. Empty clipboard text and absent text
selection are valid no-op editing cases. The keyboard path and focused commands use the same
implementation so neither can turn a transport error into successful editing.

Drag/drop failure retires session, target activity, auto-scroll and preview ownership before
notifying `Left` and `Failed`. Both notification failures are collected even if the first fails;
the original operation error remains first and every cleanup cause stays inspectable. Automation
pointer-press cancellation uses this same error aggregation rather than discarding cancellation
failures. This fixes failure routing at the cleanup boundary without skipping required cleanup.

Disabled composite containers reject descendant pointer hits, and focus/command/scope availability
checks live ancestor enabled state as well as visibility. This prevents a retained popup's exit
paint from receiving input after logical close. Popup motion also excludes its closed semantic
subtree immediately. Regression tests exercise closing paint and focus through a disabled parent.

Win32 `Grab` and `Grabbing` use original vector-authored, multi-resolution 32-bit alpha cursors at the system cursor size.
They must not map to `IDC_SIZEALL`, which remains reserved for Move/AllScroll. Stock cursor
handles are borrowed; custom hand handles are owned and destroyed when replaced or the window
is retired. Creating a replacement must succeed before changing the accepted cursor. This fixes
chart panning already requesting Grabbing but displaying four-way arrows on Windows.

The editable hand SVGs and offline exporter live in `src/window/native_cursor/assets/`. Both
hand states share the same hand-center hotspot. Grab preserves its approved original silhouette
and finger separations, with only the inner palm crease removed. This fixes the ambiguous
artwork at its source, without runtime mirroring or reshaping. Grabbing is unchanged.
Every supported size is rasterized from the vector source, never from a smaller frame; this
replaces the jagged 1-bit masks with the smooth outline. Cursor creation preserves alpha and
uses DWORD-aligned RT_CURSOR data. Tests check native bitmap dimensions/depth, hotspots,
transparent margins, partial edge coverage, and a clear hand back in every shipped Grab CUR frame.

### Mixed selection and validation

`semantic_indeterminate` publishes mixed checkbox state independently from `semantic_checked`.
Native accessibility maps mixed state to `Toggled::Mixed` before the retained checked value.
`semantic_invalid` exposes reactive validation state; false/absent clears the native invalid flag.
Snapshots read both live sources without replacing node identities or semantic registrations.
A static `SemanticRole::Separator` maps to the native separator/splitter role without implying an
adjustable value or action. This fills the primitive semantic contract for independently built
component libraries rather than encoding these states only in visual paint.

### Control activation keys

`Widget::activation_keys` / `InteractionHandle::set_activation_keys` select Enter+Space (default),
Space, Enter, or no keyboard activation. The policy uses shared interaction flags, so a change is
visible to routing immediately without replacing events. It never suppresses pointer/accessibility
activation, focus traversal, Commands, or raw key handlers. Space is checked at both press capture
and release; a rejected key cannot capture a transaction. This supplies the native control contract
needed by checkboxes whose Enter action belongs to a form rather than toggling selection.

### Live status messages

`SemanticRole::Status` and `SemanticRole::Alert` are native live-region contracts, not controls.
The accessibility adapter preserves Status/Alert roles, uses Polite/Assertive announcements
respectively, and marks updates atomic. These roles alone do not install focus or activation.
Loading indicators use Status; urgent inline feedback uses Alert. Alert does not create a modal
scope or imply an alert dialog. This keeps native output consistent with the implicit ARIA roles.

`SemanticRole::Log` preserves a transcript or ordered event stream as an exposed native Log.
It publishes Polite announcements without Atomic: appending one entry must not ask assistive
technology to repeat the whole transcript. It preserves caller child order and hidden state,
and adds neither focus nor activation. Explicit caller capabilities remain valid. This fixes
the missing native role required by source Message Scroller content; using Status instead would
incorrectly force atomic updates. Conversion and real pre-paint widget regressions cover it.

Custom editable surfaces use InteractionHandle::set_text_input to participate in text-input
shortcut policy without accessing private interaction flags. It changes only the editable bit;
focus, disabled state and callback lifetimes remain independent. Register a semantic value setter
before enabling it, then SemanticsHandle::set_value_settable may follow a readonly state source.
A readonly change must gate editing commands and the callback as well as native availability.


### Form groups and field relationships

`SemanticRole::Group` exposes a real native group even when it has no name, focus, or action.
Independent form controls publish ordered labels and descriptions with `semantic_labelled_by` /
`semantic_described_by` (`SemanticTargets` accepts static IDs or reactive ID vectors). A separate
`semantic_error_message` relationship neither sets invalid state nor moves focus. Snapshots retain
only published targets in the current semantic/modal domain, omit self references and deduplicate
in declaration order; hidden, excluded, detached or background targets cannot leave dangling
native IDs. Label/description relationships reach AccessKit directly instead of copying visible
text into an unrelated accessibility name.

`semantic_read_only` is live metadata, separate from enabled state and setter/command availability.
`semantic_multiline` keeps the logical TextField role while publishing the native MultilineTextInput
role when true. Neither flag installs handlers or changes mutation policy. Component controllers
must still guard input, IME, commands and SetValue, and advertise setter availability consistently.
False or cleared metadata removes the native state on the next coherent snapshot. This completes
the renderer primitive contract required by an external native field library, without coupling
renderer code to a specific form component.


Semantic availability inherits disabled state through every structural ancestor, including parents
outside a modal/subtree snapshot root. Disabled descendants publish no focus, invoke, click,
expansion or value-setter actions. Re-enabling the ancestor restores the child's own capabilities.
This fixes the root cause of snapshots disagreeing with live focus/pointer routing; the traversal
carries one boolean rather than adding an ancestor walk for every published node.


### Associated-control activation

`EventCtx::request_activation(id)` queues an existing semantic activation handler instead of
calling it reentrantly or mutating a component's model from a label. It does not move focus:
labels may first request pointer-modality focus, and composites may preserve their owner.
Deferred focus/blur cleanup commits before queued activations. Each target is revalidated against
live attachment, visibility, all enabled ancestors and the current modal domain immediately before
dispatch; non-focusable focus-preserving targets may still be activatable. The delivered source is
`ActivationSource::Programmatic`, with no fabricated pointer/key payload.

Focus and activation share one bounded transaction drain (256 transitions), normal bubbling and
handler error propagation. Failed events, commands, hooks or frame transactions discard remaining
focus/activation requests together. An accepted activation is a frame-recording barrier just like
observable focus cleanup, so screenshots and presentation cannot cross the callback. No-op focus
requests cannot swallow a later activation. This is the common native primitive for independently
implemented associated labels and composite controls; the target's cancelable/read-only/disabled
activation handler remains authoritative.

### Pressed button semantics

`Widget::semantic_pressed` and `SemanticsHandle::set_pressed/clear_pressed` expose a live,
optional button state independently of checked or selected. Ordinary push buttons retain None;
false is an explicit unpressed toggle. Automation snapshots, waits, assertions, element queries
and failure artifacts preserve this distinction. Native Button accessibility maps it to the
platform toggle state while retaining Button role and ordinary invoke/focus policy. Checkbox
mixed state and tab selection keep their existing meanings. This adds the missing native semantic
boundary for an independent shadcn Toggle instead of representing it as a checkbox.


Navigation landmarks use `SemanticRole::Navigation`. A navigation item publishes
`semantic_current_page` separately from `semantic_selected`, checked state and focus.
The live source enters both automation snapshots and the native AccessKit tree, where true
maps to `AriaCurrent::Page` and false/cleared state omits that attribute. This supplies the
actual pagination contract instead of misreporting a current page as a selectable option.
Hidden items still leave the semantic domain; clearing the metadata retires the old source.

Both normal and owner-resolved primitive scene updates refresh hidden-node routing before
returning early. A static or reactive visibility-source replacement can change the cell identity;
skipping that refresh left a previously visible root in the native semantic tree. The shared scene
update fixes the cause, without special handling for navigation or automation-only filtering.


Radio composites expose the dedicated `RadioGroup` role and live optional `required` metadata.
`semantic_required` declares a requirement without choosing a validation/submission policy.
`semantic_disabled` separately declares ARIA-style unavailability while preserving authored native
focus and routing capability. The pinned Base Radio span needs this: its disabled selected item
remains a Tab focus target but cannot change value. Component handlers still guard their actions.
Snapshots suppress invoke/value/expand actions, retain focus capability, and carry semantic
disabling through descendants and subtree snapshot ancestors. `Widget::set_enabled(false)` continues to block
native input and focus for the complete subtree; semantic false never re-enables it.

Composite descendant-order caches use `LayoutTree::scope()` plus `structure_generation()`. IDs are
window-local, so equal raw IDs in different windows cannot establish membership. The opaque scope
survives moves and cannot alias another tree while retained. Compare the topology generation only
within that scope; failed construction restores its previous topology generation. This lets a
prepared composite avoid repeated subtree traversal on ordinary paint/value changes.

Native accessibility dispatch uses the same per-action availability as the published tree. A
semantic-disabled but focusable node still accepts Focus; activation, expansion and value mutation
remain blocked. This removes the old blanket disabled check that contradicted its Focus action.


### Independent transient-surface focus policies

`EventCtx::activate_focus_scope_with_options` separates sequential Tab trapping, rejection of
external focus requests, background-pointer blocking, and accessibility-tree isolation. Defaults
retain a hard modal boundary. Browser-style dialogs can trap Tab and hide background semantics
while permitting application-directed focus elsewhere; a non-modal surface can retain its own
entry/return/Escape lifecycle without replacing any of those domains. The top live lifecycle scope
owns Escape even when an outer scope supplies the effective keyboard or pointer boundary. An
outer dismiss scope cannot consume that nested surface's Escape.

Entry defaults to the first tabbable live descendant and falls back to a focusable popup root.
Programmatic-only (`SKIP_TAB`) nodes do not win over form controls. `FirstFocusable` remains
available for surfaces that intentionally include their root. An explicit target is constrained by
the active request boundary, rather than by an untrapped popup box. Re-activation updates policies
without moving a valid existing owner; introducing a restrictive boundary enters it if necessary.

`Preserve` leaves the current owner and modality intact. Its deferred Tab entry can pass through
external sequential controls until it enters the surface, while still respecting enclosing traps.
A restrictive scope grants that exception only to the retained owner and its sequential successors;
it never authorizes a new external programmatic request. Entering the popup or an unrelated focus
change retires the exception. Hidden/disabled ancestry still invalidates an owner.

Return policy can restore the captured owner, choose a live explicit target, or make no focus
request. The latter is distinct from clearing focus: a live descendant retains focus until removed.
Return requests validate against the surviving hierarchy at dispatch. If an outer owner retires
before its dependent, its effective return policy (including suppression) travels along that
dependency; an unrelated surface's return target is not rewritten. Pointer generations retire only
when the actual registered pointer boundary changes, including a hidden boundary awaiting cleanup;
opening/closing a pointer-transparent scope does not cancel a background gesture.

These are shared scene policies, not shadcn-specific offsets or application workarounds. Semantic
coverage includes all independent policy combinations, nested scopes, unmount ordering, initial
and final targets, deferred entry, missing/disabled targets and idempotent updates. A component
still evaluates its own close reason and default return policy (for example, respecting focus that
has intentionally moved outside) before requesting unconditional restoration.


Document/dialog headings use SemanticRole::Heading and an optional positive heading level.
The level is a NonZeroUsize, so an invalid zero cannot enter retained metadata; it is independent
of visual font size/weight. Scene snapshots preserve it and the native accessibility adapter
publishes AccessKit Heading + level without manufacturing focus or an invoke action. This fills
the missing semantic primitive needed by Base Dialog.Title's h2, rather than substituting a label
or styling ordinary text to look like a heading.


### Exit-start isolation versus final focus restoration

`EventCtx::suspend_focus_scope(root, return_focus)` releases a transient scope's keyboard/request,
pointer, semantic and Escape policies at exit-start without moving its current focus. The record
retains the original return chain until deactivation or actual node removal. A suspended inner
surface no longer masks an active parent's Escape handler even while its content remains mounted.
Re-activation resumes entry policy without recapturing a different opener. Repeated suspension is
idempotent; pointer generations change only when the registered pointer boundary actually changes.

This separates two source-observed lifetimes: Base Dialog's closing popup remains focused during
its 100ms exit, but its background isolation and nested Escape ownership end immediately. Merely
zeroing the policy flags kept a closing child as the top lifecycle scope; deactivation restored
focus too early. Suspension fixes that lifecycle model rather than delaying keyboard events.
Inactive records still carry ancestor return dependencies when a parent is removed first.

BuildContext exposes the same activate/suspend/deactivate operations for committed scopes during
prepare/unmount, and both contexts expose the committed focused_element. Application-owned state
changes therefore use the ordinary lifecycle without a synthesized click. First entry should use
Mounted, after descendant scene targets have registered; unavailable/unregistered roots are rejected.


Automatic entry requests carry their owning scope. A request queued before immediate exit cannot
later focus (or clear focus for) that inactive surface. An explicit application request that
replaces it remains independent and still dispatches normally. A failed-first rapid open/close
regression verifies the distinction; dropping every pending focus request at exit would hide the
symptom while discarding legitimate user work.


### Cancelable focus-out dismissal

FocusScopeOptions::dismiss_on_focus_out is opt-in and independent of trapping, request rejection,
pointer boundaries, semantic isolation and Escape. A real transition from a descendant to a live
outside focus target appends DismissRequested(FocusOut) after normal Blurred/Focused delivery.
The scope remains active: its owner decides whether to accept the request or veto it. Both pointer
and sequential/programmatic focus use this one transition path, without an extra focus request.

The top live scope shields parent scopes even when its own flag is false. Suspension disables
this policy with the other exit-start boundaries. Internal moves, modality-only notifications,
focus clearing/window blur, and an initial preserved owner already outside do not request closing.
Components still exempt their own associated triggers/ancestor targets and preserve deliberately
external final focus according to their public contract.

This fills the missing event boundary for a native non-modal popup; polling focused state during
render would miss intermediate focus transactions and accidentally close initially preserved
focus. The scene evaluates the policy only on actual owner changes, with no per-frame tree work.
Semantic regressions cover ordering, cancellation ownership, Tab/pointer/programmatic paths,
preserved/cleared/internal focus, live disabling, suspension and nested shielding.


Focus-out requests carry FocusOrigin (pointer, keyboard traversal with direction, programmatic,
scope entry or restoration). Visible-focus styling cannot identify the operation: a programmatic
request may be keyboard-visible. This lets a component implement its actual dismissal contract
without treating every visible external focus as a Tab exit. The pinned Base Dialog reference
keeps programmatic external focus and a backward move to its trigger; its forward Portal guard
requests focus-out closing and preserves the following control.

FocusScopeOptions::tab_anchor projects an untrapped portaled subtree immediately after its logical
anchor in keyboard order, without moving layout/paint/semantic owners or creating fake guard nodes.
Outer-before-inner projection preserves nested portal order within enclosing traps. A missing,
unavailable or self-contained anchor keeps ordinary tree order. Programmatic-only candidates are
projected before sequential filtering, so a focused popup/root keeps its correct continuation.
This fixes the controller-location root cause of wrong forward/backward traversal. Projection runs
only on Tab; ordinary frames and programmatic focus do not allocate or traverse this order.


Controlled-element relationships use `Widget::semantic_controls` / `SemanticsHandle::set_controls`.
They reach both automation snapshots and AccessKit's native controls relation. Like labels and
descriptions, published relations preserve source order while dropping duplicates, self references,
hidden/stale targets and nodes outside the active semantic domain. Clearing a relation removes it
from the next snapshot. This fills the missing SDK relationship for disclosure buttons and other
composites; it does not change layout, input policy or the layout engine.

Named disclosure panels use `SemanticRole::Region`, mapped to AccessKit's Region landmark.
Their `labelled_by` relationship remains separate from a controller's `controls` relationship.


### Paragraph semantics

`SemanticRole::Paragraph` is an explicit non-control container and maps to AccessKit Paragraph.
It preserves child text and follows ordinary subtree visibility. It does not acquire focus,
activation or editing behavior merely because the paragraph container is exposed. Native text
libraries use this for actual paragraph blocks rather than mislabeling them as buttons/groups.


### Hyperlink role and destination metadata

`SemanticRole::Link` maps to the native AccessKit Link role. `semantic_url` /
`SemanticsHandle::set_url` publish static or computed destination text separately from name and
value; `clear_url` removes it. Snapshots own the captured string, and native incremental updates
include address changes/clears without replacing the control. Addresses are preserved verbatim,
including relative paths, fragments and empty strings. Metadata does not navigate, parse a URL,
force focus, register activation or choose a keyboard policy. A component authors those behaviors.
An otherwise generic node with only address metadata stays generic (native Group so it remains
addressable), with no invented hyperlink/control semantics. Hidden subtrees remain omitted.

Replacing/clearing an address releases the old computed source outside the metadata borrow and
after publishing the replacement. Application destructor reentry cannot observe a held borrow or
be overwritten by a later stale property assignment. Public composition and native adapter tests
cover source replacement, live addresses, immutable snapshots, hidden nodes and incremental clears.
These are renderer metadata capabilities used by native hyperlink components, not a button
compatibility adapter or a component-local layout workaround.


Hyperlink-to-placeholder reconfiguration uses `InteractionHandle::set_activation_target(false)`
and `set_focus_target(false)` independently, preserving availability and hover/raw-input policy.
An activation callback may remain registered while its capability is revoked; it must no longer
be advertised/invoked as a semantic action. Reenabling restores the same native target. Clearing
a widget's cursor with `clear_cursor_icon` resumes ancestor/default resolution, rather than
forcing the system arrow. The public link regression covers these capability changes without
remounting the node or disabling its surface. Actual link/placeholder components still author
role, destination, keyboard policy and routing separately.


`SemanticRole::AlertDialog` maps to the platform's distinct alert-dialog role, retaining its
name, descriptions and explicit modal metadata. It is neither a generic Dialog alias nor a
standalone urgent live Alert. The role declaration does not install actions, move focus or
create modal boundaries: a native modal controller owns those policies. This supplies the role
required by a real confirmation dialog without simulating it through an assertive text message.

### Non-consuming transient dismissal

`DismissScopeOptions::consume_outside_pointer` defaults to true for consumed menu-style dismissal.
A nonmodal popover may set it to false: an outside press first publishes DismissRequested, then
routes the same real press to its hit target. Its captured release activates normally even if the
close is controlled or vetoed. No overlay, synthetic click, re-hit-test or event forwarding is used.
Automation target validation observes the same policy. Focus and pointer boundaries remain
independent; this option does not bypass a modal pointer scope.

Committed transient scopes can update through BuildContext as well as EventCtx. Initial entry
belongs in Mounted. Deactivate dismissal at exit-start, and replace allowed peer targets with
`set_dismiss_scope_pointer_targets` when peer ownership changes, so retired controls do not retain
an exemption. Scene removal remains the final cleanup. The press/release regression fixes the
input routing seam rather than compensating in a component.

`DismissPointerEvent::Click` opts into intentional mouse-click dismissal: it records only an
outside primary press against the existing scope and waits for its matching outside release.
An inside-to-outside drag, outside-to-inside release, cancelled capture, replaced scope, or new
modal pointer generation cannot close a surface with an older press. Keyboard focus changes from
the original press are still delivered first. Non-consuming clicks retain the target's real
MouseUp/activation; consuming clicks retain MouseUp cleanup but suppress activation. Press remains
the default (including all existing menu behavior). This implements the pinned Base Popover's
mouse timing instead of rewriting its focus-out reason in the component.

`FocusScopeOptions::pointer_passthrough` preserves one live external control subtree through a
modal pointer boundary (for example, an anchored popup's active trigger). This does not change
focus-request restrictions, Tab trapping, semantic isolation, or document scroll locking. Missing,
disabled and retired anchors do not qualify. A nested cutout cannot escape a structural ancestor's
modal pointer boundary. Changing this target advances the pointer-boundary generation and retires
old hover/captures. On scope entry, a live held press in its explicit cutout may carry forward from
the immediately preceding generation, preserving press-drag-release controls whose trigger opens
the popup. Invalidated older presses never revive; disabled anchors, restrictive structural modal
ancestors, suspension and deactivation retain cancellation. This fixes the source of the first-move
cancellation rather than forwarding synthetic mouse events in Select. No full-window backdrop with
a component-specific forwarding path is needed.

### Window pointer observation

BuildContext::pointer_observer(owner, callback) returns a disabled PointerObserver. set_enabled
opts into actual window mouse-move observations after ordinary target dispatch, including blank
areas and portal gaps. It creates no hit surface and does not consume, forward or synthesize
input. Only enabled observers participate; stable delivery clones one Rc list, with no per-move
list allocation. Disabled/hidden/retired owners are unavailable. Enable changes invalidate older
copied entries, so disable/re-enable during dispatch waits until the next move. Independent
listeners still receive the event after another fails/panics, and failures return to the native
input boundary. Node/window teardown releases callback captures even when handles survive.

The observation's borrowed WindowPointer contains position and the actual frontmost hit target;
is_within(owner) resolves its real ancestry. Components must not guess hover ownership from
bounding rectangles (overlapping/covered controls can share those bounds). EventCtx::pointer()
provides the same current view during local and stationary-refresh handlers. Views cannot outlive
the current input transaction. This keeps geometry tracking separate from hit/dispatch ownership.

Render-action wrappers install their composed hover handlers after configuring the underlying
control. BuildContext::hovered_scope/hovered_out_scope provide weak HandlerScope markers: if a
child reconfiguration cleared events, the wrapper reinstalls; if it preserved them, the wrapper
reuses its current-configuration callback slot. Markers die with their exact handler group, even
while an old dispatch snapshot exists, and cannot retain callback resources. This fixes composed
Popover triggers losing their hover listeners to Button's full reconfiguration without accumulating
retired no-op handlers in arbitrary custom render actions.


Tab content publishes SemanticRole::TabPanel rather than Generic/Region. The platform adapter
maps it to the native tab-panel role and preserves its labelled-by relation and explicit focus
capability; it does not infer activation. The separate role closes a missing primitive needed
by independent tab components. A failed-first adapter regression checks label/focus metadata
and absence of a Click action, so this is a semantic root fix rather than a component alias.


Render adapters may compose hover, focus, blur and mouse-down handlers on the same native root.
BuildContext's hovered_scope, hovered_out_scope, focused_scope, blurred_scope and mouse_down_scope
return weak markers for the exact installed callback group. A wrapper installs after its authored
control configures and reinstalls only when that marker retires. Clearing/replacing callbacks
invalidates the old marker even if an earlier dispatch snapshot survives; a new group never
resurrects it. This prevents both lost Tooltip behavior after render-action reconfiguration and
duplicate open/focus/press proposals across retained configurations. The queries are window-local
and do not retain callbacks or an element. Core regression tests cover each independent group,
replacement, copied dispatch views, node removal and colliding IDs in another window.


Native render adapters that only observe focus use BuildContext::observe_focused/observe_blurred.
These validate the live candidate owner, register the ordinary typed event group and return its
HandlerScope without adding FOCUSABLE/PRESSABLE or acknowledging focus for another owner.
Widget::on_focused/on_blurred intentionally opt a real control into focus capability; applying
those to an authored anchor placeholder changed keyboard and pointer behavior. Observations keep
input eligibility with the authored widget. Group replacement, copied dispatch, owner removal and
window teardown use the existing exact HandlerScope lifetime rules rather than a second registry.


Static document tables publish Table / RowGroup / Cell / Caption roles, alongside the existing
Row and ColumnHeader / RowHeader roles. They map directly to native accessibility roles and do
not imply Grid keyboard navigation, focusability, activation, selection or virtual scrolling.
A Table's explicit item_count is a row count, as for Grid, while List retains size_of_set.
Using Grid for every table changed the accessibility contract; these distinct roles fix that
missing semantic primitive rather than adding component-specific aliases. The adapter regression
checks all four roles, structural row metadata and absence of automatically invented actions.


SemanticRole::Image maps to the native Image role and keeps its alternative name. It does not
install focus, activation or navigation. Decorative images explicitly exclude their semantic node;
an empty name alone is not a request to turn a picture into a control. This supplies the image
primitive required by independently implemented image/fallback widgets. The adapter regression
checks the actual native role/name and absence of invented actions.


### Pointer press metadata

`MouseDown.modifiers` carries the modifier state supplied with the native or automation press,
for every button and through bubbling and non-consuming dismissal scopes. It does not read the
later release state. `Clicked` and ordinary pointer `Activated` retain their release-time policy.
This closes an input-data gap for controls that act on mousedown, such as native Select triggers;
applications need no synthetic click or guessed empty modifier set. Scene and bubbling regressions
cover the actual press dispatch.


### Pointer release snapshots and cancellation

`MouseUp` carries release-time `modifiers` independently of the matching press. Its `cancelled`
flag distinguishes real releases (including outside releases) from native capture loss and
explicit/automation press cancellation. Cleanup without a native release uses empty modifiers.
All buttons follow this contract; bubbling changes only the current owner and preserves the
press target, release position, modifiers and cancellation bit. Gesture components must reject
cancellation as a commit even when the pointer still happens to cover an eligible target.
This fixes missing event provenance at the native boundary, rather than inferring cancellation
from geometry or reading mutable keyboard state later during dispatch.


### Immutable focus origin

`Focused::origin` records the actual `FocusOrigin`, including forward/reverse keyboard navigation,
programmatic requests, pointer focus, scope entry and restoration. `focus_visible` remains only
an affordance policy: programmatic requests may also reveal a ring and cannot be treated as Tab.
Both the origin and previous-owner snapshot survive bubbling/retargeting and subsequent focus
requests. Select uses this to distinguish reverse Tab through its portal boundary from a scripted
move back to its trigger. This fixes missing event provenance rather than guessing from the current
scene state or changing the scene's ordered blur/focus/dismiss dispatch.

### Immutable pointer movement

MouseMove preserves movement_x/movement_y in logical coordinates, measured between dispatched
moves in the same window; the first move has a zero delta. The scene advances this baseline
even with no hovered target and during captured gestures. Non-move position synchronization
and layout/visibility hover reconciliation do not consume or manufacture motion. Bubbling
changes only the event owner and retains the original coordinate/movement payload.

This primitive fixes Select scroll-arrow entry: comparing positions after Hovered had already
recorded the current position discarded the first real move. Native controls can now implement
a movement-only hover policy directly, without per-control position caches or global listeners.


### Popup kinds and multiple-selection containers

`Widget::semantic_has_popup` / `SemanticsHandle::set_has_popup` declare `SemanticPopup`
(Menu, ListBox, Tree, Grid or Dialog) independently of role, expansion state and available actions.
`semantic_multiselectable` / `set_multiselectable` publish an optional live container policy,
independently of currently selected children. Absence, false and true remain distinct snapshot
facts; clearing withdraws the old source. Neither declaration installs focus or mutation handlers.
These supply missing native facts for independently translated Select and other composites.
The scene reads these sources into immutable snapshots, failure artifacts retain them, and the
AccessKit adapter publishes popup kind and its multiple-selection flag. Incremental publication
changes only the affected native node; an unchanged policy adds no accessibility work. Native
adapters represent both absent and explicit false multiple-selection policy by a cleared flag.

### Non-mutating text range queries

Inline hit/focus consumers may query `Text::range_rects` after layout preparation. These are
logical selection boxes; consumers own clipping to their paragraph viewport. Querying a link
range must not replace the user's selection, rescan source text into a separate shaper or
force a render. The complete source remains in the retained buffer, independently of an
ellipsized visible glyph view. Pending/hidden/invalid queries return None instead of stale boxes.


### Explicit automation focus affordance

`AutomationElement::focus()` keeps programmatic focus keyboard-visible by default.
`focus_with_visibility(bool)` chooses the visible affordance independently of focus ownership
and immutable `FocusOrigin::Programmatic`. A false value must not be translated into Pointer
origin or skip ordinary focus/blur dispatch. This lets external native control libraries verify
focus-driven work (for example revealing a clipped anchor) independently of ring paint.
The recordable `UiAction::FocusElement` stores `focus_visible`; frame deferral preserves it.
Typing and native accessibility focus keep their existing visible affordance. Both values share
normal target validation and focus transaction stabilization; unavailable targets still fail.
A regression checks the actual queued atomic requests for default, hidden and visible focus.


### Explicit logical semantic children

`Widget::semantic_node_ref()` creates a weak reference to the existing widget's metadata.
`SemanticsHandle::set_logical_children(SemanticChildren)` replaces the ordinary visual-child
projection with an ordered logical tree; clearing it restores ordinary visibility traversal.
This fixes native select options disappearing from accessibility whenever their popup was closed,
or an option had no painted row. It is a root-cause separation of logical ownership from painting,
not a global exception for hidden UI. No extra widgets, layout allocations, glyphs or hit regions
are created. Static arrays/vectors and computed live child sources use the same projection.

Only live layout descendants of the declaring owner are accepted. Duplicate, self, detached,
foreign and retired references are omitted. References are weak, so even accidentally cyclic
metadata declarations cannot retain widgets; strict layout ancestry additionally prevents cycles
in the published tree. Logical trees explicitly replace skipped structural wrappers; exclusion
and disabled metadata on the declared logical ancestors and nodes remain authoritative. The
normal outer owner's visibility and modal semantic domain still bound the complete tree.
A visually hidden logical node receives empty bounds and no painted input capabilities, including
after its previously visible row disappears. Native/automation actions are not authorized by the
presence of metadata. Existing visible row geometry and action contracts are reused when present.
Explicit logical-node presence is distinct from painted visibility; pointer automation still
requires valid bounds and the real hit route. Semantic-only disabled state propagates through the
logical hierarchy. Snapshots remain lazy and ordinary visual trees require no ancestor scanning;
only explicitly owned edges validate their live layout ancestry.

`MenuListPopup` and `MenuListOption` preserve native single-select semantics through AccessKit,
separately from `ListBox` and `ListBoxOption` used by multiple select. Roles alone grant no actions.
Regression tests exercise real never-painted widgets, live reordered state, stable identities,
previously painted bounds withdrawal, invalid ownership and ordinary hidden-subtree exclusion.


### Logical exposure versus native presentation visibility

`AutomationNode::visible` records the widget's actual visibility independently of logical
ownership, bounds and input capabilities. A zero-extent visible owner is still visible; do not
infer hiding from rectangle size. Explicit logical children can remain exposed internally while
`visible` is false. The native adapter retains their IDs and publishes AccessKit's hidden flag,
so a closed popup is not reported as an on-screen native list. A hidden node cannot become the
native focus target. Opening/closing updates hidden flags through ordinary incremental tree
publication, without dropping logical children or allocating another hierarchy. This fixes the
root cause found by actual Windows UIA inspection: the logical select popup was advertised as an
on-screen list while closed. Real-widget regressions cover never-painted rows, both presentation
directions, preserved logical identity, and geometry-independent zero-extent visibility.


A `Visible` automation wait tests `AutomationNode::visible`, not mere semantic presence. An owned
logical option can be found in the snapshot while its popup is closed; that must not complete a
visibility wait early. Bounds are not the visibility predicate: a visible zero-extent owner remains
visible. A failed-first regression covers both states. Absence/existence queries retain their
semantic-presence contract, independently of presentation waits.


### Composite native focus and activation ordering

Composite options can register `Widget::on_accessibility_focus_requested` while preserving pointer
focus and staying out of Tab traversal. This independent native capability can accept a no-op
focus request, like a browser HTML option. `drop_events` removes it. A live metadata handle exists
from first registration, so later semantic availability changes are visible before another layout.

`SemanticsHandle::set_accessibility_activation_focus` names the input owner to establish before
native semantic activation. Focus/blur callbacks complete before the original native activation,
with one focus attempt even if a callback redirects focus. A changed/retired target relation or an
unavailable current action is rejected after callbacks. Ordinary controls keep their existing
activation path, and pointer activation never consults this native-only policy.

Native Select browser evidence requires real owner input focus during system selection. Reporting
an active option does not mean the input owner lost focus: AccessKit projects the owner's active
descendant as system focus. No second virtual-focus state or parallel input owner is retained.
Popup/listbox owners publish their current active descendant themselves. The native tree omits
active links to unpainted logical rows, while preserving the internal logical relationship. Visible
zero-size targets remain valid; presentation visibility, not an empty rectangle, decides this.

Visibility references used by input and native focus follow the owning property's current binding.
A former `Rc<Cell<bool>>` reference kept pointing at the previous source after `visible(false)` or
rebinding, so a queued focus request could enter an already-hidden primitive before layout. The
read-only live property alias fixes this root cause without mutating the retired state, subscribing
another observer or adding a frame. It allocates its binding indirection only when requested;
ordinary property reads and state subscriptions keep their existing path. Property clones have
independent aliases, and captured visibility handles follow subsequent replacements immediately.


## Pointer targeting independently of availability

`PointerEvents::{Inherit, Auto, None}` is an authored hit policy. Use
`Widget::set_pointer_events` or the retained `InteractionHandle` setter. `None`
removes ordinary pointer targets while preserving focus, Tab order, keyboard and
native activation. Descendants may explicitly restore targeting with `Auto`;
those hits retain pointer-inert ancestors in the event path. Actual `set_enabled`
disability, visibility and clips remain independent gates that Auto cannot bypass.
The dynamic host now checks its own availability as well as its descendants: a
failed-first regression showed that directly hitting a disabled DynChildren root
previously still reached an enabled child.

Generated static composition, runtime children, primitive leaves and scrollbar
parts share this policy. Physical portal surfaces reset inherited pointer targeting
before applying their own declarations. Their logical owners do not supply a CSS
pointer inheritance domain. The default Inherit path adds no allocation or tree walk;
a hit result carries one boolean and nested passes restore it on success or returned
error. As with a partial hit path, discard a result if a hit implementation panics.
Property updates request redraw only when their value actually changes and do not
dirty layout, change semantic capabilities or rebuild nodes.

Custom hit implementations use `Widget::can_hit_test` before traversing children,
`BoxHitTestResult::with_pointer_events` for their authored physical subtree, and
`Widget::can_target_pointer` for leaf candidates. A real child hit adds ancestor
entries independently of whether those ancestors are leaf targets. Standard leaf primitives share
`elements::geometry::hit_test_leaf` for pointer eligibility, clipping and input availability.
Each shape keeps its own containment predicate, including edge and transform semantics.
Keep clips, transforms and painter order in their normal paths. Do not emulate pointer-only
inertness with `set_enabled`, which also removes focus and semantic activation.


The pointer-events checkpoint passes 1,438 Release tests across gfx_ui and its macro
crate (one existing ignore), formatting and strict all-target Release Clippy. Nine
focused regressions cover direct/static/runtime/aliased composition, actual clips,
physical portals, native availability, retained handles and error restoration. The
separate shadcn Label browser/native integration remains its own acceptance gate.

## Cursor declaration invalidation — 2026-11-04

Authored cursor replacement/removal, native availability and pointer targeting changes mark only `CommonFlag::POINTER_DIRTY` plus the window
redraw signal, and unchanged assignments do neither. Both ordinary and owner-projected scene
finalization consume that bit and request one stationary hover/cursor reconciliation after the
committed frame. There is no layout/style invalidation, paint-cache invalidation, synthetic
MouseMove, per-widget timer, second hit traversal or reactive-source scan. The old setter only
changed its local value, leaving a stationary pointer stale indefinitely.

Disabled surfaces normally retain the existing strong availability gate. An explicit Auto
cursor declaration may participate in Scene's native cursor query; it never restores focus,
activation or child input. The same hit path preserves geometric dismissal ancestry while its
input-blocked marker prevents ancestor click-through. A new query, pointer reset or boundary
observation retires that marker. This fixes disabled Auto controls whose cursor incorrectly
fell through to an ancestor. Regression tests cover stationary replacement/removal, unchanged
assignments, painter-order occlusion, modal dismissal/focus, disabled dynamic roots, ordinary
availability policies and hidden surfaces. These are shared input fixes, not Label-specific rules.

The cursor checkpoint passes 1,442 Release tests across gfx_ui and its macro crate,
with one existing ignore, formatting and strict all-target Release Clippy. Native
window tests run serially because they share desktop window resources. Three focused
failures were observed before their production fixes: missing cursor declaration
invalidation, disabled Auto cursor fall-through, and stationary retained availability.


### Controlled popup active descendants

`ComboBox`, `EditableComboBox` and `TextField` may identify an active row in an explicitly
controlled composite popup, even when the popup is outside the input's semantic subtree.
The controller publishes `semantic_controls` and `semantic_active_descendant`; the popup
must be exposed in the same snapshot and support active-descendant semantics. The target
must be an owned descendant of that popup. This follows
[WAI-ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/#aria-activedescendant).
It fixes an overly strict same-subtree check; do not reparent the layout or semantic tree
solely to work around it. Hidden, excluded, missing and unrelated targets remain rejected.
Disabled but exposed options remain valid virtual navigation targets; activation policy
is independent. Other controller roles retain the ordinary owned-descendant requirement.

Editable native inputs use `EditableComboBox`, preserving text/IME shortcut classification.
Options use `on_activated_preserving_focus`; an ordinary `on_activated` registration would
make them focusable and place them in the window's native focus traversal.
