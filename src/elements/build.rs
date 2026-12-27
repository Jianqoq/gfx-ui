mod construction;
mod root_peers;
#[doc(hidden)]
pub use root_peers::{
    HitPeers, HitRootPeers, JoinedPeers, RenderPeers, RenderRootPeers, RootPeer, RootPeerOrder,
    RootPeerOrders, RootPeers, hit_opaque, render_opaque,
};
mod focus;
mod scroll;
mod text_style;
mod widget_events;
pub use widget_events::{WidgetEventBindings, WidgetEventWriter};
mod window_layout;
use crate::rendering::recording::Recording;

use std::time::Instant;
use std::{cell::Cell, rc::Rc};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    fmt::Debug,
    hash::{Hash, Hasher},
};

use indexmap::IndexMap;
use taffy::Size;

use crate::{
    command::{Command, CommandRegistry, Keymap},
    core::{RenderCtx, id::ElementId},
    elements::base::ElementBase,
    errors::TeardownErrors,
    hit_test::result::BoxHitTestResult,
    input::{CursorIcon, Ime, ModifiersState},
    interaction::{
        component_event::{
            Blurred, Clicked, Deselected, DismissRequested, DragEnded, DragStarted, Dragging,
            Focused, Hovered, HoveredOut, LayoutUpdated, LayoutUpdatedAfterVisible, Mounted,
            MouseDown, MouseMove, PosUpdated, ScrollBy, ScrollToIndex, Selected, ViewportResized,
            VisibleChanged, Wheel,
        },
        flags::Interaction,
        keyboard::input::KeyInput,
        mouse_handler::MouseButton,
        spatial_index::ClipRegion,
    },
    layout::{LayoutTree, tree::LayoutCandidateTransaction},
    motion::binding::manager::MotionManager,
    scene::{event_ctx::EventCtx, event_hooks::EventHooks, scene::Scene, scene_ctx::SceneCtx},
    semantics::{
        SemanticBool, SemanticCount, SemanticNumericRange, SemanticOrientation, SemanticPopup,
        SemanticRole, SemanticText, SemanticValue, SemanticsHandle,
    },
    text_sys::family::Family,
    utils::flags::common::CommonFlag,
    var::StateCell,
};

pub struct BuildContext<'a> {
    pub tree: &'a mut LayoutTree,
    pub font_system: &'a mut cosmic_text::FontSystem,
    pub default_font: Family,
    pub(crate) redraw_signal: &'a Rc<Cell<bool>>,
    pub(crate) event_hooks: &'a mut EventHooks,
    pub(crate) command_registry: &'a mut CommandRegistry,
    pub motion_manager: &'a mut MotionManager,
    pub scene: &'a mut Scene,
    pub caret_blink_timer: &'a mut Option<Instant>,
    pub(crate) scale_factor: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BuildCandidateTransaction {
    layout: LayoutCandidateTransaction,
    redraw_requested: bool,
    caret_blink_timer: Option<Instant>,
}

impl BuildContext<'_> {
    /// Defer a composite's keyboard activation of a virtual-focus target to the current
    /// event or frame dispatch boundary, retaining focus on the composite.
    ///
    /// The target needs an activation registration now. Visibility, enabled attachment and
    /// the active modal domain are checked at dispatch, after pending layout and focus work.
    /// Use a side-effect-free guard to confirm that the original action is still current.
    /// The target's normal activation callbacks and cancellable default action then run
    /// with a keyboard source.
    pub fn defer_keyboard_activation(
        &mut self,
        target: ElementId,
        still_current: impl FnOnce() -> bool + 'static,
    ) -> bool {
        if self.tree.node(target).is_err() || !self.event_hooks.has_activation_handler(target) {
            return false;
        }
        self.scene.defer_keyboard_activation(target, still_current);
        self.redraw_signal.set(true);
        true
    }

    /// Apply owner-scoped descendant cross-axis alignment without replacing authored bindings.
    pub fn set_child_alignments(
        &mut self,
        owner: &impl Widget,
        declarations: impl IntoIterator<Item = (ElementId, Option<taffy::AlignSelf>)>,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self
            .tree
            .set_owned_child_alignments(owner.id(), declarations)?
        {
            let dirty = owner.get_base().get_common_dirty();
            dirty.set(dirty.get() | crate::utils::flags::common::CommonFlag::LAYOUT_DIRTY);
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Physical backing pixels per logical layout unit for the current window.
    /// Local element transforms do not change this monitor/window scale.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Reconcile structural layout inputs after the entire widget tree has prepared and all
    /// accepted dynamic mutations are visible. The observer reads the committed tree and may
    /// update bound state. Return true if a layout input consumed earlier in this attempt changed.
    /// The same frame then repeats preparation before computing or presenting layout.
    /// Registration belongs to the native owner and is released on removal or rollback.
    pub fn on_layout_inputs_prepared(
        &mut self,
        owner: ElementId,
        observer: impl Fn(&BuildContext<'_>) -> anyhow::Result<bool> + 'static,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        if !self.event_hooks.layout_input_observers.contains_key(&owner) {
            self.on_unmount(owner, move |ctx| {
                ctx.event_hooks.layout_input_observers.remove(&owner);
                Ok(())
            })?;
        }
        self.event_hooks.layout_input_observers.register(
            owner,
            Rc::new(crate::scene::event_hooks::Handler::new(observer)),
        );
        Ok(())
    }

    pub(crate) fn reconcile_layout_inputs(&self) -> anyhow::Result<bool> {
        let observers = self.event_hooks.layout_input_observers.snapshot();
        let mut changed = false;
        for (_, group) in observers.iter() {
            for observer in group.callbacks() {
                changed |= observer(self)?;
            }
        }
        Ok(changed)
    }

    /// Register a reusable callback at a live local owner. Request it through the returned handle.
    /// Delivery occurs before layout on the next real frame, once across stabilization retries;
    /// callbacks queued by delivery wait for the following frame. Capture/offscreen relayout alone
    /// does not deliver it. Owner removal cancels pending work and releases application resources.
    pub fn frame_callback(
        &mut self,
        owner: ElementId,
        callback: impl Fn() -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<crate::frame::FrameCallbackTrigger> {
        let lease =
            self.scene
                .frame_callbacks
                .register(owner, self.redraw_signal.clone(), callback);
        let trigger = lease.trigger();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(trigger)
    }

    /// Observe real window pointer moves after ordinary target dispatch, without a hit surface.
    /// The handle starts disabled and supports cheap enable/disable. Owner removal retires both
    /// the registration and callback resources, including retained handles and copied dispatches.
    pub fn pointer_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowPointer<'event>) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::PointerObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let lease = self.scene.pointer_observers.register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe resolved pointer hits after moves and committed stationary hover refreshes.
    /// Use `WindowPointer::is_hover_refresh` to distinguish inspection from real input.
    /// The disabled-by-default handle retires with its owner. Mounted owners can inspect a hit
    /// outside their subtree or active modal scope so that they can clear retained hover state.
    pub fn pointer_hit_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowPointer<'event>) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::PointerObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let lease = self
            .scene
            .pointer_hit_observers
            .get_or_insert_with(Default::default)
            .register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe global button transitions after ordinary dispatch, including releases outside
    /// the owner. Live hidden/disabled owners still receive cleanup; unmounted owners do not.
    /// This creates no hit surface and does not change ordinary mouse or move-observer semantics.
    pub fn pointer_button_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(
            crate::interaction::PointerButtonEvent<'event>,
        ) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::PointerButtonObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let lease = self
            .scene
            .pointer_button_observers
            .register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe a window-wide button release after raw input handlers and before click/activation.
    /// A release with no click still arrives. Capture cancellation is reported separately.
    /// The observer starts disabled and retires with its native owner.
    pub fn pointer_release_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(
            crate::interaction::PointerButtonEvent<'event>,
        ) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::PointerButtonObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let lease = self
            .scene
            .pointer_release_observers
            .get_or_insert_with(Default::default)
            .register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe raw primary touch independently of Windows' compatibility mouse gestures.
    /// The disabled initial registration creates no hit surface and retires with its owner.
    pub fn touch_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowTouch<'event>) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::TouchObserver> {
        self.register_touch_observer(owner, callback, false)
    }

    /// Observe the centroid of the contacts in one native touch sequence. Each move describes one
    /// complete frame. The origin route and claim survive changes to the participating contacts.
    pub fn touch_sequence_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowTouch<'event>) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::TouchObserver> {
        self.register_touch_observer(owner, callback, true)
    }

    fn register_touch_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowTouch<'event>) -> anyhow::Result<()>
        + 'static,
        sequence: bool,
    ) -> anyhow::Result<crate::interaction::TouchObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let observers = if sequence {
            &mut self.scene.touch_sequence_observers
        } else {
            &mut self.scene.touch_observers
        };
        let lease = observers
            .get_or_insert_with(Default::default)
            .register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe keyboard input after focus validation and before commands/component handlers.
    /// The disabled initial handle creates no focus/activation surface. Window/input cancellation
    /// is delivered independently of key-up, and owner retirement releases callback resources.
    pub fn keyboard_observer(
        &mut self,
        owner: ElementId,
        callback: impl for<'event> Fn(crate::interaction::WindowKeyEvent<'event>) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<crate::interaction::KeyboardObserver> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let lease = self
            .scene
            .keyboard_observers
            .get_or_insert_with(Default::default)
            .register(owner, callback);
        let handle = lease.handle();
        self.on_unmount(owner, move |_| {
            drop(lease);
            Ok(())
        })?;
        Ok(handle)
    }

    /// Observe whether an existing hover handler group survived a render-action reconfiguration.
    /// Wrappers install after configuring their underlying control, and only reinstall when dead.
    pub fn hovered_scope(&self, owner: ElementId) -> crate::scene::event_hooks::HandlerScope {
        self.event_hooks.on_hovered.scope(owner)
    }
    pub fn hovered_out_scope(&self, owner: ElementId) -> crate::scene::event_hooks::HandlerScope {
        self.event_hooks.on_hovered_out.scope(owner)
    }
    /// Input composition follows the real registration group, including copied dispatch views.
    /// A render adapter can reinstall retired handlers without accumulating duplicate callbacks.
    /// Observe native focus without granting the authored target keyboard focus capability.
    /// The returned marker follows this exact handler group and retires with the owner/window.
    pub fn observe_focused(
        &mut self,
        owner: ElementId,
        callback: impl Fn(&mut EventCtx<Focused>) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<crate::scene::event_hooks::HandlerScope> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        self.event_hooks.on_focused(owner, callback);
        Ok(self.focused_scope(owner))
    }
    /// Observe a committed focus transfer within this owner's layout subtree.
    ///
    /// The callback receives the original focused target after its own focus callbacks.
    /// A change of focus visibility on the same target and an independent window layout
    /// root are excluded. Registration grants no keyboard or pointer capability.
    pub fn observe_descendant_focus(
        &mut self,
        owner: ElementId,
        callback: impl Fn(&mut EventCtx<Focused>) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<crate::scene::event_hooks::HandlerScope> {
        use crate::scene::event_hooks::Handler;

        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let observers = &mut self.event_hooks.on_descendant_focused;
        observers.register(owner, Rc::new(Handler::new(callback)));
        Ok(observers.scope(owner))
    }

    /// Register a local viewport's horizontal arrow action. Return true to contain the key,
    /// including at a scroll boundary. False lets a containing viewport handle it.
    ///
    /// Runs after shortcuts and focused controls. Editing, captured keys and independent
    /// window layout domains retain their own input. Registration grants no focus capability.
    pub fn on_horizontal_scroll_key(
        &mut self,
        owner: ElementId,
        callback: impl Fn(
            &mut EventCtx<crate::interaction::component_event::HorizontalScrollKey>,
        ) -> anyhow::Result<bool>
        + 'static,
    ) -> anyhow::Result<crate::scene::event_hooks::HandlerScope> {
        use crate::interaction::component_event::{
            HorizontalScrollDirection, HorizontalScrollKey, ScrollNavigation,
        };

        self.on_scroll_key(owner, move |ctx| {
            let direction = match ctx.event.navigation {
                ScrollNavigation::Left => HorizontalScrollDirection::Left,
                ScrollNavigation::Right => HorizontalScrollDirection::Right,
                _ => return Ok(false),
            };
            let focused = ctx.event.focused;
            callback(&mut ctx.reborrow(HorizontalScrollKey { focused, direction }))
        })
    }

    /// Register a viewport's default scroll navigation, sharing the focused input route
    /// with horizontal arrow handlers. Unclaimed Space and Shift+Space are page requests.
    /// Return false to chain to the next viewport.
    pub fn on_scroll_key(
        &mut self,
        owner: ElementId,
        callback: impl Fn(
            &mut EventCtx<crate::interaction::component_event::ScrollKey>,
        ) -> anyhow::Result<bool>
        + 'static,
    ) -> anyhow::Result<crate::scene::event_hooks::HandlerScope> {
        use crate::scene::event_hooks::Handler;

        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        let handlers = &mut self.event_hooks.on_scroll_key;
        handlers.register(owner, Rc::new(Handler::new(callback)));
        Ok(handlers.scope(owner))
    }

    /// Observe blur without promoting a placeholder or passive render root into a focus target.
    pub fn observe_blurred(
        &mut self,
        owner: ElementId,
        callback: impl Fn(&mut EventCtx<Blurred>) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<crate::scene::event_hooks::HandlerScope> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)?;
        self.event_hooks.on_blurred(owner, callback);
        Ok(self.blurred_scope(owner))
    }
    pub fn focused_scope(&self, owner: ElementId) -> crate::scene::event_hooks::HandlerScope {
        self.event_hooks.on_focused.scope(owner)
    }
    pub fn blurred_scope(&self, owner: ElementId) -> crate::scene::event_hooks::HandlerScope {
        self.event_hooks.on_blurred.scope(owner)
    }
    pub fn mouse_down_scope(&self, owner: ElementId) -> crate::scene::event_hooks::HandlerScope {
        self.event_hooks.on_mouse_down.scope(owner)
    }

    /// Current window viewport in logical pixels, independent of any element's layout bounds.
    ///
    /// Available once a native or headless frame has supplied its viewport; before that it is None.
    /// Dynamic factories can seed responsive state from this value without waiting for another
    /// resize. Continue observing `on_viewport_resize_before_layout` for subsequent changes.
    pub fn viewport_size(&self) -> Option<(f32, f32)> {
        self.scene.viewport_size
    }

    /// Create one owner-scoped frame failure channel for synchronous model observers.
    pub fn error_reporter(&self) -> crate::errors::FrameErrorReporter {
        self.scene.error_reporter(self.redraw_signal.clone())
    }

    /// Validate the actual widget's window, liveness and current construction candidate.
    /// Unlike a numeric ID, the widget carries its native window identity. Check before
    /// registering resources or changing retained state; validation has no side effects.
    pub fn validate_widget_owner(&self, owner: &impl Widget) -> anyhow::Result<()> {
        anyhow::ensure!(
            Rc::ptr_eq(&owner.get_base().get_redraw_signal(), self.redraw_signal),
            "Widget belongs to another window"
        );
        self.validate_owner(owner.id())
    }

    /// Validate a live local owner before changing an external component's retained model.
    /// During dynamic construction, only nodes owned by that candidate may be changed.
    /// This check installs no resources and does not dirty layout. Retained components must
    /// separately validate their LayoutTreeScope before passing a numeric ID from another window.
    pub fn validate_owner(&self, owner: ElementId) -> anyhow::Result<()> {
        self.tree.node(owner)?;
        self.tree.validate_candidate_owner(owner)
    }

    /// Track both intrinsic inline sizes of an owner's native subtree during layout.
    /// Read the result from its layout node. Clearing the request releases the cached result.
    pub fn track_intrinsic_inline_sizes(
        &mut self,
        owner: &impl Widget,
        enabled: bool,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self.tree.track_intrinsic_inline_sizes(owner.id(), enabled) {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Measure the native subtree at its used width under an indefinite block constraint.
    /// Read the result through the owner's layout node. Opting out clears the cached value.
    pub fn track_intrinsic_block_size(
        &mut self,
        owner: &impl Widget,
        enabled: bool,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self.tree.track_intrinsic_block_size(owner.id(), enabled) {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Measure the subtree's natural height at a supplied border-box width. The visible
    /// layout keeps its own constraints. Use `track_intrinsic_block_size` to restore the
    /// used-width query or clear tracking.
    pub fn track_intrinsic_block_size_at_width(
        &mut self,
        owner: &impl Widget,
        width: f32,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        anyhow::ensure!(
            width.is_finite() && width >= 0.0,
            "invalid intrinsic measurement width"
        );
        if self
            .tree
            .track_intrinsic_block_size_at_width(owner.id(), width)
        {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Group adjacent native in-flow inline children into anonymous rows in a block container.
    /// Logical ownership, events and semantics keep the original direct children.
    pub fn set_block_inline_layout(
        &mut self,
        owner: &impl Widget,
        policy: Option<crate::layout::BlockInlineLayout>,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if let Some(policy) = policy {
            anyhow::ensure!(
                policy.minimum_run_height.is_finite() && policy.minimum_run_height >= 0.0,
                "invalid minimum inline row height"
            );
        }
        if self.tree.set_block_inline_layout(owner.id(), policy)? {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Treat block-axis percentages on direct in-flow children as auto while the box is indefinite.
    /// Removing the policy restores each child's current authored declaration.
    pub fn set_indefinite_child_block_basis(
        &mut self,
        owner: &impl Widget,
        indefinite: bool,
    ) -> anyhow::Result<()> {
        self.validate_widget_owner(owner)?;
        if self
            .tree
            .set_indefinite_child_block_basis(owner.id(), indefinite)
        {
            self.redraw_signal.set(true);
        }
        Ok(())
    }

    /// Set the default behavior of an already activatable widget.
    /// It runs after the full activation route if it is still registered and was not canceled.
    pub fn set_activation_default(
        &mut self,
        owner: ElementId,
        action: impl Fn(
            &mut EventCtx<crate::interaction::component_event::Activated>,
        ) -> anyhow::Result<()>
        + 'static,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        self.event_hooks.set_activation_default(owner, action);
        Ok(())
    }

    /// Release component-owned resources when an element is removed, including failed construction.
    /// Each registration runs once; teardown continues after a cleanup error or panic.
    ///
    /// # Errors
    /// The owner must be live and belong to the active dynamic candidate, if one is being prepared.
    pub fn on_unmount(
        &mut self,
        owner: ElementId,
        cleanup: impl FnOnce(&mut BuildContext<'_>) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<()> {
        self.validate_owner(owner)?;
        self.event_hooks.on_unmount(owner, Box::new(cleanup));
        Ok(())
    }

    /// Default paint policy for subsequently built UI primitives, including dynamic descendants.
    /// Existing elements and data canvases are unaffected. WindowConfig sets this before building.
    pub fn set_pixel_align(&mut self, enabled: bool) {
        self.scene.pixel_align = enabled;
    }

    /// Element currently deferred into the frame's frontmost drag-preview pass.
    #[doc(hidden)]
    pub fn drag_preview_source(&self) -> Option<ElementId> {
        self.scene.drag_preview_source()
    }
}

impl<'a> BuildContext<'a> {
    /// Register a command and its shortcuts at `owner`'s layout-tree scope.
    ///
    /// Focused descendants prefer the nearest registered ancestor. A modal focus scope is a hard
    /// boundary, so window-root commands do not leak into a dialog unless registered there too.
    pub fn register_command(&mut self, owner: ElementId, command: &Command) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(owner)?;
        self.command_registry.register(owner, command)
    }

    /// Register a default action below every authored command on the active focus route.
    /// An authored action claims its ID/gesture even while disabled. Defaults share the normal
    /// modal boundary, keymap overrides and native-owner lifetime; they add no focus surface.
    pub fn register_fallback_command(
        &mut self,
        owner: ElementId,
        command: &Command,
    ) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(owner)?;
        self.command_registry.register_fallback(owner, command)
    }

    /// Mutate or inspect this window's validated user shortcut overrides.
    pub fn keymap(&mut self) -> Keymap<'_> {
        Keymap::new(self.command_registry, self.redraw_signal)
    }

    /// Whether this window still has queued native widget-tree mutations.
    ///
    /// This is a read-only observation of the existing safe-phase queue, not a flush or a
    /// promise about future submissions. Composite controls can defer one-time collection
    /// initialization until nested child factories have committed. Reads allocate nothing.
    pub fn has_pending_widget_mutations(&self) -> bool {
        self.scene.dynamic_mutation_pending_counter().get() != 0
    }

    pub(crate) fn dynamic_mutation_clock(&self) -> std::rc::Weak<Cell<u64>> {
        Rc::downgrade(self.scene.dynamic_mutation_clock())
    }

    pub(crate) fn dynamic_mutation_pending_counter(&self) -> std::rc::Weak<Cell<usize>> {
        Rc::downgrade(self.scene.dynamic_mutation_pending_counter())
    }

    pub(crate) fn dynamic_mutation_submission_generation(&self) -> std::rc::Weak<Cell<u64>> {
        Rc::downgrade(self.scene.dynamic_mutation_submission_generation())
    }

    pub(crate) fn dynamic_mutation_epoch(&self) -> u64 {
        self.scene.dynamic_mutation_clock().get()
    }

    pub(crate) fn begin_dynamic_mutation_phase(&mut self) -> anyhow::Result<u64> {
        self.scene.begin_dynamic_mutation_phase()
    }

    pub(crate) fn report_dynamic_mutation_error(&mut self, error: crate::errors::AppError) {
        self.scene.report_dynamic_mutation_error(error);
    }

    pub(crate) fn finish_dynamic_mutation_phase(&mut self) -> crate::errors::Result<()> {
        let mut errors = TeardownErrors::default();
        for error in self.scene.take_dynamic_mutation_errors() {
            errors.record_error(error);
        }
        errors.finish()
    }

    pub(crate) fn begin_candidate_transaction(
        &mut self,
    ) -> anyhow::Result<BuildCandidateTransaction> {
        Ok(BuildCandidateTransaction {
            layout: self.tree.begin_candidate_transaction()?,
            redraw_requested: self.redraw_signal.get(),
            caret_blink_timer: *self.caret_blink_timer,
        })
    }

    pub(crate) fn candidate_nodes(
        &self,
        transaction: BuildCandidateTransaction,
    ) -> anyhow::Result<Vec<ElementId>> {
        self.tree.candidate_nodes(transaction.layout)
    }

    pub(crate) fn candidate_node_count(
        &self,
        transaction: BuildCandidateTransaction,
    ) -> anyhow::Result<usize> {
        self.tree.candidate_node_count(transaction.layout)
    }

    pub(crate) fn candidate_nodes_since(
        &self,
        transaction: BuildCandidateTransaction,
        start: usize,
    ) -> anyhow::Result<Vec<ElementId>> {
        self.tree.candidate_nodes_since(transaction.layout, start)
    }

    pub(crate) fn commit_candidate_children(
        &mut self,
        transaction: BuildCandidateTransaction,
        parent: ElementId,
        expected_children: &[ElementId],
        final_children: &[ElementId],
    ) -> anyhow::Result<()> {
        self.tree.commit_candidate_children(
            transaction.layout,
            parent,
            expected_children,
            final_children,
        )
    }

    pub(crate) fn rollback_candidate_transaction(
        &mut self,
        transaction: BuildCandidateTransaction,
    ) -> anyhow::Result<()> {
        let mut errors = TeardownErrors::default();
        match self.candidate_nodes(transaction) {
            Ok(mut owned) => {
                // A lookup failure after user cleanup is an error, not evidence of quiescence.
                // Keep the last successful owner list so every known framework store is retired.
                loop {
                    let count = owned.len();
                    let ran_unmount = self.cleanup_candidate_resources(&owned, &mut errors);
                    match self.candidate_nodes(transaction) {
                        Ok(current) => owned = current,
                        Err(error) => {
                            errors.record_error(
                                error.context("candidate node lookup after cleanup").into(),
                            );
                            break;
                        }
                    }
                    if !ran_unmount && owned.len() == count {
                        break;
                    }
                }
                self.cleanup_candidate_stores(&owned);
            }
            Err(error) => {
                errors.record_error(error.context("candidate node lookup before cleanup").into())
            }
        }
        errors.record(
            self.tree
                .rollback_candidate_transaction(transaction.layout)
                .map(|_| ())
                .map_err(|error| error.context("candidate layout rollback")),
        );
        self.redraw_signal.set(transaction.redraw_requested);
        *self.caret_blink_timer = transaction.caret_blink_timer;
        errors
            .finish_anyhow()
            .map_err(|error| error.context("candidate rollback failed"))
    }

    fn cleanup_candidate_resources(
        &mut self,
        ids: &[ElementId],
        errors: &mut TeardownErrors,
    ) -> bool {
        let mut ran_unmount = false;
        for &id in ids.iter().rev() {
            let cleanups = self.event_hooks.take_unmount(id);
            ran_unmount |= !cleanups.is_empty();
            for cleanup in cleanups {
                errors.record(self.invoke_unmount(id, cleanup));
            }
        }
        self.cleanup_candidate_stores(ids);
        ran_unmount
    }

    fn cleanup_candidate_stores(&mut self, ids: &[ElementId]) {
        for &id in ids.iter().rev() {
            self.scene.remove_component(id);
            self.event_hooks.remove_component_events(id);
            self.motion_manager.remove_component_animations(&id);
            self.command_registry.remove_owner(id);
        }
    }

    pub fn remove(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.remove_impl(id, false)
    }

    /// Finish every resource store for an element whose concrete widget teardown may already have
    /// removed its layout node. Dynamic retirement completes these stores independently of concrete
    /// teardown so an earlier child error cannot strand framework ownership.
    #[doc(hidden)]
    pub(crate) fn retire_element(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.remove_impl(id, true)
    }

    fn remove_impl(&mut self, id: ElementId, layout_may_be_removed: bool) -> anyhow::Result<()> {
        // Candidate isolation is an authorization boundary: a rejected committed owner must keep
        // all of its stores intact. Once authorized, teardown is failure-total even if Taffy fails.
        if layout_may_be_removed {
            self.tree.validate_candidate_retirement(id)?;
        } else {
            self.tree.validate_candidate_owner(id)?;
        }
        let mut errors = TeardownErrors::default();
        if !layout_may_be_removed || self.tree.has_node(id) {
            errors.record(self.tree.remove(id));
        }
        for cleanup in self.event_hooks.take_unmount(id) {
            errors.record(self.invoke_unmount(id, cleanup));
        }
        self.scene.remove_component(id);
        self.event_hooks.remove_component_events(id);
        self.motion_manager.remove_component_animations(&id);
        self.command_registry.remove_owner(id);
        errors.finish_anyhow()
    }
    pub fn remove_events(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(id)?;
        self.event_hooks.remove_component_events(id);
        self.scene.clear_accessibility_focus_handler(id);
        self.command_registry.remove_owner(id);
        Ok(())
    }
    pub fn remove_animations(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(id)?;
        self.motion_manager.remove_component_animations(&id);
        Ok(())
    }
    pub fn add_child(&mut self, parent: ElementId, child: ElementId) -> anyhow::Result<()> {
        self.tree.add_child(parent, child)?;
        Ok(())
    }

    pub fn compute_layout(
        &mut self,
        root_id: ElementId,
        (width, height): (f32, f32),
    ) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(root_id)?;
        update_layout(self.tree, root_id, self.font_system, (width, height))
    }

    /// Register one direct portal ownership source after its subtree is built successfully.
    ///
    /// `#[component]` does this for `#[portal]` fields. A manual widget which directly paints a
    /// portal must call this once for each ownership source; merely propagating a portal-capable
    /// child does not make the ancestor an owner. Candidate construction may register only IDs
    /// created by the active candidate transaction.
    pub fn register_portal_owner(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(id)?;
        self.scene.register_portal_owner(id);
        Ok(())
    }

    /// Unregister one direct ownership source without removing its Element.
    ///
    /// Ordinary widget removal clears every source for that ElementId automatically. Use this only
    /// when a manual owner can stop owning its portal while the widget itself remains mounted.
    pub fn unregister_portal_owner(&mut self, id: ElementId) -> anyhow::Result<bool> {
        self.tree.validate_candidate_owner(id)?;
        Ok(self.scene.unregister_portal_owner(id))
    }

    /// Include a marked foreground widget in the window's composition scopes.
    /// Register after setting `Widget::scoped_foreground`. The same owner may
    /// register again during reconfiguration and is retired with its element.
    pub fn register_foreground_owner(&mut self, id: ElementId) -> anyhow::Result<()> {
        self.tree.validate_candidate_owner(id)?;
        self.scene.foreground_owners.insert(id);
        Ok(())
    }
}

impl<'a> EventHandler for BuildContext<'a> {
    fn hooks_mut(&mut self) -> &mut EventHooks {
        self.event_hooks
    }
}

pub(crate) fn update_layout(
    tree: &mut LayoutTree,
    root_id: ElementId,
    font_system: &mut cosmic_text::FontSystem,
    (width, height): (f32, f32),
) -> anyhow::Result<()> {
    tree.compute_layout_with_measure(
        root_id,
        Size {
            width: taffy::AvailableSpace::Definite(width),
            height: taffy::AvailableSpace::Definite(height),
        },
        |inputs, _node_id, mut context, style| {
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known, available| {
                    if let (Some(width), Some(height)) = (known.width, known.height) {
                        return Size { width, height };
                    }
                    context
                        .as_deref_mut()
                        .map_or(Size::ZERO, |ctx| ctx.measure(font_system, available))
                },
            )
        },
    )?;
    Ok(())
}

/// Layout-global position of the widget's own root, before its paint/view transform.
/// Generated external hierarchy children use this as their parent origin, including when the
/// root is itself a generated component. Returning the incoming parent origin loses nesting.
pub struct SceneInfo {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetSource {
    pub file: &'static str,
    pub line: u32,
    pub column: u32,
}

impl WidgetSource {
    pub const fn new(file: &'static str, line: u32, column: u32) -> Self {
        Self { file, line, column }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WidgetTrace {
    pub id: ElementId,
    pub widget: &'static str,
    pub trace: String,
    pub source: WidgetSource,
    pub bounds: [f32; 4],
    pub style: crate::devtools::DevtoolsStyleSnapshot,
}

/// Allocation-free structural fingerprint builder used by the Devtools trace cache.
#[doc(hidden)]
pub struct WidgetTraceStructure(DefaultHasher);

impl WidgetTraceStructure {
    pub fn new(root_type: &'static str, root: ElementId) -> Self {
        let mut structure = Self(DefaultHasher::new());
        structure.record_label(root_type);
        structure.record_widget(root);
        structure
    }

    pub fn record_label(&mut self, label: &str) {
        0_u8.hash(&mut self.0);
        label.hash(&mut self.0);
    }

    pub fn record_widget(&mut self, id: ElementId) {
        1_u8.hash(&mut self.0);
        id.hash(&mut self.0);
    }

    pub fn record_index(&mut self, index: usize) {
        2_u8.hash(&mut self.0);
        index.hash(&mut self.0);
    }

    pub fn record_len(&mut self, len: usize) {
        3_u8.hash(&mut self.0);
        len.hash(&mut self.0);
    }

    pub fn record_key<T: Hash>(&mut self, key: &T) {
        4_u8.hash(&mut self.0);
        key.hash(&mut self.0);
    }

    pub fn finish(self) -> u64 {
        self.0.finish()
    }
}

/// Generated traversal remains monomorphized. The object-safe target is only the narrow bridge
/// used by sealed dynamic-widget adapters at a concrete-widget visit boundary.
#[doc(hidden)]
pub trait WidgetTraceTarget {
    fn trace_id(&self) -> ElementId;

    fn trace_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot;

    fn set_trace_style_override(
        &mut self,
        property: crate::devtools::DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError>;

    fn clear_trace_style_overrides(&mut self);
}

impl<T> WidgetTraceTarget for T
where
    T: Widget,
{
    fn trace_id(&self) -> ElementId {
        self.id()
    }

    fn trace_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot {
        self.devtools_style_snapshot()
    }

    fn set_trace_style_override(
        &mut self,
        property: crate::devtools::DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError> {
        self.set_devtools_style_override(property, value)
    }

    fn clear_trace_style_overrides(&mut self) {
        self.clear_devtools_style_overrides();
    }
}

#[doc(hidden)]
pub trait WidgetTraceMutVisitor {
    fn visit<W: Widget>(&mut self, widget: &mut W) -> bool;
    fn visit_erased(&mut self, widget: &mut dyn WidgetTraceTarget) -> bool;
    fn is_complete(&self) -> bool;
}

pub(crate) trait ErasedWidgetTraceMutVisitor {
    fn visit_erased(&mut self, widget: &mut dyn WidgetTraceTarget) -> bool;
    fn is_complete(&self) -> bool;
}

pub trait WidgetTraceNode {
    fn collect_widget_trace_children(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str);
    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure);
    fn widget_trace_source(&self) -> WidgetSource;
    fn visit_widget_trace_children_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V);
}

pub trait WidgetTraceCollect: Widget + WidgetTraceNode {
    fn collect_widget_trace(&self) -> Vec<WidgetTrace> {
        let mut traces = Vec::new();
        self.collect_widget_trace_into(&mut traces, std::any::type_name::<Self>());
        traces
    }

    fn widget_trace_structure(&self) -> u64 {
        let mut structure = WidgetTraceStructure::new(std::any::type_name::<Self>(), self.id());
        self.collect_widget_trace_structure(&mut structure);
        structure.finish()
    }

    fn collect_widget_trace_into(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        let bounds = self.get_base().world_bounds();
        traces.push(WidgetTrace {
            id: self.id(),
            widget: std::any::type_name::<Self>(),
            trace: current_trace.to_string(),
            source: self.widget_trace_source(),
            bounds: [
                bounds.x0 as f32,
                bounds.y0 as f32,
                bounds.width() as f32,
                bounds.height() as f32,
            ],
            style: self.devtools_style_snapshot(),
        });
        self.collect_widget_trace_children(traces, current_trace);
    }

    fn visit_widget_trace_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V)
    where
        Self: Sized,
    {
        if !visitor.visit(self) {
            self.visit_widget_trace_children_mut(visitor);
        }
    }
}

impl<T> WidgetTraceCollect for T where T: Widget + WidgetTraceNode {}

pub trait WidgetTraceField {
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str);
    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure);
    fn visit_widget_trace_field_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V);
}

impl<T> WidgetTraceField for Box<T>
where
    T: Widget + WidgetTraceNode,
{
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        WidgetTraceCollect::collect_widget_trace_into(self.as_ref(), traces, current_trace);
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        structure.record_widget(self.id());
        WidgetTraceNode::collect_widget_trace_structure(self.as_ref(), structure);
    }

    fn visit_widget_trace_field_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V) {
        WidgetTraceCollect::visit_widget_trace_mut(self.as_mut(), visitor);
    }
}

impl<T> WidgetTraceField for Vec<T>
where
    T: WidgetTraceField,
{
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        for (idx, item) in self.iter().enumerate() {
            item.collect_widget_trace_field(traces, &format!("{current_trace}[{idx}]"));
        }
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        structure.record_len(self.len());
        for (index, item) in self.iter().enumerate() {
            structure.record_index(index);
            item.collect_widget_trace_structure(structure);
        }
    }

    fn visit_widget_trace_field_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V) {
        for item in self {
            item.visit_widget_trace_field_mut(visitor);
            if visitor.is_complete() {
                break;
            }
        }
    }
}

impl<T> WidgetTraceField for Option<T>
where
    T: WidgetTraceField,
{
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        if let Some(value) = self {
            value.collect_widget_trace_field(traces, current_trace);
        }
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        structure.record_len(usize::from(self.is_some()));
        if let Some(value) = self {
            value.collect_widget_trace_structure(structure);
        }
    }

    fn visit_widget_trace_field_mut<V: WidgetTraceMutVisitor>(&mut self, visitor: &mut V) {
        if let Some(value) = self {
            value.visit_widget_trace_field_mut(visitor);
        }
    }
}

impl<K, V, S> WidgetTraceField for HashMap<K, V, S>
where
    K: Debug + Hash,
    V: WidgetTraceField,
{
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        for (key, value) in self {
            value.collect_widget_trace_field(traces, &format!("{current_trace}[{key:?}]"));
        }
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        structure.record_len(self.len());
        for (key, value) in self {
            structure.record_key(key);
            value.collect_widget_trace_structure(structure);
        }
    }

    fn visit_widget_trace_field_mut<T: WidgetTraceMutVisitor>(&mut self, visitor: &mut T) {
        for value in self.values_mut() {
            value.visit_widget_trace_field_mut(visitor);
            if visitor.is_complete() {
                break;
            }
        }
    }
}

impl<K, V, S> WidgetTraceField for IndexMap<K, V, S>
where
    K: Debug + Hash,
    V: WidgetTraceField,
{
    fn collect_widget_trace_field(&self, traces: &mut Vec<WidgetTrace>, current_trace: &str) {
        for (key, value) in self {
            value.collect_widget_trace_field(traces, &format!("{current_trace}[{key:?}]"));
        }
    }

    fn collect_widget_trace_structure(&self, structure: &mut WidgetTraceStructure) {
        structure.record_len(self.len());
        for (key, value) in self {
            structure.record_key(key);
            value.collect_widget_trace_structure(structure);
        }
    }

    fn visit_widget_trace_field_mut<T: WidgetTraceMutVisitor>(&mut self, visitor: &mut T) {
        for value in self.values_mut() {
            value.visit_widget_trace_field_mut(visitor);
            if visitor.is_complete() {
                break;
            }
        }
    }
}

macro_rules! on_event {
    ($event_ty:ty, $func:ident, $interaction:ident) => {
        fn $func<T: EventHandler>(
            &mut self,
            ctx: &mut T,
            func: impl Fn(&mut EventCtx<$event_ty>) -> anyhow::Result<()> + 'static,
        ) {
            ctx.hooks_mut().$func(self.id(), Box::new(func));
            self.get_base_mut()
                .add_interaction(Interaction::$interaction);
        }
    };
}

/// Internal frame-capability bound requiring the trace hierarchy used by runtime Devtools.
#[doc(hidden)]
pub trait FrameWidget: Widget + WidgetTraceCollect {}

impl<T: Widget + WidgetTraceCollect> FrameWidget for T {}

pub use gfx_motion::variants::Visual as MotionValues;
pub trait Widget {
    /// Sparse authored paint values supported by this root. Ordinary primitives allocate nothing
    /// for Motion; this hook is read only by an explicitly constructed Motion wrapper.
    fn motion_base_values(&self) -> MotionValues {
        MotionValues::default()
    }

    /// Whether this concrete widget type can contain a portal.
    ///
    /// The window uses this compile-time flag to omit the second traversal for portal-free trees.
    const HAS_PORTALS: bool = false;
    /// Generated transparent aliases expose direct siblings without erasing concrete widgets.
    #[doc(hidden)]
    const ROOT_PEERS: bool = false;
    #[doc(hidden)]
    fn render_root_peers<P: RenderRootPeers>(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        peers: &mut P,
        order: &RootPeerOrder,
    ) -> Recording {
        root_peers::render_opaque(self, ctx, peers, order)
    }
    #[doc(hidden)]
    fn hit_root_peers<P: HitRootPeers>(
        &self,
        peers: &P,
        order: &RootPeerOrder,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool>
    where
        Self: crate::layout::StyleExt,
    {
        root_peers::hit_opaque(self, peers, order, result, pos, clip)
    }

    const UNINITIALIZED: CommonFlag = CommonFlag::UNINITIALIZED;
    const LAYOUT_DIRTY: CommonFlag = CommonFlag::LAYOUT_DIRTY;
    const SIZE_DIRTY: CommonFlag = CommonFlag::SIZE_DIRTY;
    const POSITION_DIRTY: CommonFlag = CommonFlag::POSITION_DIRTY;
    fn root(&self) -> &impl Widget;
    fn root_mut(&mut self) -> &mut impl Widget;
    fn id(&self) -> ElementId {
        self.root().id()
    }
    fn get_base(&self) -> &ElementBase {
        self.root().get_base()
    }
    fn get_base_mut(&mut self) -> &mut ElementBase {
        self.root_mut().get_base_mut()
    }
    /// Set the paint visibility of this root while retaining its layout box.
    /// Explicit descendant declarations can override inheritance in the same physical tree.
    fn paint_visibility<'a>(
        &mut self,
        visibility: impl Into<crate::var::VarCellArg<'a, crate::layout::PaintVisibility>>,
    ) -> &mut Self {
        let id = self.id();
        self.get_base_mut()
            .set_paint_visibility(id, visibility.into());
        self
    }

    /// Composite this widget and its ordinary descendants at a reactive opacity.
    ///
    /// The source may be a native Motion output. Changing it dirties only painting.
    /// The paint group follows descendant output and retains existing explicit clips.
    /// Passing `None` removes the binding. Finite values are clamped to 0–1.
    fn bind_subtree_opacity(
        &mut self,
        opacity: Option<&StateCell<f32>>,
    ) -> crate::errors::Result<()> {
        self.get_base_mut().bind_subtree_opacity(opacity)
    }

    /// Begin/end a presentation around both this node and externally declared hierarchy children.
    fn begin_subtree_presentation(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<bool> {
        self.get_base_mut().begin_subtree_opacity(ctx)?;
        Ok(true)
    }
    fn end_subtree_presentation(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        self.get_base_mut().end_subtree_opacity(ctx)
    }
    /// Establish a local foreground scope even when presentation needs no compositor layer.
    #[doc(hidden)]
    fn isolates_foreground(&self) -> bool {
        false
    }
    /// Paint/hit priority among ordinary siblings. Equal layers retain authored order.
    /// This changes presentation only, without moving native focus, layout or portal ownership.
    fn paint_layer(&mut self, layer: i32) -> &mut Self
    where
        Self: Sized,
    {
        self.get_base_mut().set_paint_layer(layer);
        self
    }
    /// Promote this widget's own subtree within an enclosing native foreground
    /// scope. Its native geometry, hierarchy, semantic order and input ancestry
    /// are preserved. An intervening compositing layer keeps the paint local.
    fn scoped_foreground(&mut self, enabled: bool) -> &mut Self
    where
        Self: Sized,
    {
        self.get_base_mut().set_scoped_foreground(enabled);
        self
    }
    /// Order a zero-layer child after ordinary flow siblings and parent decorations in a
    /// dynamic child host. Explicit negative and positive layers keep their priority.
    fn positioned_paint(&mut self, enabled: bool) -> &mut Self
    where
        Self: Sized,
    {
        self.get_base_mut().set_positioned_paint(enabled);
        self
    }

    /// Allocate a weak, window-local read of this native root's committed geometry on demand.
    /// Unobserved primitives allocate no geometry source and install no observer callbacks.
    fn geometry_handle(
        &mut self,
        ctx: &mut BuildContext,
    ) -> anyhow::Result<crate::elements::GeometryHandle>
    where
        Self: crate::layout::StyleExt,
    {
        crate::elements::geometry_reader::register(self, ctx)
    }
    /// Resolve this surface's declared ordinary-child clip through native root aliases.
    /// A missing declaration leaves overflow visible. Portals use their independent pass.
    fn declared_children_clip(&self) -> crate::errors::Result<Option<ClipRegion>> {
        if self.get_base().clips_children() {
            self.root().declared_children_clip()
        } else {
            Ok(None)
        }
    }
    /// None means no boundary; Some(false) is a valid collapsed/hidden boundary, so skip children.
    fn begin_declared_children_clip(
        &mut self,
        ctx: &mut RenderCtx<'_>,
    ) -> crate::errors::Result<Option<bool>> {
        if self.get_base().clips_children() {
            self.root_mut().begin_declared_children_clip(ctx)
        } else {
            Ok(None)
        }
    }
    fn end_declared_children_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()> {
        if self.get_base().clips_children() {
            self.root_mut().end_declared_children_clip(ctx)
        } else {
            Ok(())
        }
    }
    /// Opt this element into physical-pixel paint alignment, or bind a live policy.
    ///
    /// Layout, input and animation coordinates remain exact. Disable while animating, then enable
    /// when settled. Composite widgets forward to their root; descendants keep independent policies.
    /// UI primitives inherit the window default (enabled). Data canvases keep exact geometry;
    /// Icon always defaults to enabled. Explicit per-element policies remain authoritative.
    fn pixel_snap<'a>(
        &mut self,
        enabled: impl Into<crate::var::VarCellArg<'a, bool>>,
    ) -> &mut Self {
        let id = self.id();
        self.get_base_mut().set_pixel_snap(id, enabled);
        self
    }

    /// Permit pixel fitting in this presentation subtree. A false ancestor always wins.
    ///
    /// This gate does not enable fitting on opted-out descendants (such as data canvases).
    /// Bind an animation's settled state to keep fractional motion and restore crisp resting paint.
    fn pixel_snap_scope<'a>(
        &mut self,
        allowed: impl Into<crate::var::VarCellArg<'a, bool>>,
    ) -> &mut Self {
        let id = self.id();
        self.get_base_mut().set_pixel_snap_scope(id, allowed);
        self
    }

    /// Return primitive-owned visual properties exposed to the built-in Devtools Style tab.
    ///
    /// Components intentionally expose no properties of their own by default. Their concrete
    /// traced children publish independent snapshots even when both rows share one layout ID.
    #[doc(hidden)]
    fn devtools_style_snapshot(&self) -> crate::devtools::DevtoolsStyleSnapshot {
        crate::devtools::DevtoolsStyleSnapshot::default()
    }

    /// Apply one transient Devtools value without replacing the primitive's authored binding.
    #[doc(hidden)]
    fn set_devtools_style_override(
        &mut self,
        _property: crate::devtools::DevtoolsStyleProperty,
        _value: f32,
    ) -> Result<(), crate::devtools::DevtoolsOverrideError> {
        Err(crate::devtools::DevtoolsOverrideError::UnsupportedProperty)
    }

    /// Clear every transient Devtools value owned by this primitive.
    #[doc(hidden)]
    fn clear_devtools_style_overrides(&mut self) {}
    /// Bind framework-owned transient motion to this widget subtree.
    ///
    /// Component implementations generated by `#[component]` recurse through their concrete
    /// children. Application code should use presentation controllers such as `ReorderMotion`
    /// instead of calling this infrastructure hook directly.
    #[doc(hidden)]
    fn bind_interaction_transform(&mut self, transform: &StateCell<peniko::kurbo::Affine>) {
        let id = self.id();
        self.get_base_mut()
            .set_interaction_transform(id, Self::POSITION_DIRTY, transform);
    }
    fn cursor_icon(&mut self, cursor: CursorIcon) {
        self.get_base_mut().set_cursor_icon(cursor);
    }
    /// Resume cursor inheritance after a component removes its explicit cursor declaration.
    fn clear_cursor_icon(&mut self) {
        self.get_base_mut().clear_cursor_icon();
    }
    /// Enable or disable hit testing, focus traversal, and semantic activation for this widget.
    fn set_enabled(&self, enabled: bool) {
        self.get_base().set_enabled(enabled);
    }
    /// Set authored pointer targeting independently of keyboard and semantic availability.
    fn set_pointer_events(&self, value: crate::interaction::PointerEvents) {
        self.interaction_handle().set_pointer_events(value);
    }
    fn pointer_events(&self) -> crate::interaction::PointerEvents {
        self.get_base().pointer_events()
    }
    /// Whether to traverse this widget. Pointer-inert roots may have explicit Auto descendants.
    fn can_hit_test(&self, result: &BoxHitTestResult) -> bool
    where
        Self: crate::layout::StyleExt,
    {
        !result.ignores_subtree(self.id())
            && self.is_visible()
            && (self.get_base().is_enabled()
                || result.allows_disabled_pointer_geometry(
                    self.pointer_events(),
                    self.get_base().keeps_hover_when_disabled(),
                ))
    }
    /// Leaf target policy for built-in and custom hit implementations.
    fn can_target_pointer(&self, result: &BoxHitTestResult) -> bool
    where
        Self: crate::layout::StyleExt,
    {
        result.accepts_ordinary_target()
            && self.get_base().is_paint_visible()
            && self.can_hit_test(result)
            && result.pointer_events_allow(self.pointer_events())
    }
    /// Leaf targeting with the same positioning-dependent overflow bounds as paint.
    fn can_target_pointer_at(&self, result: &BoxHitTestResult, pos: (f32, f32)) -> bool
    where
        Self: crate::layout::StyleExt,
    {
        self.can_target_pointer(result)
            && self
                .get_base()
                .positioning_clips
                .as_deref()
                .is_none_or(|clip| clip.contains(pos))
    }

    /// Select Enter/Space activation policy; raw keyboard, pointer and native actions still route normally.
    fn activation_keys(&mut self, keys: crate::interaction::ActivationKeys) -> &mut Self
    where
        Self: Sized,
    {
        self.interaction_handle().set_activation_keys(keys);
        self
    }
    /// Return a lightweight handle for component-owned availability bindings.
    fn interaction_handle(&self) -> crate::elements::base::InteractionHandle {
        self.get_base().interaction_handle()
    }
    /// Install this command's shortcut in the widget's interaction scope.
    fn register_command(
        &self,
        ctx: &mut BuildContext<'_>,
        command: &Command,
    ) -> anyhow::Result<()> {
        ctx.register_command(self.id(), command)
    }
    /// Keep the current focus owner when this non-focusable widget receives a pointer press.
    ///
    /// This is intended for transient surfaces such as modal scrims. Focusable controls already
    /// retain focus by becoming the new owner and do not need this flag.
    fn preserve_focus_on_pointer(&mut self) {
        self.get_base_mut()
            .add_interaction(Interaction::FOCUS_PRESERVING);
    }
    /// Attach stable automation metadata to this widget's root element.
    fn automation_id(&mut self, automation_id: impl Into<String>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_automation_id(automation_id);
        self
    }
    /// Describe this widget's purpose to semantic selectors and automation clients.
    fn semantic_role(&mut self, role: SemanticRole) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_role(role);
        self
    }
    /// Publish a localized role description independently of the name and intrinsic role.
    fn semantic_role_description(&mut self, description: impl Into<SemanticText>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_role_description(description);
        self
    }
    /// Publish the visual axis of a directional semantic control.
    fn semantic_orientation(&mut self, orientation: SemanticOrientation) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_orientation(orientation);
        self
    }
    /// Publish a positive document heading level, independently of its font size.
    fn semantic_heading_level(&mut self, level: std::num::NonZeroUsize) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_heading_level(level);
        self
    }
    /// Mark this widget's semantic subtree as modal.
    fn semantic_modal(&mut self, modal: bool) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_modal(modal);
        self
    }
    /// Omit this visual/interaction subtree from semantic snapshots.
    fn exclude_from_semantics(&mut self) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_excluded(true);
        self
    }
    /// Publish a product-facing accessible name, either static or reactive.
    fn accessible_name(&mut self, name: impl Into<SemanticText>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_name(name);
        self
    }
    /// Publish a static or reactive address without changing role, focus, or activation.
    /// Relative, fragment and empty destinations retain their application-provided meaning.
    fn semantic_url(&mut self, url: impl Into<SemanticText>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_url(url);
        self
    }
    /// Publish the widget's current text or numeric value.
    fn semantic_value(&mut self, value: impl Into<SemanticValue>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_value(value);
        self
    }
    /// Publish readable numeric value text while preserving the raw numeric value and setter.
    /// An explicit empty string remains distinct from an absent declaration.
    fn semantic_value_text(&mut self, value_text: impl Into<SemanticText>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_value_text(value_text);
        self
    }
    /// Publish the explicit domain of a numeric semantic value.
    fn semantic_numeric_range(&mut self, range: SemanticNumericRange) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_numeric_range(range);
        self
    }
    /// Associate the elements controlled by this widget in the native accessibility tree.
    fn semantic_controls(
        &mut self,
        value: impl Into<crate::semantics::SemanticTargets>,
    ) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_controls(value);
        self
    }
    /// Publish the visible semantic labels for this control.
    fn semantic_labelled_by(
        &mut self,
        value: impl Into<crate::semantics::SemanticTargets>,
    ) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_labelled_by(value);
        self
    }
    /// Associate visible semantic descriptions with this control.
    fn semantic_described_by(
        &mut self,
        value: impl Into<crate::semantics::SemanticTargets>,
    ) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_described_by(value);
        self
    }
    /// Associate a currently exposed validation message with this control.
    fn semantic_error_message(
        &mut self,
        value: impl Into<crate::semantics::SemanticTarget>,
    ) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_error_message(value);
        self
    }
    /// Declare disabled semantics while retaining the element's authored focus/routing policy.
    /// Use `enabled(false)` when native input must also be blocked; components own action guards.
    fn semantic_disabled(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_disabled(value);
        self
    }
    /// Expose whether the native control requires a value, independently of validation state.
    fn semantic_required(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_required(value);
        self
    }
    /// Declare the controlled popup kind; expansion/activation remain independently authored.
    fn semantic_has_popup(&mut self, kind: SemanticPopup) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_has_popup(kind);
        self
    }
    /// Declare a container's multiple-selection policy, not its currently selected children.
    fn semantic_multiselectable(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_multiselectable(value);
        self
    }
    /// Publish reactive read-only metadata without changing handler policy.
    fn semantic_read_only(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_read_only(value);
        self
    }
    /// Publish whether this text field accepts multiple lines.
    /// Publish password semantics without exposing the unmasked value in automation snapshots.
    fn semantic_protected(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_protected(value);
        self
    }

    fn semantic_multiline(&mut self, value: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_multiline(value);
        self
    }
    /// Publish a live on/off button state without changing checkbox or selection semantics.
    fn semantic_pressed(&mut self, pressed: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_pressed(pressed);
        self
    }
    /// Publish a live checked state for checkbox, radio, and switch controls.
    fn semantic_checked(&mut self, checked: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_checked(checked);
        self
    }
    /// Publish a mixed state independently of the checkbox's underlying checked value.
    fn semantic_indeterminate(&mut self, indeterminate: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_indeterminate(indeterminate);
        self
    }
    /// Publish whether the current input fails validation.
    fn semantic_invalid(&mut self, invalid: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_invalid(invalid);
        self
    }
    /// Publish whether this navigation item represents the current page.
    fn semantic_current_page(&mut self, current: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_current_page(current);
        self
    }
    /// Publish a live selected state for tabs, options, and selectable rows.
    fn semantic_selected(&mut self, selected: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_selected(selected);
        self
    }
    /// Publish the live option navigated by a composite control while focus stays on this widget.
    fn semantic_active_descendant(
        &mut self,
        target: impl Into<crate::semantics::SemanticTarget>,
    ) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_active_descendant(target);
        self
    }
    /// Publish read-only expansion state. Use `semantic_expandable` for an actionable disclosure.
    fn semantic_expanded(&mut self, expanded: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        let semantics = self.semantics_handle();
        semantics.set_expanded(expanded);
        semantics.set_expansion_action(false);
        self
    }
    /// Publish expansion state whose changes are handled by this widget's click/activation hook.
    fn semantic_expandable(&mut self, expanded: impl Into<SemanticBool>) -> &mut Self
    where
        Self: Sized,
    {
        let semantics = self.semantics_handle();
        semantics.set_expanded(expanded);
        semantics.set_expansion_action(true);
        self
    }
    /// Publish the total logical item count of a potentially virtualized collection.
    fn semantic_item_count(&mut self, item_count: impl Into<SemanticCount>) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_item_count(item_count);
        self
    }
    /// Declare that this widget's bounds clip its semantic descendants.
    fn semantic_clips_children(&mut self, clips_children: bool) -> &mut Self
    where
        Self: Sized,
    {
        self.semantics_handle().set_clips_children(clips_children);
        self
    }
    /// Obtain a cloneable handle for metadata that must be rebound dynamically.
    /// Reference this widget from a composite's explicitly owned logical semantic child tree.
    /// The reference does not retain the widget or create layout, paint or input geometry.
    fn semantic_node_ref(&mut self) -> crate::semantics::SemanticNodeRef {
        let id = self.id();
        self.semantics_handle().node_ref(id)
    }

    fn semantics_handle(&mut self) -> SemanticsHandle {
        self.get_base_mut().semantics_handle()
    }
    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool>;

    /// Hit-test portal descendants without applying clips or bounds from their logical owners.
    ///
    /// Primitive widgets have no portal descendants. Component implementations generated by
    /// `#[component]` override this method with a static traversal of their concrete child fields.
    fn hit_test_portals(
        &self,
        _result: &mut BoxHitTestResult,
        _pos: (f32, f32),
    ) -> crate::errors::Result<bool> {
        Ok(false)
    }

    /// Hit-test a complete window tree in painter order.
    ///
    /// Portals form the frontmost window layer, so they are tested before the normal tree. Use
    /// this at root hit-test entry points; component recursion must continue to use [`Self::hit_test`].
    fn hit_test_tree(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.hit_test_tree_with_portal_pass(result, pos, clip_region, Self::HAS_PORTALS)
    }

    /// Hit-test a complete tree while honoring the window's runtime portal-owner registry.
    #[doc(hidden)]
    fn hit_test_tree_with_portal_pass(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
        portal_owners_present: bool,
    ) -> crate::errors::Result<bool> {
        if portal_owners_present && Self::HAS_PORTALS && self.hit_test_portals(result, pos)? {
            Ok(true)
        } else {
            result.with_foreground_boundary(
                crate::core::foreground::ForegroundBoundary::Document,
                |result| self.hit_test(result, pos, clip_region),
            )
        }
    }
    /// Query the authored shape, reporting invalid geometry rather than manufacturing a miss.
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool>;

    /// Test the transformed layout box, excluding its right and bottom edges.
    /// Use `contains_point` for the widget's own shape and edge convention.
    fn box_hit_test(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        let base = self.get_base();
        let (w, h) = base.get_size();
        crate::elements::geometry::validate_size((w, h))?;
        if w <= 0.0 || h <= 0.0 {
            return Ok(false);
        }
        let Some(inverse) = base.hit_inverse(self.id())? else {
            return Ok(false);
        };
        let local = inverse * peniko::kurbo::Point::new(pos.0 as f64, pos.1 as f64);
        Ok((0.0..f64::from(w)).contains(&local.x) && (0.0..f64::from(h)).contains(&local.y))
    }

    /// Construct the widget and link its children with `BuildContext::add_child`.
    fn build(build_context: &mut BuildContext) -> crate::errors::Result<Box<Self>>;

    /// Propagate visibility and publish dirty layout styles before measurement.
    /// Clear `LAYOUT_DIRTY` only after `set_widget_style` publishes the style and placement order.
    fn before_compute_layout(
        &mut self,
        build_context: &mut BuildContext,
        parent_visible: bool,
    ) -> crate::errors::Result<bool>;

    /// Apply the computed layout to the scene and return the origin for traversal.
    fn after_compute_layout(&mut self, ctx: &mut SceneCtx) -> crate::errors::Result<SceneInfo>;

    /// Record visible content. If layout is still dirty, return a
    /// `RecordingStop::Retry` with `FrameRetryReason::WidgetSceneNotUpdated`.
    /// Propagate child recording stops and clear paint flags only after successful updates.
    fn render(&mut self, ctx: &mut RenderCtx<'_>) -> Recording;

    /// Hit-test a composed child using its presented foreground position.
    #[doc(hidden)]
    fn hit_presented(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&ClipRegion>,
    ) -> crate::errors::Result<bool> {
        result.with_foreground_widget(self.id(), |result| {
            result.with_effect_foreground(self.id(), |result| self.hit_test(result, pos, clip))
        })
    }

    /// Render portal descendants into the window's frontmost component layer.
    ///
    /// This is a second static traversal; it does not register or type-erase widget instances.
    fn render_portals(&mut self, _ctx: &mut RenderCtx<'_>) -> Recording {
        Recording::Continue(())
    }

    /// Render one deferred drag-preview subtree in the frontmost frame layer.
    #[doc(hidden)]
    fn render_drag_preview(
        &mut self,
        ctx: &mut RenderCtx<'_>,
        source: ElementId,
    ) -> Recording<bool> {
        if self.id() != source {
            return Recording::Continue(false);
        }
        ctx.render_widget(self)?;
        if Self::HAS_PORTALS {
            ctx.render_widget_portals(self)?;
        }
        Recording::Continue(true)
    }

    /// Render additional presentation owned by the active drag source but stored outside its
    /// concrete widget subtree.
    #[doc(hidden)]
    fn render_drag_preview_companions(
        &mut self,
        _ctx: &mut RenderCtx<'_>,
        _source: ElementId,
    ) -> Recording {
        Recording::Continue(())
    }

    /// Render the normal tree followed by its portal layer.
    ///
    /// Use this only at the window root. Nested component rendering must use [`Self::render`] so a
    /// portal cannot be painted early inside an ancestor clip or opacity layer.
    fn render_tree(&mut self, ctx: &mut RenderCtx<'_>) -> Recording {
        let defer_root = ctx.should_defer_drag_preview(self.id());
        if !defer_root {
            ctx.with_foreground_boundary(
                crate::core::foreground::ForegroundBoundary::Document,
                |ctx| ctx.render_widget(self),
            )?;
        }
        if ctx.portal_pass_enabled(Self::HAS_PORTALS) && !defer_root {
            ctx.render_widget_portals(self)?;
        }
        if let Some(source) = ctx.drag_preview_source {
            ctx.begin_drag_preview();
            self.render_drag_preview(ctx, source)?;
            self.render_drag_preview_companions(ctx, source)?;
        }
        Recording::Continue(())
    }

    /// Drop layout/widget resources. Composite implementations must visit every owned entry and
    /// aggregate failures instead of returning early from one child.
    fn drop_widget(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()>;
    /// Drop event resources, failure-total across every owned entry.
    fn drop_events(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()>;
    /// Drop animation resources, failure-total across every owned entry.
    fn drop_animations(&mut self, build_context: &mut BuildContext) -> crate::errors::Result<()>;

    fn on_clicked<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        button: MouseButton,
        func: impl Fn(&mut EventCtx<Clicked>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_clicked(self.id(), move |ctx| {
            if ctx.event.button == button {
                func(ctx)?;
            }
            Ok(())
        });
        self.get_base_mut().add_interaction(Interaction::CLICKABLE);
    }
    on_event!(Hovered, on_hovered, HOVERABLE);
    on_event!(HoveredOut, on_hovered_out, HOVERABLE);
    on_event!(DragStarted, on_drag_started, DRAGGABLE);
    on_event!(Dragging, on_drag, DRAGGABLE);
    on_event!(DragEnded, on_drag_ended, DRAGGABLE);
    on_event!(Selected, on_selected, SELECTABLE);
    on_event!(Deselected, on_deselected, SELECTABLE);
    fn on_mouse_down<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        button: MouseButton,
        func: impl Fn(&mut EventCtx<MouseDown>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_mouse_down(self.id(), move |ctx| {
            if ctx.event.button == button {
                func(ctx)?;
            }
            Ok(())
        });
        self.get_base_mut().add_interaction(Interaction::PRESSABLE);
    }
    /// Register this pointer-only region as native window drag chrome.
    ///
    /// Native chrome remains targetable while a client-area modal focus scope is active, but it
    /// does not become focusable or enter the modal accessibility subtree. Ordinary application
    /// controls must continue using [`Self::on_mouse_down`] and remain blocked behind a modal.
    fn on_native_window_drag(&mut self) {
        self.get_base_mut()
            .add_interaction(Interaction::PRESSABLE | Interaction::NATIVE_WINDOW_CHROME);
    }
    fn on_mouse_up<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        button: MouseButton,
        func: impl Fn(&mut EventCtx<crate::interaction::component_event::MouseUp>) -> anyhow::Result<()>
        + 'static,
    ) {
        ctx.hooks_mut().on_mouse_up(self.id(), move |ctx| {
            if ctx.event.button == button {
                func(ctx)?;
            }
            Ok(())
        });
        self.get_base_mut().add_interaction(Interaction::PRESSABLE);
    }
    fn on_activated<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(
            &mut EventCtx<crate::interaction::component_event::Activated>,
        ) -> anyhow::Result<()>
        + 'static,
    ) {
        ctx.hooks_mut().on_activated(self.id(), func);
        // Semantic activation includes keyboard activation, so registering it must make the
        // control reachable through both pointer focus and Tab traversal.
        let base = self.get_base_mut();
        base.remove_interaction(Interaction::FOCUS_PRESERVING);
        base.add_interaction(
            Interaction::ACTIVATABLE | Interaction::PRESSABLE | Interaction::FOCUSABLE,
        );
    }
    /// Register semantic activation while retaining the composite control's current focus owner.
    ///
    /// Use this for listbox options and similar active-descendant children. Pointer and native
    /// accessibility activation remain available, but the child is deliberately excluded from
    /// Tab traversal and cannot blur its owning trigger before the matching pointer release.
    fn on_activated_preserving_focus<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(
            &mut EventCtx<crate::interaction::component_event::Activated>,
        ) -> anyhow::Result<()>
        + 'static,
    ) {
        ctx.hooks_mut().on_activated(self.id(), func);
        let base = self.get_base_mut();
        // Composite owners install this after custom row setup. Remove any focus policy that row
        // registered earlier so the active-descendant contract cannot silently become focusable.
        base.remove_interaction(Interaction::FOCUSABLE);
        base.add_interaction(
            Interaction::ACTIVATABLE | Interaction::PRESSABLE | Interaction::FOCUS_PRESERVING,
        );
    }
    /// Handle the platform's focus request without changing pointer/Tab focus policy.
    /// Composite options may accept this request while retaining their input owner.
    fn on_accessibility_focus_requested<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(
            &mut EventCtx<crate::interaction::component_event::AccessibilityFocusRequested>,
        ) -> anyhow::Result<()>
        + 'static,
    ) {
        // Keep one live metadata handle from the first publication, including for otherwise
        // unannotated primitives; adding ARIA availability later must not wait for another layout.
        self.semantics_handle();
        ctx.hooks_mut()
            .on_accessibility_focus_requested(self.id(), func);
        self.get_base_mut()
            .add_interaction(Interaction::ACCESSIBILITY_FOCUSABLE);
    }
    /// Handle Escape or another semantic request to dismiss the active modal scope.
    fn on_dismiss_requested<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<DismissRequested>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_dismiss_requested(self.id(), func);
    }
    /// Accept semantic value replacement from [`crate::automation::UiAutomation`] and native
    /// accessibility clients. Registering this hook advertises a writable semantic value.
    fn on_set_value_requested<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(
            &mut EventCtx<crate::interaction::component_event::SetValueRequested>,
        ) -> anyhow::Result<()>
        + 'static,
    ) {
        ctx.hooks_mut().on_set_value_requested(self.id(), func);
        self.semantics_handle().set_value_settable(true);
    }
    on_event!(Wheel, on_wheel, SCROLLABLE);
    /// Handle deterministic content-space scrolling without applying device wheel sensitivity.
    fn on_scroll_by<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<ScrollBy>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_scroll_by(self.id(), func);
        self.get_base_mut()
            .add_interaction(Interaction::SEMANTIC_SCROLLABLE);
    }
    /// Handle deterministic semantic navigation for a virtualized collection.
    fn on_scroll_to_index<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<ScrollToIndex>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_scroll_to_index(self.id(), func);
        self.semantics_handle().set_index_scrollable(true);
    }
    fn on_mouse_move<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<MouseMove>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_mouse_move(self.id(), func);
        self.get_base_mut()
            .add_interaction(Interaction::MOUSE_MOVE | Interaction::HOVERABLE);
    }
    fn on_focused<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<Focused>) -> anyhow::Result<()> + 'static,
    ) {
        let id = self.id();
        ctx.hooks_mut().on_focused(self.id(), move |ctx| {
            let focus_visible = ctx.event.focus_visible;
            ctx.acknowledge_focused(id, focus_visible);
            func(ctx)?;
            Ok(())
        });
        self.get_base_mut().add_interaction(Interaction::FOCUSABLE);
    }
    fn on_blurred<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<Blurred>) -> anyhow::Result<()> + 'static,
    ) {
        let id = self.id();
        ctx.hooks_mut().on_blurred(self.id(), move |ctx| {
            ctx.acknowledge_blurred(id);
            func(ctx)?;
            Ok(())
        });
        self.get_base_mut().add_interaction(Interaction::FOCUSABLE);
    }
    fn on_keyboard_input<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_keyboard_input(self.id(), func);
    }
    /// Observe key activity without claiming the default horizontal scroll action.
    /// Controls handling arrows themselves should use the ordinary keyboard handler.
    fn on_passive_keyboard_input<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<KeyInput>, ModifiersState) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_passive_keyboard_input(self.id(), func);
    }
    fn on_ime_input<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<Ime>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_ime_input(self.id(), func);
    }
    fn on_mounted<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<Mounted>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_mounted(self.id(), func);
        self.get_base().request_redraw();
    }

    /// Run after layout when this node was invalidated or its computed size changed through an
    /// ancestor/root extent change. Position-only changes are reported by [`Self::on_pos_update`].
    fn on_layout_update<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<LayoutUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_layout_update(self.id(), func);
    }

    /// Run after Taffy resolves layout but before retained scene geometry is finalized.
    ///
    /// This specialized hook may update paint-only state such as draw lists or view boxes. It must
    /// not read committed global positions and must not change Taffy properties, hierarchy,
    /// visibility, or post-layout transforms. Use [`Self::on_layout_update`] when the callback
    /// needs those broader mutations.
    fn on_layout_paint_update<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<LayoutUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_layout_paint_update(self.id(), func);
    }

    /// Run once after a committed visible layout, including registration on an already laid-out
    /// owner. Hidden owners retain their callback until their visible layout is committed.
    fn on_layout_update_after_visible<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<LayoutUpdatedAfterVisible>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut()
            .on_layout_update_after_visible(self.id(), func);
        self.get_base().request_redraw();
    }

    fn on_pos_update<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<PosUpdated>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_pos_update(self.id(), func);
    }

    /// Run after a changed logical window extent has completed layout.
    ///
    /// Unlike [`Self::on_layout_update`], this fires even when this widget's own size and position
    /// stay unchanged. Window-bound portals use it to recompute edge constraints reliably.
    fn on_viewport_resize<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<ViewportResized>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_viewport_resize(self.id(), func);
    }

    /// Run before layout when the logical window extent changes.
    ///
    /// Use this for responsive state that determines visibility, tracks, or other layout inputs.
    /// The callback observes the new viewport extent but the widget tree still has the previous
    /// frame's geometry. Geometry-constrained surfaces must use [`Self::on_viewport_resize`].
    fn on_viewport_resize_before_layout<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<ViewportResized>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut()
            .on_viewport_resize_before_layout(self.id(), func);
    }

    fn on_visible<T: EventHandler>(
        &mut self,
        ctx: &mut T,
        func: impl Fn(&mut EventCtx<VisibleChanged>) -> anyhow::Result<()> + 'static,
    ) {
        ctx.hooks_mut().on_visible(self.id(), func);
    }
}

pub trait Clippable: Widget {
    /// Resolve a validated immutable hit clip. A valid collapsed clip contains no points.
    fn get_clip_region(&self) -> crate::errors::Result<ClipRegion>;
    fn begin_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool>;
    fn end_clip(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()>;
}

pub trait Opacitable {
    fn begin_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<bool>;
    fn end_opacity(&mut self, ctx: &mut RenderCtx<'_>) -> crate::errors::Result<()>;
}

pub trait ElementSetup {
    type StyleArgs<'a>;
    type ThemeArgs<'a>;
    type ModelArgs<'a>;
    type EventArgs<'a>;

    fn setup<'a>(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        style_args: Self::StyleArgs<'a>,
        theme_args: Self::ThemeArgs<'a>,
        model_args: Self::ModelArgs<'a>,
        event_args: Self::EventArgs<'a>,
    ) -> crate::errors::Result<()> {
        self.setup_styles(style_args)?;
        self.setup_model(model_args)?;
        self.setup_theme(theme_args)?;
        self.setup_events(ctx, event_args)?;
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, args: Self::ModelArgs<'_>) -> crate::errors::Result<()> {
        let _ = args;
        Ok(())
    }
    fn setup_theme(self: &mut Box<Self>, args: Self::ThemeArgs<'_>) -> crate::errors::Result<()> {
        let _ = args;
        Ok(())
    }
    fn setup_styles(self: &mut Box<Self>, args: Self::StyleArgs<'_>) -> crate::errors::Result<()> {
        let _ = args;
        Ok(())
    }
    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: Self::EventArgs<'_>,
    ) -> crate::errors::Result<()> {
        let _ = ctx;
        let _ = args;
        Ok(())
    }
}

pub trait WidgetInit {
    type Args<'a>;
    fn init(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: Self::Args<'_>,
    ) -> anyhow::Result<()> {
        let _ = args;
        let _ = ctx;
        Ok(())
    }
}

pub trait EventHandler {
    fn hooks_mut(&mut self) -> &mut EventHooks;
}

#[cfg(test)]
mod portal_tests;
#[cfg(test)]
mod teardown_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod candidate_cleanup_tests;

#[cfg(test)]
mod construction_tests;

#[cfg(test)]
mod conditional_state_tests;

#[cfg(test)]
mod root_order_tests;

#[cfg(test)]
mod owner_validation_tests;
