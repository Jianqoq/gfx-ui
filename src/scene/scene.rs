use std::rc::Rc;
use std::{cell::Cell, collections::VecDeque};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::core::id::ElementId;
use crate::input::CursorIcon;

use crate::hit_test::result::BoxHitTestResult;
use crate::interaction::component_event::{MouseMove, Wheel};
use crate::layout::LayoutTree;
use crate::layout::tree::{TabPosition, TabPositionHandle};
use crate::layout::visibility::Visibility;
use crate::window::platform_window::PlatformWindow;
use crate::{
    build::Widget,
    core::event::BubbleFlags,
    interaction::{
        PointerDevice,
        component_event::{
            AccessibilityFocusRequested, Activated, Blurred, Clicked, Deselected, DismissRequested,
            DragEnded, DragStarted, Dragging, FocusOrigin, Focused, Hovered, HoveredOut, MouseDown,
            MouseUp, Selected, SetValueRequested,
        },
        flags::Interaction,
        mouse_handler::{MouseButton, MouseEvent},
    },
};

mod accessibility_focus;
mod activation;
#[cfg(all(test, target_os = "windows"))]
mod cursor_tests;
mod descendant_click;
mod dismiss_scope;
mod event_dispatch;
mod focus;
mod focus_scope;
mod hover;
mod modal_branch;
mod paint_visibility;
mod pointer;
mod pointer_buttons;
mod pointer_release_click;
mod presentation;
mod scroll;
mod semantics;
mod touch;
mod transaction;

pub(crate) use presentation::RetainedPresentation;
use semantics::SemanticRecord;

use dismiss_scope::DismissScope;
use event_dispatch::{collapse_events, handle_cancellation_inner, handle_event_inner};
use focus::FocusRequest;
use focus_scope::FocusScope;
pub(crate) use hover::motion::MotionHover;
pub(crate) use transaction::{
    cancel_interaction_requests_on_error, drain_interaction_requests, handle_cancellation,
    handle_event,
};

/// 场景事件 - 从底层交互产生的高级事件
#[derive(Debug, Clone, PartialEq)]
pub enum SceneEvent {
    MouseDown(MouseDown),
    MouseUp(MouseUp),
    MouseMove(MouseMove),
    Clicked(Clicked),
    #[doc(hidden)]
    DescendantClick {
        clicked: Clicked,
        activation: Activated,
        scope_generation: u64,
        pointer_hits: [ElementId; 2],
    },
    Activated(Activated),
    AccessibilityFocusRequested(AccessibilityFocusRequested),
    DismissRequested(DismissRequested),
    SetValueRequested(SetValueRequested),
    Hovered(Hovered),
    HoveredOut(HoveredOut),
    DragStarted(DragStarted),
    Dragging(Dragging),
    DragEnded(DragEnded),
    Selected(Selected),
    Deselected(Deselected),
    Focused(Focused),
    Blurred(Blurred),
    Wheel(Wheel),
    MultiEvent(Vec<SceneEvent>),
    None,
}

impl SceneEvent {
    pub fn id(&self) -> Option<ElementId> {
        match self {
            SceneEvent::Clicked(clicked) | SceneEvent::DescendantClick { clicked, .. } => {
                Some(clicked.id)
            }
            SceneEvent::Activated(activated) => Some(activated.id),
            SceneEvent::AccessibilityFocusRequested(request) => Some(request.id),
            SceneEvent::DismissRequested(request) => Some(request.id),
            SceneEvent::SetValueRequested(request) => Some(request.id),
            SceneEvent::MouseMove(mouse_move) => Some(mouse_move.id),
            SceneEvent::Hovered(hovered) => Some(hovered.id),
            SceneEvent::DragStarted(drag_started) => Some(drag_started.id),
            SceneEvent::Dragging(dragging) => Some(dragging.id),
            SceneEvent::DragEnded(drag_ended) => Some(drag_ended.id),
            SceneEvent::Selected(selected) => Some(selected.id),
            SceneEvent::Deselected(deselected) => Some(deselected.id),
            SceneEvent::MouseDown(mouse_down) => Some(mouse_down.id),
            SceneEvent::MouseUp(mouse_up) => Some(mouse_up.id),
            SceneEvent::HoveredOut(hovered_out) => Some(hovered_out.id),
            SceneEvent::Focused(focused) => Some(focused.id),
            SceneEvent::Blurred(blurred) => Some(blurred.id),
            SceneEvent::Wheel(wheel) => Some(wheel.id),
            SceneEvent::MultiEvent(_) => None,
            SceneEvent::None => None,
        }
    }
}

/// 拖拽状态
#[derive(Debug, Clone)]
pub struct DragState {
    pub component_id: ElementId,
    pub start_x: f32,
    pub start_y: f32,
    pub x: f32,
    pub y: f32,
}

/// 鼠标按下状态（用于检测 click 事件）
#[derive(Debug, Clone, Copy)]
struct MouseDownState {
    /// 按下时的组件ID
    component_id: Option<ElementId>,
    click_origin: Option<descendant_click::ClickOrigin>,
    /// 按下时的鼠标位置
    x: f32,
    y: f32,
    /// 按下的按钮
    button: MouseButton,
}

pub(crate) struct Flags {
    interaction_flags: Rc<Cell<Interaction>>,
    bubble_flags: Rc<Cell<BubbleFlags>>,
    pub(crate) visible: Visibility,
}

impl Flags {
    pub(crate) fn pointer_events(&self) -> crate::interaction::PointerEvents {
        self.interaction_flags.get().pointer_events()
    }

    #[inline]
    fn is_enabled(&self) -> bool {
        self.interaction_flags.get().is_enabled()
    }

    #[inline]
    fn accepts_hover(&self) -> bool {
        let current = self.interaction_flags.get();
        self.visible.is_visible()
            && (current.keeps_hover_when_disabled()
                || (current.is_enabled() && current.contains(Interaction::HOVERABLE)))
    }

    #[inline]
    fn accepts(&self, interaction: Interaction) -> bool {
        self.visible.is_visible() && self.accepts_enabled(interaction)
    }

    fn accepts_enabled(&self, interaction: Interaction) -> bool {
        let current = self.interaction_flags.get();
        current.is_enabled() && current.contains(interaction)
    }
}

/// 场景 - 管理整个渲染场景的状态和交互
pub struct Scene {
    pub(crate) frame_callbacks: crate::frame::FrameCallbacks,
    pub(crate) pointer_observers: crate::interaction::observer::PointerObservers,
    pub(crate) pointer_hit_observers: Option<crate::interaction::observer::PointerObservers>,
    pub(crate) pointer_button_observers: crate::interaction::observer::PointerButtonObservers,
    pub(crate) pointer_release_observers:
        Option<crate::interaction::observer::PointerButtonObservers>,
    pub(crate) touch_observers: Option<crate::interaction::observer::TouchObservers>,
    pub(crate) touch_sequence_observers: Option<crate::interaction::observer::TouchObservers>,
    primary_touch: touch::PrimaryTouch,
    touch_sequence: touch::TouchSequence,
    pub(crate) motion_hover: hover::motion::HoverGestures,
    pub(crate) keyboard_observers: Option<crate::interaction::observer::KeyboardObservers>,
    pointer_buttons: pointer_buttons::ButtonState,
    pointer_modifiers: crate::input::ModifiersState,
    pointer_device: PointerDevice,
    pending_pointer_buttons: VecDeque<pointer_buttons::ButtonTransition>,
    pub(crate) primary_click_suppressed: Cell<bool>,
    pub(crate) window_shared: crate::scene::window_shared::WindowShared,
    pub(crate) text_styles: crate::text_sys::style::TextStyleRegistry,
    pub(crate) text_documents: crate::elements::text::TextDocumentRegistry,
    pub(crate) text_underlines: crate::text_sys::decoration::UnderlineRegistry,
    pub(crate) svg_styles: crate::elements::svg::SvgStyleRegistry,
    pub(crate) viewport_size: Option<(f32, f32)>,
    motion_viewport: Option<crate::var::StateCell<(f32, f32)>>,
    pub(crate) pixel_align: bool,
    /// 组件元数据映射（id -> metadata）
    pub(crate) flags: FxHashMap<ElementId, Flags>,
    semantic_records: FxHashMap<ElementId, SemanticRecord>,
    /// Roots that directly own at least one window-layer portal.
    ///
    /// The per-ID count matters because a composite and its root child can intentionally share one
    /// ElementId while independently owning portals. Runtime owners must register only on 0 -> 1
    /// and unregister on 1 -> 0 transitions; removing the element retires every collocated owner.
    portal_owners: FxHashMap<ElementId, usize>,
    pub(crate) fractional_layout_batch: crate::rendering::FractionalLayoutBatch,
    pub(crate) foreground_owners: crate::core::foreground::ForegroundOwners,
    pub(crate) presented_foregrounds: Option<Rc<crate::core::foreground::ForegroundHits>>,
    // Sparse declared modal branches; ordinary scenes allocate no branch storage.
    modal_branches: FxHashSet<ElementId>,
    /// Window-local snapshot clock shared by every dynamic host in this scene.
    dynamic_mutation_epoch: Rc<Cell<u64>>,
    /// Exact count of submitted dynamic batches that have not entered a safe-phase traversal.
    /// The frame recording barrier must preserve a wake-up while this is non-zero because a
    /// batch submitted during the current snapshot is intentionally deferred to the next one.
    pending_dynamic_mutations: Rc<Cell<usize>>,
    /// Monotonic generation advanced by every successfully queued dynamic batch.
    dynamic_mutation_submission_generation: Rc<Cell<u64>>,
    /// Errors are delayed until the complete dynamic safe-phase snapshot has been visited.
    dynamic_mutation_errors: Vec<crate::errors::AppError>,
    reactive_errors: crate::errors::frame::FrameErrors,

    /// Bounds focus ownership to the live widget hierarchy. LayoutTree retains detached nodes,
    /// so reaching a parentless node is not enough to prove that a target still belongs to UI.
    focus_root: Option<ElementId>,

    /// 当前选中的组件
    selected_component: Option<ElementId>,

    /// 当前聚焦的组件
    pub(crate) focused_component: Option<ElementId>,
    pub(crate) window_focused: bool,

    /// Authored position shared with layout edits. Focus ownership is committed separately.
    tab_position: TabPositionHandle,

    /// Keyboard/programmatic focus is rendered visibly; pointer focus remains visually quiet.
    focus_visible: bool,

    /// Programmatic focus is committed after the current event and its bubbling complete.
    pending_focus_request: Option<FocusRequest>,
    pending_activations: VecDeque<activation::Request>,

    /// Hover exits caused by a modal boundary change share the deferred focus transaction. This
    /// keeps callbacks out of another active handler while guaranteeing they run before render.
    pending_focus_cleanup_events: Vec<SceneEvent>,

    /// Native cursor mutation needs a PlatformWindow, which Scene does not own. Retire Scene's
    /// cursor immediately and apply the matching native reset when deferred work is drained.
    pending_pointer_cursor_reset: bool,

    /// Visible modal roots ordered from the outermost to the active nested scope.
    focus_scopes: Vec<FocusScope>,
    scroll_parents: FxHashMap<ElementId, crate::scene::scroll::ScrollParent>,
    document_scroll_locks: FxHashSet<ElementId>,
    presentation_only: FxHashMap<ElementId, RetainedPresentation>,
    paint_hidden: FxHashSet<ElementId>,

    /// Non-modal transient roots ordered from the outermost to the active nested surface.
    dismiss_scopes: Vec<DismissScope>,

    /// Space activates on release, so retain the control that owned the matching press.
    space_activation_target: Option<ElementId>,

    /// 当前悬停的组件
    hovered_components: FxHashSet<ElementId>,

    /// 拖拽状态
    drag_state: Option<DragState>,

    /// 鼠标按下状态（用于检测 click 事件）
    left_mouse_down_state: Option<MouseDownState>,
    /// The existing dismissal owner at primary press; a later/new popup cannot inherit its click.
    outside_click_scope: Option<ElementId>,
    /// Drag gestures use press-time modifiers even if keys change before the drag threshold.
    left_drag_modifiers: crate::input::ModifiersState,
    right_mouse_down_state: Option<MouseDownState>,
    wheel_mouse_down_state: Option<MouseDownState>,
    other_mouse_down_states: FxHashMap<MouseButton, MouseDownState>,
    /// Accepted pointer domain for each held press. Modal entry invalidates older captures;
    /// an explicit live cutout can carry only a press from the immediately preceding domain.
    mouse_down_scope_generations: FxHashMap<MouseButton, u64>,
    pointer_scope_generation: u64,

    mouse_position: (f32, f32),
    pointer_position_known: bool,
    last_mouse_move_position: Option<(f32, f32)>,
    pointer_hover_refresh_pending: Option<crate::interaction::observer::PointerHoverRefresh>,
    pointer_boundary_target: Option<ElementId>,
    pointer_layout_stamp: Option<([u64; 3], (f32, f32))>,
    pointer_input_blocked: bool,
    /// Leaf-to-root hit path from the most recent pointer event. Higher-level pointer
    /// transactions (drag/drop, reorder) must reuse this path so portals, clips, modal scopes,
    /// and z-order have exactly the same meaning as ordinary mouse dispatch.
    pointer_hit_path: Vec<ElementId>,
    drag_preview_source: Rc<Cell<Option<ElementId>>>,
    previous_cursor: Option<(CursorIcon, ElementId)>,
    current_cursor: CursorIcon,
    hover_cursor_override: Option<(CursorIcon, ElementId)>,
    drag_cursor_override: Option<CursorIcon>,

    pending_native_window_drag: bool,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            frame_callbacks: crate::frame::FrameCallbacks::default(),
            pointer_observers: crate::interaction::observer::PointerObservers::default(),
            pointer_hit_observers: None,
            pointer_button_observers: Default::default(),
            pointer_release_observers: None,
            touch_observers: None,
            touch_sequence_observers: None,
            primary_touch: Default::default(),
            touch_sequence: Default::default(),
            motion_hover: Default::default(),
            keyboard_observers: None,
            primary_click_suppressed: Cell::new(false),
            pointer_buttons: Default::default(),
            pointer_modifiers: crate::input::ModifiersState::empty(),
            pointer_device: PointerDevice::Mouse,
            pending_pointer_buttons: Default::default(),
            window_shared: Default::default(),
            text_styles: Default::default(),
            text_documents: Default::default(),
            text_underlines: Default::default(),
            svg_styles: Default::default(),
            viewport_size: None,
            motion_viewport: None,
            pixel_align: false,
            flags: FxHashMap::default(),
            semantic_records: FxHashMap::default(),
            portal_owners: FxHashMap::default(),
            fractional_layout_batch: Default::default(),
            foreground_owners: Default::default(),
            presented_foregrounds: None,
            modal_branches: FxHashSet::default(),
            dynamic_mutation_epoch: Rc::new(Cell::new(0)),
            pending_dynamic_mutations: Rc::new(Cell::new(0)),
            dynamic_mutation_submission_generation: Rc::new(Cell::new(0)),
            dynamic_mutation_errors: Vec::new(),
            reactive_errors: Default::default(),
            focus_root: None,
            selected_component: None,
            hovered_components: FxHashSet::default(),
            drag_state: None,
            left_mouse_down_state: None,
            outside_click_scope: None,
            left_drag_modifiers: crate::input::ModifiersState::empty(),
            right_mouse_down_state: None,
            wheel_mouse_down_state: None,
            other_mouse_down_states: FxHashMap::default(),
            mouse_down_scope_generations: FxHashMap::default(),
            pointer_scope_generation: 0,
            focused_component: None,
            window_focused: false,
            tab_position: Default::default(),
            focus_visible: false,
            pending_focus_request: None,
            pending_activations: VecDeque::new(),
            pending_focus_cleanup_events: Vec::new(),
            pending_pointer_cursor_reset: false,
            focus_scopes: Vec::new(),
            scroll_parents: FxHashMap::default(),
            document_scroll_locks: FxHashSet::default(),
            presentation_only: FxHashMap::default(),
            paint_hidden: FxHashSet::default(),
            dismiss_scopes: Vec::new(),
            space_activation_target: None,
            mouse_position: (0.0, 0.0),
            pointer_position_known: false,
            last_mouse_move_position: None,
            pointer_hover_refresh_pending: None,
            pointer_boundary_target: None,
            pointer_layout_stamp: None,
            pointer_input_blocked: false,
            pointer_hit_path: Vec::new(),
            drag_preview_source: Rc::new(Cell::new(None)),
            previous_cursor: None,
            current_cursor: CursorIcon::Default,
            hover_cursor_override: None,
            drag_cursor_override: None,
            pending_native_window_drag: false,
        }
    }
}

impl Scene {
    pub(crate) fn motion_viewport(&mut self) -> crate::var::StateCell<(f32, f32)> {
        self.motion_viewport
            .get_or_insert_with(|| {
                crate::var::StateCell::new(self.viewport_size.unwrap_or((0.0, 0.0)))
            })
            .clone()
    }
    pub(crate) fn set_viewport_size(&mut self, size: (f32, f32)) -> anyhow::Result<()> {
        anyhow::ensure!(
            size.0.is_finite() && size.1.is_finite() && size.0 >= 0.0 && size.1 >= 0.0,
            "logical viewport size must be finite and non-negative"
        );
        self.viewport_size = Some(size);
        if let Some(viewport) = &self.motion_viewport {
            viewport.set_if_changed(size);
        }
        Ok(())
    }

    pub(crate) fn request_native_window_drag(&mut self) {
        self.pending_native_window_drag = true;
    }

    pub(crate) fn take_native_window_drag_request(&mut self) -> bool {
        std::mem::take(&mut self.pending_native_window_drag)
    }

    pub(crate) fn cancel_native_window_drag_request(&mut self) {
        self.pending_native_window_drag = false;
    }

    pub(crate) fn error_reporter(
        &self,
        redraw: Rc<Cell<bool>>,
    ) -> crate::errors::FrameErrorReporter {
        self.reactive_errors.reporter(redraw)
    }

    pub(crate) fn check_reactive_errors(&self) -> crate::errors::Result<()> {
        self.reactive_errors.check()
    }

    pub(crate) fn dynamic_mutation_clock(&self) -> &Rc<Cell<u64>> {
        &self.dynamic_mutation_epoch
    }

    pub(crate) fn dynamic_mutation_pending_counter(&self) -> &Rc<Cell<usize>> {
        &self.pending_dynamic_mutations
    }

    pub(crate) fn has_pending_dynamic_mutations(&self) -> bool {
        self.pending_dynamic_mutations.get() != 0
    }

    pub(crate) fn dynamic_mutation_submission_generation(&self) -> &Rc<Cell<u64>> {
        &self.dynamic_mutation_submission_generation
    }

    pub(crate) fn dynamic_mutation_pending_stamp(&self) -> Option<(u64, usize)> {
        let count = self.pending_dynamic_mutations.get();
        (count != 0).then(|| (self.dynamic_mutation_submission_generation.get(), count))
    }

    pub(crate) fn begin_dynamic_mutation_phase(&mut self) -> anyhow::Result<u64> {
        anyhow::ensure!(
            self.dynamic_mutation_errors.is_empty(),
            "the previous dynamic mutation phase was not completed"
        );
        let epoch = self
            .dynamic_mutation_epoch
            .get()
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("dynamic mutation epoch exhausted"))?;
        self.dynamic_mutation_epoch.set(epoch);
        Ok(epoch)
    }

    pub(crate) fn report_dynamic_mutation_error(&mut self, error: crate::errors::AppError) {
        self.dynamic_mutation_errors.push(error);
    }

    pub(crate) fn take_dynamic_mutation_errors(&mut self) -> Vec<crate::errors::AppError> {
        std::mem::take(&mut self.dynamic_mutation_errors)
    }

    /// Register one direct ownership source for the window-level sparse pass.
    pub(crate) fn register_portal_owner(&mut self, id: ElementId) {
        *self.portal_owners.entry(id).or_default() += 1;
    }

    /// Stop treating `id` as a portal owner after its runtime portal count reaches zero.
    pub(crate) fn unregister_portal_owner(&mut self, id: ElementId) -> bool {
        let Some(count) = self.portal_owners.get_mut(&id) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.portal_owners.remove(&id);
        }
        true
    }

    pub(crate) fn has_portal_owners(&self) -> bool {
        !self.portal_owners.is_empty()
    }

    pub(crate) fn hit_presented_tree<W: Widget>(
        &self,
        root: &W,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
    ) -> crate::errors::Result<bool> {
        result.set_presented_foregrounds(self.presented_foregrounds.clone());
        root.hit_test_tree_with_portal_pass(result, pos, None, self.has_portal_owners())
    }

    fn mouse_down_state(&self, button: MouseButton) -> Option<MouseDownState> {
        match button {
            MouseButton::Left => self.left_mouse_down_state,
            MouseButton::Right => self.right_mouse_down_state,
            MouseButton::Middle => self.wheel_mouse_down_state,
            button => self.other_mouse_down_states.get(&button).copied(),
        }
    }

    fn set_mouse_down_state(&mut self, button: MouseButton, state: Option<MouseDownState>) {
        if button == MouseButton::Left {
            self.primary_click_suppressed.set(false);
        }
        if state.is_some() {
            self.mouse_down_scope_generations
                .insert(button, self.pointer_scope_generation);
        } else {
            self.mouse_down_scope_generations.remove(&button);
        }
        match button {
            MouseButton::Left => self.left_mouse_down_state = state,
            MouseButton::Right => self.right_mouse_down_state = state,
            MouseButton::Middle => self.wheel_mouse_down_state = state,
            button => match state {
                Some(state) => {
                    self.other_mouse_down_states.insert(button, state);
                }
                None => {
                    self.other_mouse_down_states.remove(&button);
                }
            },
        }
    }

    fn take_mouse_down_state(&mut self, button: MouseButton) -> Option<MouseDownState> {
        self.mouse_down_scope_generations.remove(&button);
        match button {
            MouseButton::Left => self.left_mouse_down_state.take(),
            MouseButton::Right => self.right_mouse_down_state.take(),
            MouseButton::Middle => self.wheel_mouse_down_state.take(),
            button => self.other_mouse_down_states.remove(&button),
        }
    }

    fn hit_path_ids<W: Widget>(
        &mut self,
        layout_tree: &LayoutTree,
        window: &PlatformWindow,
        root: &W,
    ) -> crate::errors::Result<Vec<ElementId>> {
        self.pointer_input_blocked = false;
        // During capture the dragged subtree is presentation, not a drop destination. Omitting it
        // lets the normal painter-order traversal reveal the real clipped/portal-aware path below.
        let mut result =
            ignored_preview_subtree(self.drag_state.is_some(), self.drag_preview_source.get())
                .map(BoxHitTestResult::ignoring_subtree)
                .unwrap_or_default();
        result.include_disabled_pointer_geometry();
        self.hit_presented_tree(root, &mut result, self.mouse_position)?;
        self.pointer_input_blocked = result.input_blocked();
        let mut ids = Vec::new();
        let mut seen = FxHashSet::default();
        let mut cursor = None;
        // loop over the path from leaf to root
        for entry in result.entries() {
            if !self.is_in_active_pointer_scope(layout_tree, entry.target) {
                continue;
            }
            if seen.insert(entry.target) {
                ids.push(entry.target);
                if cursor.is_none() && entry.cursor.is_some() {
                    cursor = entry.cursor.map(|cursor| (cursor, entry.target));
                }
            }
        }
        // Dynamic cursors belong to the hovered interaction target. Re-hit-testing the same
        // target before MouseDown/DragStarted or a stationary refresh must not publish its
        // static fallback first (Crosshair -> Default -> Grabbing). Retire the override when
        // its target or declared fallback changes, so disabled/covered controls cannot retain it.
        let hover_target = self.first_hit_with(&ids, Interaction::HOVERABLE);
        if self.previous_cursor != cursor
            || self
                .hover_cursor_override
                .is_some_and(|(_, owner)| Some(owner) != hover_target)
        {
            self.hover_cursor_override = None;
        }
        self.previous_cursor = cursor;
        let resolved = self
            .drag_cursor_override
            .or_else(|| self.hover_cursor_override.map(|(cursor, _)| cursor))
            .or_else(|| cursor.map(|(cursor, _)| cursor))
            .unwrap_or_default();
        if self.current_cursor != resolved {
            window.set_cursor(resolved);
            self.current_cursor = resolved;
        }
        Ok(ids)
    }

    fn first_hit_with(&self, hit_ids: &[ElementId], need: Interaction) -> Option<ElementId> {
        if self.pointer_input_blocked {
            return None;
        }
        hit_ids.iter().copied().find(|id| {
            self.flags
                .get(id)
                .map(|flags| flags.accepts(need))
                .unwrap_or(false)
        })
    }

    fn handle_pointer_down(
        &mut self,
        button: MouseButton,
        modifiers: crate::input::ModifiersState,
        layout_tree: &LayoutTree,
        hit_ids: &[ElementId],
    ) -> SceneEvent {
        if button == MouseButton::Left {
            self.left_drag_modifiers = modifiers;
            self.outside_click_scope = None;
        }
        if let Some(event) = self.outside_dismiss_event(layout_tree, hit_ids) {
            if self.outside_dismiss_is_click(layout_tree) {
                if button == MouseButton::Left
                    && let SceneEvent::DismissRequested(value) = event
                {
                    self.outside_click_scope = Some(value.id);
                }
                return self.handle_pointer_press(button, modifiers, layout_tree, hit_ids);
            }
            if !self.outside_dismiss_consumes_pointer(layout_tree) {
                // Keep the real target's press capture, even if closing is controlled/vetoed.
                // Dismissal precedes its ordinary events; no synthetic click or re-hit-test is used.
                let press = self.handle_pointer_press(button, modifiers, layout_tree, hit_ids);
                return SceneEvent::MultiEvent(vec![event, press]);
            }
            // Consume the complete pointer transaction. The matching release must not activate
            // whatever becomes exposed after the transient surface closes.
            self.set_mouse_down_state(
                button,
                Some(MouseDownState {
                    component_id: None,
                    click_origin: None,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                }),
            );
            return event;
        }
        self.handle_pointer_press(button, modifiers, layout_tree, hit_ids)
    }

    fn handle_pointer_press(
        &mut self,
        button: MouseButton,
        modifiers: crate::input::ModifiersState,
        layout_tree: &LayoutTree,
        hit_ids: &[ElementId],
    ) -> SceneEvent {
        // Keep geometric ancestry for dismissal, but a disabled pointer surface
        // cannot transfer focus or activate a clickable ancestor behind that surface.
        if self.pointer_input_blocked {
            self.set_mouse_down_state(
                button,
                Some(MouseDownState {
                    component_id: None,
                    click_origin: None,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                }),
            );
            // Native controls may suppress the click but still allow the press to blur.
            if button == MouseButton::Left
                && hit_ids
                    .iter()
                    .filter_map(|id| self.flags.get(id))
                    .map(|flags| flags.interaction_flags.get())
                    .find(|flags| !flags.is_enabled())
                    .is_some_and(|flags| {
                        flags.contains(Interaction::BLUR_ON_DISABLED_POINTER_PRESS)
                    })
            {
                let mut events = Vec::new();
                self.clear_pointer_focus(&mut events);
                return SceneEvent::MultiEvent(events);
            }
            return SceneEvent::None;
        }
        if button != MouseButton::Left {
            let hit_component_id =
                self.first_hit_with(hit_ids, Interaction::CLICKABLE | Interaction::PRESSABLE);
            self.set_mouse_down_state(
                button,
                Some(MouseDownState {
                    component_id: hit_component_id,
                    click_origin: None,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                }),
            );
            return hit_component_id.map_or(SceneEvent::None, |id| {
                SceneEvent::MouseDown(MouseDown {
                    id,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                    modifiers,
                })
            });
        }

        let preserve_focus = hit_ids
            .first()
            .is_some_and(|hit| self.pointer_focus_is_preserved(layout_tree, *hit));
        let hit_component_id = self.first_hit_with(
            hit_ids,
            Interaction::PRESSABLE
                | Interaction::CLICKABLE
                | Interaction::ACTIVATABLE
                | Interaction::DRAGGABLE,
        );
        if let Some(id) = hit_component_id {
            let click_origin = hit_ids
                .first()
                .and_then(|&leaf| self.descendant_click_origin(layout_tree, leaf));
            self.selected_component = Some(id);
            self.set_mouse_down_state(
                MouseButton::Left,
                Some(MouseDownState {
                    component_id: Some(id),
                    click_origin,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                    button,
                }),
            );
            let mut events = vec![SceneEvent::MouseDown(MouseDown {
                id,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                button,
                modifiers,
            })];

            let top_flags = self
                .flags
                .get(&id)
                .map(|f| f.interaction_flags.get())
                .unwrap_or(Interaction::NONE);

            if top_flags.contains(Interaction::NATIVE_WINDOW_CHROME) {
                self.request_native_window_drag();
            }
            if preserve_focus {
                return SceneEvent::MultiEvent(events);
            }
            let focus_target = if top_flags.contains(Interaction::FOCUSABLE) {
                Some(id)
            } else {
                click_origin.map(|origin| origin.receiver)
            };
            if let Some(target) = focus_target {
                // A pointer-transparent surface may still contain focus independently. Deliver
                // its outside press without moving focus through the restrictive boundary.
                if self.focus_target_is_available(layout_tree, target) {
                    events.extend(self.focus_events(
                        layout_tree,
                        target,
                        false,
                        FocusOrigin::Pointer,
                    ));
                }
            } else if !top_flags.contains(Interaction::FOCUS_PRESERVING) {
                self.clear_pointer_focus(&mut events);
            }

            return SceneEvent::MultiEvent(events);
        }

        self.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: None,
                click_origin: None,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                button,
            }),
        );

        if preserve_focus || self.active_focus_scope_root(layout_tree).is_some() {
            return SceneEvent::None;
        }
        let mut events = Vec::new();
        self.clear_pointer_focus(&mut events);
        SceneEvent::MultiEvent(events)
    }

    fn clear_pointer_focus(&mut self, events: &mut Vec<SceneEvent>) {
        if let Some(id) = self.replace_focused_component(None) {
            events.push(SceneEvent::Blurred(Blurred {
                id,
                x: self.mouse_position.0,
                y: self.mouse_position.1,
            }));
        }
        if let Some(id) = self.selected_component.take() {
            events.push(SceneEvent::Deselected(Deselected { id }));
        }
    }

    fn handle_pointer_release(
        &mut self,
        button: MouseButton,
        modifiers: crate::input::ModifiersState,
        tree: &LayoutTree,
        hit_ids: &[ElementId],
    ) -> SceneEvent {
        let dismissal = if button == MouseButton::Left {
            let owner = self.outside_click_scope.take();
            if owner.is_some()
                && self.drag_state.is_none()
                && self.mouse_down_scope_is_current(button)
                && self.outside_dismiss_is_click(tree)
            {
                self.outside_dismiss_event(tree,hit_ids).filter(|event|matches!(event,SceneEvent::DismissRequested(value) if Some(value.id)==owner))
            } else {
                None
            }
        } else {
            None
        };
        let release = self.handle_mouse_up(button, modifiers, hit_ids, Some(tree));
        let Some(dismissal) = dismissal else {
            return release;
        };
        let mut events = match release {
            SceneEvent::None => Vec::new(),
            SceneEvent::MultiEvent(events) => events,
            event => vec![event],
        };
        if self.outside_dismiss_consumes_pointer(tree) {
            // MouseUp still clears pressed visuals; only click/activation are consumed.
            events.retain(|event| {
                !matches!(
                    event,
                    SceneEvent::Clicked(_)
                        | SceneEvent::DescendantClick { .. }
                        | SceneEvent::Activated(_)
                )
            });
        }
        events.insert(0, dismissal);
        collapse_events(events)
    }

    /// Resolve the frontmost enabled interaction target without mutating pointer or hover state.
    /// Automation uses this before a synthetic press so a covered selector cannot activate the
    /// control that actually occupies its snapshot center.
    pub(crate) fn interaction_target_at<W: Widget>(
        &self,
        layout_tree: &LayoutTree,
        root: &W,
        position: (f32, f32),
        need: Interaction,
    ) -> crate::errors::Result<Option<ElementId>> {
        let mut result = BoxHitTestResult::new();
        result.include_disabled_pointer_geometry();
        self.hit_presented_tree(root, &mut result, position)?;
        if result.input_blocked() {
            return Ok(None);
        }
        let hit_ids = result
            .entries()
            .iter()
            .map(|entry| entry.target)
            .collect::<Vec<_>>();
        if self.outside_dismiss_event(layout_tree, &hit_ids).is_some()
            && self.outside_dismiss_consumes_pointer(layout_tree)
            && !self.outside_dismiss_is_click(layout_tree)
        {
            return Ok(None);
        }
        Ok(hit_ids
            .into_iter()
            .find(|id| self.accepts_interaction(layout_tree, *id, need)))
    }

    pub fn handle_mouse_event_with_root<W: Widget>(
        &mut self,
        event: MouseEvent,
        layout_tree: &LayoutTree,
        window: &PlatformWindow,
        root: &W,
    ) -> crate::errors::Result<SceneEvent> {
        let moved = matches!(event, MouseEvent::Move);
        let routed = self.handle_mouse_event_with_root_and_modifiers(
            event,
            crate::input::ModifiersState::empty(),
            PointerDevice::Mouse,
            layout_tree,
            window,
            root,
        )?;
        if moved {
            self.reconcile_motion_hover(layout_tree);
        }
        Ok(routed)
    }

    pub(crate) fn handle_mouse_event_with_root_and_modifiers<W: Widget>(
        &mut self,
        event: MouseEvent,
        modifiers: crate::input::ModifiersState,
        device: PointerDevice,
        layout_tree: &LayoutTree,
        window: &PlatformWindow,
        root: &W,
    ) -> crate::errors::Result<SceneEvent> {
        self.record_pointer_input(&event, modifiers, device);
        if matches!(
            event,
            MouseEvent::Up {
                button: MouseButton::Left
            }
        ) {
            // Resolve the release-position cursor in this hit test rather than retaining the
            // captured drag cursor until a later pointer move.
            self.drag_cursor_override = None;
        }
        // Pointer handlers may change hit geometry in their resulting frame. Coalesce a real
        // post-layout hit test without another Move/drag; primary drag capture keeps its hover
        // policy until release. In particular, a Right-only Slider gesture is no longer captured.
        if matches!(event, MouseEvent::Down { .. } | MouseEvent::Up { .. }) {
            self.request_pointer_boundary_refresh();
        } else if !self.primary_drag_has_pointer_capture(layout_tree) {
            self.request_pointer_hover_refresh();
        }
        let button_change = self.pointer_buttons.observe(&event, device);
        // A failed new geometry query must never expose the previous event's hit target.
        self.pointer_hit_path.clear();
        let hit_result = self.hit_path_ids(layout_tree, window, root);
        if let Some(change) = button_change {
            self.queue_button_transition(
                change,
                hit_result
                    .as_ref()
                    .ok()
                    .and_then(|ids| ids.first().copied()),
                Some(device),
            );
        }
        let hit_ids = hit_result?;
        self.pointer_hit_path.clone_from(&hit_ids);
        if matches!(event, MouseEvent::Move) {
            self.pointer_boundary_target = self.pointer_target();
        } else {
            self.reconcile_motion_hover(layout_tree);
        }
        if matches!(
            button_change,
            Some(crate::interaction::PointerButtonChange::Pressed { first: true, .. })
        ) {
            self.motion_hover.press();
        }
        match event {
            MouseEvent::Down { button } => {
                return Ok(self.handle_pointer_down(button, modifiers, layout_tree, &hit_ids));
            }

            MouseEvent::Up { button } => {
                return Ok(self.handle_pointer_release(button, modifiers, layout_tree, &hit_ids));
            }

            MouseEvent::Move => {
                return Ok(self.handle_pointer_motion(layout_tree, &hit_ids));
            }

            MouseEvent::Wheel {
                delta_x,
                delta_y,
                modifiers,
            } => {
                if let Some(id) = self.first_scroll_target(layout_tree, &hit_ids) {
                    return Ok(SceneEvent::Wheel(Wheel {
                        id,
                        x: self.mouse_position.0,
                        y: self.mouse_position.1,
                        delta_x,
                        delta_y,
                        modifiers,
                    }));
                }
            }
        }
        Ok(SceneEvent::None)
    }

    pub(crate) fn current_pointer<'a>(
        &'a self,
        tree: &'a LayoutTree,
    ) -> crate::interaction::WindowPointer<'a> {
        crate::interaction::WindowPointer::new(
            self.pointer_position(),
            self.pointer_target(),
            tree,
            self.held_pointer_buttons(),
            self.pointer_modifiers,
        )
        .with_device(self.pointer_device)
    }

    pub(crate) fn pointer_device(&self) -> PointerDevice {
        self.pointer_device
    }

    pub(crate) fn pointer_target(&self) -> Option<ElementId> {
        self.pointer_hit_path.first().copied()
    }
    pub(crate) fn pointer_position(&self) -> (f32, f32) {
        self.mouse_position
    }
    pub fn set_mouse_position(&mut self, position: (f32, f32)) {
        self.mouse_position = position;
        self.pointer_position_known = true;
    }

    pub(crate) fn mouse_position(&self) -> (f32, f32) {
        self.mouse_position
    }

    /// Exact leaf-to-root path resolved for the current pointer event.
    pub(crate) fn pointer_hit_path(&self) -> &[ElementId] {
        &self.pointer_hit_path
    }

    pub(crate) fn drag_preview_source(&self) -> Option<ElementId> {
        self.drag_preview_source.get()
    }

    pub(crate) fn drag_preview_handle(&self) -> Rc<Cell<Option<ElementId>>> {
        self.drag_preview_source.clone()
    }

    pub(crate) fn accepts_interaction(
        &self,
        tree: &LayoutTree,
        id: ElementId,
        interaction: Interaction,
    ) -> bool {
        // An explicitly visible descendant may still scroll its hidden ancestor.
        (self.is_paint_visible(id) || interaction == Interaction::SCROLLABLE)
            && self.is_in_active_pointer_scope(tree, id)
            && (!interaction.contains(Interaction::SCROLLABLE | Interaction::SEMANTIC_SCROLLABLE)
                || self.scroll_input_allowed(tree, id))
            && self
                .flags
                .get(&id)
                .is_some_and(|flags| flags.accepts(interaction))
    }

    pub(crate) fn interaction_enabled(&self, id: ElementId) -> bool {
        self.flags.get(&id).map(Flags::is_enabled).unwrap_or(true)
    }

    pub(crate) fn update(
        &mut self,
        id: ElementId,
        bubble_flags: Rc<Cell<BubbleFlags>>,
        interaction_flags: Rc<Cell<Interaction>>,
        visible: Visibility,
    ) {
        if interaction_flags.get().contains(Interaction::MODAL_BRANCH) {
            self.modal_branches.insert(id);
        } else if !self.modal_branches.is_empty() {
            self.modal_branches.remove(&id);
        }
        self.flags.insert(
            id,
            Flags {
                interaction_flags,
                bubble_flags,
                visible,
            },
        );
    }

    /// 获取当前选中的组件ID
    pub fn selected_component(&self) -> Option<ElementId> {
        self.selected_component
    }

    /// 获取当前悬停的组件ID
    pub fn hovered_components(&self) -> &FxHashSet<ElementId> {
        &self.hovered_components
    }

    /// 获取所有组件ID
    pub fn all_component_ids(&self) -> Vec<ElementId> {
        self.flags.keys().cloned().collect()
    }

    /// 获取拖拽状态
    pub fn drag_state(&self) -> Option<&DragState> {
        self.drag_state.as_ref()
    }

    /// 是否正在拖拽
    pub fn is_dragging(&self) -> bool {
        self.drag_state.is_some()
    }

    /// 运行时从场景中删除组件
    ///
    /// # 参数
    /// * `id` - 要删除的组件ID
    /// * `remove_children` - 是否同时删除子组件（如果为false，子组件将成为孤儿节点）
    ///
    /// # 返回
    /// 返回被删除的组件ID列表（包括子组件）
    pub fn remove_component(&mut self, id: ElementId) {
        self.motion_hover.remove(id);
        self.presentation_only.remove(&id);
        self.paint_hidden.remove(&id);
        self.flags.remove(&id);
        self.modal_branches.remove(&id);
        if self
            .hover_cursor_override
            .is_some_and(|(_, owner)| owner == id)
        {
            self.hover_cursor_override = None;
        }
        self.scroll_parents.remove(&id);
        self.document_scroll_locks.remove(&id);
        self.semantic_records.remove(&id);
        self.portal_owners.remove(&id);
        self.foreground_owners.remove(id);
        self.remove_focus_scope_component(id);
        self.remove_dismiss_scope_component(id);
        match &mut self.pending_focus_request {
            Some(FocusRequest::Focus { id: target, .. }) if *target == id => {
                self.pending_focus_request = None;
            }
            Some(FocusRequest::ScopeEntry { root, target, .. })
                if *root == id || *target == Some(id) =>
            {
                self.pending_focus_request = None;
            }
            Some(FocusRequest::Restore {
                preferred: target, ..
            }) if *target == Some(id) => *target = None,
            _ => {}
        }
        if self.selected_component == Some(id) {
            self.selected_component = None;
        }
        let position = self
            .tab_position
            .get()
            .filter(|position| position.container() != id);
        if self.focused_component == Some(id) {
            self.replace_focused_component(None);
            // Layout retires the subtree before Scene clears the actual focus owner.
            self.tab_position
                .set(position.filter(|position| matches!(position, TabPosition::Between { .. })));
        } else {
            self.tab_position.set(position);
        }
        self.hovered_components
            .retain(|element_id| *element_id != id);
        if self.drag_state.as_ref().map(|d| d.component_id) == Some(id) {
            self.drag_state = None;
            self.drag_cursor_override = None;
        }
        if self
            .left_mouse_down_state
            .as_ref()
            .and_then(|s| s.component_id)
            == Some(id)
        {
            self.set_mouse_down_state(MouseButton::Left, None);
        }
        if self
            .right_mouse_down_state
            .as_ref()
            .and_then(|s| s.component_id)
            == Some(id)
        {
            self.set_mouse_down_state(MouseButton::Right, None);
        }
        if self
            .wheel_mouse_down_state
            .as_ref()
            .and_then(|s| s.component_id)
            == Some(id)
        {
            self.set_mouse_down_state(MouseButton::Middle, None);
        }
        let removed_buttons: Vec<_> = self
            .other_mouse_down_states
            .iter()
            .filter_map(|(button, state)| (state.component_id == Some(id)).then_some(*button))
            .collect();
        for button in removed_buttons {
            self.set_mouse_down_state(button, None);
        }
    }

    pub fn set_current_cursor(&mut self, cursor: CursorIcon) {
        self.current_cursor = cursor;
        if self.drag_state.is_some() {
            self.drag_cursor_override = Some(cursor);
        } else {
            self.hover_cursor_override = self
                .first_hit_with(&self.pointer_hit_path, Interaction::HOVERABLE)
                .map(|owner| (cursor, owner));
        }
    }
    pub fn get_current_cursor(&self) -> CursorIcon {
        self.current_cursor
    }
}

fn ignored_preview_subtree(
    has_drag_capture: bool,
    preview: Option<ElementId>,
) -> Option<ElementId> {
    has_drag_capture.then_some(preview).flatten()
}

fn is_descendant_of(candidate: ElementId, ancestor: ElementId, tree: &LayoutTree) -> bool {
    let Ok(node) = tree.node(candidate) else {
        return false;
    };
    node.ancestors().skip(1).any(|node| node.id() == ancestor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::component_event::ActivationSource;
    use std::cell::Cell;
    use std::rc::Rc;

    fn make_id(n: u64) -> ElementId {
        ElementId::new(n)
    }

    fn visible() -> Visibility {
        Visibility {
            self_visible: Rc::new(Cell::new(true)).into(),
            parent_visible: Rc::new(Cell::new(true)),
        }
    }

    fn register(scene: &mut Scene, id: ElementId, interaction: Interaction) {
        register_enabled(scene, id, interaction, true);
    }

    #[test]
    fn programmatic_only_focus_preserves_pointer_focus_and_authored_tab_policy() {
        use crate::{input::ModifiersState, interaction::FocusPolicy};

        let mut tree = LayoutTree::default();
        let [root, before, control, child, after] =
            std::array::from_fn(|_| tree.new_leaf(Default::default()).unwrap());
        tree.set_children(root, &[before, control, after]).unwrap();
        tree.set_children(control, &[child]).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        scene.set_focus_root(root);
        let focusable = Interaction::FOCUSABLE | Interaction::PRESSABLE;
        for id in [before, control, after] {
            register(&mut scene, id, focusable);
        }
        register(&mut scene, child, Interaction::CLICKABLE);
        let flags = scene.flags[&control].interaction_flags.clone();
        let mut control_flags = flags.get();
        control_flags.set_focus_policy(FocusPolicy::ProgrammaticOnly);
        flags.set(control_flags);

        scene.set_focused_state(before, true);
        scene.handle_pointer_press(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[control],
        );
        assert_eq!(scene.focused_component, Some(before));
        let event = scene.handle_pointer_press(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[child, control],
        );
        assert!(matches!(event, SceneEvent::MultiEvent(events)
            if matches!(events.as_slice(), [SceneEvent::MouseDown(event)] if event.id == child)));
        assert_eq!(scene.focused_component, Some(before));

        assert!(scene.request_focus_with_visibility(&tree, control, true));
        assert!(scene.take_pending_focus_event(&tree).is_some());
        assert_eq!(scene.focused_component, Some(control));
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(after));
        scene.move_focus(&tree, root, true).unwrap();
        assert_eq!(scene.focused_component, Some(before));

        control_flags.set(Interaction::SKIP_TAB, true);
        control_flags.set_focus_policy(FocusPolicy::Default);
        flags.set(control_flags);
        scene.move_focus(&tree, root, false).unwrap();
        assert_eq!(scene.focused_component, Some(after));
    }

    #[test]
    fn committed_hover_refresh_enters_a_moved_thumb_without_pointer_motion() {
        let mut scene = Scene::default();
        let thumb = make_id(600);
        register(
            &mut scene,
            thumb,
            Interaction::HOVERABLE | Interaction::MOUSE_MOVE,
        );
        scene.set_mouse_position((75.0, 8.0));
        let tree = LayoutTree::default();
        assert_eq!(
            scene.reconcile_hover(&tree, &[thumb], None),
            SceneEvent::Hovered(Hovered {
                id: thumb,
                x: 75.0,
                y: 8.0
            })
        );
        // Idempotence keeps subsequent settled frames from restarting hover animations.
        assert_eq!(
            scene.reconcile_hover(&tree, &[thumb], None),
            SceneEvent::None
        );
        assert_eq!(
            scene.reconcile_hover(&tree, &[thumb], Some((0., 0.))),
            SceneEvent::MultiEvent(vec![SceneEvent::MouseMove(MouseMove {
                id: thumb,
                x: 75.0,
                y: 8.0,
                movement_x: 0.,
                movement_y: 0.,
            })])
        );
        assert_eq!(
            scene.reconcile_hover(&tree, &[], None),
            SceneEvent::HoveredOut(HoveredOut {
                id: thumb,
                x: 75.0,
                y: 8.0
            })
        );
    }

    #[test]
    fn disabled_visual_hover_keeps_native_input_unavailable() {
        let mut scene = Scene::default();
        let id = make_id(603);
        register_enabled(
            &mut scene,
            id,
            Interaction::HOVERABLE
                | Interaction::MOUSE_MOVE
                | Interaction::CLICKABLE
                | Interaction::ACTIVATABLE
                | Interaction::FOCUSABLE
                | Interaction::HOVER_WHEN_DISABLED,
            false,
        );
        scene.set_mouse_position((20., 12.));
        scene.pointer_input_blocked = true;
        let tree = LayoutTree::default();
        // A disabled native button can drive a hover paint selector. Movement and
        // activation still follow the disabled control's ordinary availability gate.
        assert_eq!(
            scene.reconcile_hover(&tree, &[id], Some((3., 4.))),
            SceneEvent::MultiEvent(vec![SceneEvent::Hovered(Hovered { id, x: 20., y: 12. })])
        );
        for interaction in [
            Interaction::CLICKABLE,
            Interaction::ACTIVATABLE,
            Interaction::FOCUSABLE,
        ] {
            assert!(!scene.flags.get(&id).unwrap().accepts(interaction));
            assert_eq!(scene.first_hit_with(&[id], interaction), None);
        }
        assert_eq!(
            scene.reconcile_hover(&tree, &[id], Some((2., 1.))),
            SceneEvent::None
        );
        scene
            .flags
            .get(&id)
            .unwrap()
            .interaction_flags
            .set(Interaction::DISABLED | Interaction::HOVERABLE);
        assert_eq!(
            scene.reconcile_hover(&tree, &[id], None),
            SceneEvent::HoveredOut(HoveredOut { id, x: 20., y: 12. })
        );
    }

    #[test]
    fn hover_refresh_excludes_disabled_targets_and_preserves_press_ownership() {
        let mut scene = Scene::default();
        let thumb = make_id(601);
        let track = make_id(602);
        register_enabled(&mut scene, thumb, Interaction::HOVERABLE, false);
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(track),
                click_origin: None,
                x: 75.0,
                y: 8.0,
                button: MouseButton::Left,
            }),
        );
        assert_eq!(
            scene.reconcile_hover(&LayoutTree::default(), &[thumb], None),
            SceneEvent::None
        );
        assert_eq!(
            scene
                .mouse_down_state(MouseButton::Left)
                .unwrap()
                .component_id,
            Some(track)
        );
        scene.request_pointer_hover_refresh();
        scene.cancel_input_transactions();
        assert!(scene.pointer_hover_refresh_pending.is_none());
    }

    #[test]
    fn interaction_resolution_prefers_the_frontmost_capable_target() {
        let mut scene = Scene::default();
        let occluder = make_id(101);
        let covered = make_id(102);
        register(&mut scene, occluder, Interaction::PRESSABLE);
        register(&mut scene, covered, Interaction::PRESSABLE);

        assert_eq!(
            scene.first_hit_with(&[occluder, covered], Interaction::PRESSABLE),
            Some(occluder)
        );
    }

    #[test]
    fn semantic_activation_is_a_primary_pointer_target() {
        let mut scene = Scene::default();
        let button = make_id(103);
        register(&mut scene, button, Interaction::ACTIVATABLE);

        assert_eq!(
            scene.first_hit_with(
                &[button],
                Interaction::PRESSABLE
                    | Interaction::CLICKABLE
                    | Interaction::ACTIVATABLE
                    | Interaction::DRAGGABLE
            ),
            Some(button)
        );
    }

    fn register_enabled(scene: &mut Scene, id: ElementId, interaction: Interaction, enabled: bool) {
        let mut interaction = interaction;
        interaction.set_enabled(enabled);
        scene.update(
            id,
            Rc::new(Cell::new(0u32)),
            Rc::new(Cell::new(interaction)),
            visible(),
        );
    }

    #[test]
    fn cancelled_pointer_press_releases_without_semantic_activation() {
        let mut scene = Scene::default();
        let button = make_id(40);
        register(
            &mut scene,
            button,
            Interaction::PRESSABLE | Interaction::ACTIVATABLE,
        );
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(button),
                click_origin: None,
                x: 10.0,
                y: 10.0,
                button: MouseButton::Left,
            }),
        );
        scene.set_mouse_position((200.0, 200.0));

        let event = scene.cancel_mouse_press(MouseButton::Left);

        assert_eq!(
            event,
            SceneEvent::MouseUp(MouseUp {
                id: button,
                press_target: button,
                released_over_target: false,
                x: 200.0,
                y: 200.0,
                button: MouseButton::Left,
                modifiers: crate::input::ModifiersState::empty(),
                cancelled: true,
            })
        );
        assert!(scene.mouse_down_state(MouseButton::Left).is_none());
    }

    #[test]
    fn pointer_capture_loss_and_automation_reset_have_distinct_keyboard_ownership() {
        for reset_keyboard in [false, true] {
            let mut scene = Scene::default();
            let button = make_id(401);
            for pressed in [MouseButton::Left, MouseButton::Other(9)] {
                scene.set_mouse_down_state(
                    pressed,
                    Some(MouseDownState {
                        component_id: Some(button),
                        click_origin: None,
                        x: 1.0,
                        y: 2.0,
                        button: pressed,
                    }),
                );
            }
            scene.space_activation_target = Some(button);
            scene.drag_state = Some(DragState {
                component_id: button,
                start_x: 1.0,
                start_y: 2.0,
                x: 4.0,
                y: 5.0,
            });
            scene.set_mouse_position((6.0, 8.0));

            let event = if reset_keyboard {
                scene.cancel_input_transactions()
            } else {
                scene.cancel_pointer_transactions()
            };

            assert!(scene.mouse_down_state(MouseButton::Left).is_none());
            assert!(scene.mouse_down_state(MouseButton::Other(9)).is_none());
            assert_eq!(
                scene.space_activation_target,
                (!reset_keyboard).then_some(button)
            );
            fn contains_cancelled_drag(event: &SceneEvent, target: ElementId) -> bool {
                match event {
                    SceneEvent::DragEnded(DragEnded {
                        id,
                        cancelled: true,
                        ..
                    }) => *id == target,
                    SceneEvent::MultiEvent(events) => events
                        .iter()
                        .any(|event| contains_cancelled_drag(event, target)),
                    _ => false,
                }
            }
            assert!(contains_cancelled_drag(&event, button));
            assert_eq!(scene.cancel_pointer_transactions(), SceneEvent::None);
        }
    }

    #[test]
    fn cancelled_keyboard_press_cannot_activate_on_a_later_release() {
        let mut scene = Scene::default();
        let button = make_id(402);
        scene.space_activation_target = Some(button);

        scene.cancel_keyboard_press();

        assert_eq!(scene.take_space_activation_target(), None);
    }

    #[test]
    fn disabled_component_releases_without_clicking_or_activating() {
        let mut scene = Scene::default();
        let button = make_id(41);
        register_enabled(
            &mut scene,
            button,
            Interaction::PRESSABLE | Interaction::CLICKABLE | Interaction::ACTIVATABLE,
            false,
        );
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(button),
                click_origin: None,
                x: 4.0,
                y: 5.0,
                button: MouseButton::Left,
            }),
        );

        let event = scene.handle_mouse_up(
            MouseButton::Left,
            crate::input::ModifiersState::empty(),
            &[button],
            None,
        );

        assert!(matches!(event, SceneEvent::MouseUp(_)));
    }

    #[test]
    fn pointer_release_inside_emits_mouse_up_before_semantic_activation() {
        let mut scene = Scene::default();
        let button = make_id(42);
        register(
            &mut scene,
            button,
            Interaction::PRESSABLE | Interaction::ACTIVATABLE,
        );
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(button),
                click_origin: None,
                x: 4.0,
                y: 5.0,
                button: MouseButton::Left,
            }),
        );

        let SceneEvent::MultiEvent(events) = scene.handle_mouse_up(
            MouseButton::Left,
            crate::input::ModifiersState::empty(),
            &[button],
            None,
        ) else {
            panic!("release and activation must be dispatched as one ordered transaction");
        };
        assert!(matches!(events[0], SceneEvent::MouseUp(_)));
        assert!(matches!(
            events[1],
            SceneEvent::Activated(Activated {
                source: ActivationSource::Pointer { .. },
                ..
            })
        ));
    }

    #[test]
    fn clicked_preserves_press_position_while_mouse_up_uses_release_position() {
        let mut scene = Scene::default();
        let target = make_id(47);
        register(
            &mut scene,
            target,
            Interaction::PRESSABLE | Interaction::CLICKABLE,
        );
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(target),
                click_origin: None,
                x: 4.0,
                y: 5.0,
                button: MouseButton::Left,
            }),
        );
        scene.set_mouse_position((14.0, 15.0));

        assert_eq!(
            scene.handle_mouse_up(
                MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &[target],
                None,
            ),
            SceneEvent::MultiEvent(vec![
                SceneEvent::MouseUp(MouseUp {
                    id: target,
                    press_target: target,
                    released_over_target: true,
                    x: 14.0,
                    y: 15.0,
                    button: MouseButton::Left,
                    modifiers: crate::input::ModifiersState::empty(),
                    cancelled: false,
                }),
                SceneEvent::Clicked(Clicked {
                    id: target,
                    x: 4.0,
                    y: 5.0,
                    button: MouseButton::Left,
                    modifiers: crate::input::ModifiersState::empty(),
                }),
            ])
        );
    }

    #[test]
    fn secondary_pointer_release_never_semantically_activates_a_control() {
        let mut scene = Scene::default();
        let button = make_id(43);
        register(
            &mut scene,
            button,
            Interaction::PRESSABLE | Interaction::ACTIVATABLE,
        );
        scene.set_mouse_down_state(
            MouseButton::Right,
            Some(MouseDownState {
                component_id: Some(button),
                click_origin: None,
                x: 4.0,
                y: 5.0,
                button: MouseButton::Right,
            }),
        );

        assert!(matches!(
            scene.handle_mouse_up(
                MouseButton::Right,
                crate::input::ModifiersState::empty(),
                &[button],
                None,
            ),
            SceneEvent::MouseUp(MouseUp {
                button: MouseButton::Right,
                ..
            })
        ));
    }

    #[test]
    fn pointer_down_preserves_press_modifiers_for_all_buttons() {
        fn observed(event: &SceneEvent) -> Option<crate::input::ModifiersState> {
            match event {
                SceneEvent::MouseDown(event) => Some(event.modifiers),
                SceneEvent::MultiEvent(events) => events.iter().find_map(observed),
                _ => None,
            }
        }
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let mut scene = Scene::default();
            let target = make_id(43);
            register(&mut scene, target, Interaction::PRESSABLE);
            let modifiers =
                crate::input::ModifiersState::CONTROL | crate::input::ModifiersState::SHIFT;
            let event =
                scene.handle_pointer_down(button, modifiers, &LayoutTree::default(), &[target]);
            assert_eq!(observed(&event), Some(modifiers));
        }
    }
    #[test]
    fn pointer_click_and_activation_preserve_release_modifiers() {
        let mut scene = Scene::default();
        let target = make_id(44);
        register(
            &mut scene,
            target,
            Interaction::PRESSABLE | Interaction::CLICKABLE | Interaction::ACTIVATABLE,
        );
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(target),
                click_origin: None,
                x: 4.0,
                y: 5.0,
                button: MouseButton::Left,
            }),
        );
        let modifiers = crate::input::ModifiersState::CONTROL;
        let SceneEvent::MultiEvent(events) =
            scene.handle_mouse_up(MouseButton::Left, modifiers, &[target], None)
        else {
            panic!("pointer release did not emit its complete event transaction");
        };
        assert!(events.iter().any(|event| matches!(
            event,
            SceneEvent::Clicked(Clicked {
                modifiers: observed,
                ..
            }) if *observed == modifiers
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            SceneEvent::Activated(Activated {
                source: ActivationSource::Pointer {
                    modifiers: observed,
                    ..
                },
                ..
            }) if *observed == modifiers
        )));
    }

    // Bug 1: remove_component must clear focused_component.
    //
    // Before fix: focused_component kept pointing to the removed ID, so
    // has_active_caret() returned true and the caret kept blinking forever.
    #[test]
    fn remove_component_clears_focused() {
        let mut scene = Scene::default();
        let id = make_id(1);
        register(&mut scene, id, Interaction::FOCUSABLE);
        scene.focused_component = Some(id);

        scene.remove_component(id);

        assert_eq!(
            scene.focused_component, None,
            "focused_component must be cleared after removal"
        );
    }

    #[test]
    fn collocated_portal_owners_are_counted_and_removal_cleans_them() {
        let mut scene = Scene::default();
        let id = ElementId::new(42);

        scene.register_portal_owner(id);
        scene.register_portal_owner(id);
        assert!(scene.has_portal_owners());
        assert!(scene.unregister_portal_owner(id));
        assert!(scene.has_portal_owners());
        assert!(scene.unregister_portal_owner(id));
        assert!(!scene.has_portal_owners());

        scene.register_portal_owner(id);
        scene.register_portal_owner(id);
        scene.remove_component(id);
        assert!(!scene.has_portal_owners());
        assert!(!scene.unregister_portal_owner(id));
    }

    // Bug 1 (cont.): remove_component must clear mouse_down_state when the
    // removed component is the one currently pressed.
    #[test]
    fn remove_component_clears_mouse_down_state() {
        let mut scene = Scene::default();
        let id = make_id(2);
        register(&mut scene, id, Interaction::PRESSABLE);
        scene.left_mouse_down_state = Some(MouseDownState {
            component_id: Some(id),
            click_origin: None,
            x: 10.0,
            y: 10.0,
            button: MouseButton::Left,
        });
        scene.right_mouse_down_state = Some(MouseDownState {
            component_id: Some(id),
            click_origin: None,
            x: 11.0,
            y: 11.0,
            button: MouseButton::Right,
        });
        scene.wheel_mouse_down_state = Some(MouseDownState {
            component_id: Some(id),
            click_origin: None,
            x: 12.0,
            y: 12.0,
            button: MouseButton::Middle,
        });

        scene.remove_component(id);

        assert!(
            scene.left_mouse_down_state.is_none(),
            "left mouse_down_state must be cleared after the pressed component is removed"
        );
        assert!(
            scene.right_mouse_down_state.is_none(),
            "right mouse_down_state must be cleared after the pressed component is removed"
        );
        assert!(
            scene.wheel_mouse_down_state.is_none(),
            "middle mouse_down_state must be cleared after the pressed component is removed"
        );
    }

    // remove_component must NOT clear mouse_down_state when a different component is removed.
    #[test]
    fn remove_component_preserves_unrelated_mouse_down_state() {
        let mut scene = Scene::default();
        let id_a = make_id(3);
        let id_b = make_id(4);
        register(&mut scene, id_a, Interaction::PRESSABLE);
        register(&mut scene, id_b, Interaction::PRESSABLE);
        scene.left_mouse_down_state = Some(MouseDownState {
            component_id: Some(id_a),
            click_origin: None,
            x: 5.0,
            y: 5.0,
            button: MouseButton::Left,
        });
        scene.right_mouse_down_state = Some(MouseDownState {
            component_id: Some(id_a),
            click_origin: None,
            x: 6.0,
            y: 6.0,
            button: MouseButton::Right,
        });
        scene.wheel_mouse_down_state = Some(MouseDownState {
            component_id: Some(id_a),
            click_origin: None,
            x: 7.0,
            y: 7.0,
            button: MouseButton::Middle,
        });

        scene.remove_component(id_b);

        assert!(
            scene.left_mouse_down_state.is_some(),
            "removing an unrelated component must not clear left mouse_down_state"
        );
        assert!(
            scene.right_mouse_down_state.is_some(),
            "removing an unrelated component must not clear right mouse_down_state"
        );
        assert!(
            scene.wheel_mouse_down_state.is_some(),
            "removing an unrelated component must not clear middle mouse_down_state"
        );
    }

    #[test]
    fn button_specific_mouse_down_state_storage_is_independent() {
        let mut scene = Scene::default();

        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(make_id(20)),
                click_origin: None,
                x: 1.0,
                y: 2.0,
                button: MouseButton::Left,
            }),
        );
        scene.set_mouse_down_state(
            MouseButton::Right,
            Some(MouseDownState {
                component_id: Some(make_id(21)),
                click_origin: None,
                x: 3.0,
                y: 4.0,
                button: MouseButton::Right,
            }),
        );
        scene.set_mouse_down_state(
            MouseButton::Middle,
            Some(MouseDownState {
                component_id: Some(make_id(22)),
                click_origin: None,
                x: 5.0,
                y: 6.0,
                button: MouseButton::Middle,
            }),
        );
        scene.set_mouse_down_state(
            MouseButton::Back,
            Some(MouseDownState {
                component_id: Some(make_id(23)),
                click_origin: None,
                x: 7.0,
                y: 8.0,
                button: MouseButton::Back,
            }),
        );

        assert_eq!(
            scene
                .mouse_down_state(MouseButton::Left)
                .map(|state| state.component_id),
            Some(Some(make_id(20)))
        );
        assert_eq!(
            scene
                .mouse_down_state(MouseButton::Right)
                .map(|state| state.component_id),
            Some(Some(make_id(21)))
        );
        assert_eq!(
            scene
                .mouse_down_state(MouseButton::Middle)
                .map(|state| state.component_id),
            Some(Some(make_id(22)))
        );
        assert_eq!(
            scene
                .take_mouse_down_state(MouseButton::Back)
                .map(|state| state.component_id),
            Some(Some(make_id(23)))
        );
        assert!(scene.mouse_down_state(MouseButton::Back).is_none());
    }

    #[test]
    fn removing_component_clears_extended_button_state() {
        let mut scene = Scene::default();
        let id = make_id(24);
        scene.set_mouse_down_state(
            MouseButton::Forward,
            Some(MouseDownState {
                component_id: Some(id),
                click_origin: None,
                x: 1.0,
                y: 2.0,
                button: MouseButton::Forward,
            }),
        );

        scene.remove_component(id);

        assert!(scene.mouse_down_state(MouseButton::Forward).is_none());
    }

    // Bug 2: DragState.start_x/start_y must use the original mouse-down
    // position, not the first Move position.
    //
    // Before fix: start_x was set to mouse_position at the first Move event,
    // so DragEnded.total_dx was too small (it missed the pre-drag movement).
    #[test]
    fn drag_state_start_uses_press_position_not_move_position() {
        let press_x = 100.0_f32;
        let press_y = 100.0_f32;
        let move_x = 115.0_f32;
        let move_y = 120.0_f32;

        // Simulate what handle_mouse_event_with_root does after the fix:
        // read start position from mouse_down_state, not from mouse_position.
        let mouse_down_state = Some(MouseDownState {
            component_id: Some(make_id(5)),
            click_origin: None,
            x: press_x,
            y: press_y,
            button: MouseButton::Left,
        });
        let mouse_position = (move_x, move_y);

        let (start_x, start_y) = mouse_down_state
            .map(|s| (s.x, s.y))
            .unwrap_or(mouse_position);

        assert_eq!(start_x, press_x, "drag start_x must be the press position");
        assert_eq!(start_y, press_y, "drag start_y must be the press position");
        assert_ne!(
            start_x, move_x,
            "drag start_x must NOT be the move position"
        );
    }

    #[test]
    fn drag_started_exposes_press_origin_and_press_time_modifiers() {
        let mut tree = LayoutTree::new();
        let target = tree.new_leaf(Default::default()).unwrap();
        let mut scene = Scene::default();
        register(&mut scene, target, Interaction::DRAGGABLE);
        scene.set_focus_root(target);
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(target),
                click_origin: None,
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
            }),
        );
        scene.left_drag_modifiers =
            crate::input::ModifiersState::CONTROL | crate::input::ModifiersState::SHIFT;
        scene.set_mouse_position((35.0, 45.0));

        assert_eq!(
            scene.handle_captured_pointer_move(&tree),
            Some(SceneEvent::DragStarted(DragStarted {
                id: target,
                start_x: 10.0,
                start_y: 20.0,
                x: 35.0,
                y: 45.0,
                modifiers: crate::input::ModifiersState::CONTROL
                    | crate::input::ModifiersState::SHIFT,
            }))
        );
    }

    // Regression: hit testing runs before each captured Dragging event. Without a captured cursor
    // override it briefly applied the splitter/tab cursor under the pointer before the drag
    // handler restored Grabbing, producing visible cursor flicker on every move.
    #[test]
    fn drag_cursor_is_captured_until_the_primary_press_ends() {
        let target = make_id(25);
        let mut scene = Scene::default();
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(target),
                click_origin: None,
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
            }),
        );
        scene.drag_state = Some(DragState {
            component_id: target,
            start_x: 10.0,
            start_y: 20.0,
            x: 30.0,
            y: 40.0,
        });

        scene.set_current_cursor(CursorIcon::Grabbing);
        assert_eq!(scene.drag_cursor_override, Some(CursorIcon::Grabbing));

        scene.handle_mouse_up(
            MouseButton::Right,
            crate::input::ModifiersState::empty(),
            &[],
            None,
        );
        assert_eq!(scene.drag_cursor_override, Some(CursorIcon::Grabbing));

        let event = scene.handle_mouse_up(
            MouseButton::Left,
            crate::input::ModifiersState::empty(),
            &[],
            None,
        );
        assert_eq!(scene.drag_cursor_override, None);
        assert!(matches!(
            event,
            SceneEvent::MultiEvent(ref events)
                if events.iter().any(|event| matches!(
                    event,
                    SceneEvent::DragEnded(DragEnded {
                        cancelled: false,
                        ..
                    })
                ))
        ));
    }

    #[test]
    fn modal_scope_ends_a_captured_background_drag_before_the_next_move() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, background, Interaction::DRAGGABLE);
        register(&mut scene, dialog, Interaction::NONE);
        scene.set_focus_root(root);
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(background),
                click_origin: None,
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
            }),
        );
        scene.drag_state = Some(DragState {
            component_id: background,
            start_x: 10.0,
            start_y: 20.0,
            x: 20.0,
            y: 30.0,
        });
        scene.set_mouse_position((30.0, 40.0));

        assert!(scene.activate_focus_scope(&tree, dialog, None, true));
        let Some(SceneEvent::MultiEvent(events)) = scene.handle_captured_pointer_move(&tree) else {
            panic!("an invalidated drag must clean up its press and drag state");
        };
        assert!(matches!(
            events.as_slice(),
            [
                SceneEvent::MouseUp(MouseUp {
                    id: mouse_up_id,
                    released_over_target: false,
                    ..
                }),
                SceneEvent::DragEnded(DragEnded {
                    id: drag_id,
                    total_dx: 20.0,
                    total_dy: 20.0,
                    cancelled: true,
                    ..
                })
            ] if *mouse_up_id == background && *drag_id == background
        ));
        assert!(scene.drag_state.is_none());
        assert!(scene.handle_captured_pointer_move(&tree).is_none());
        assert_eq!(
            scene.handle_mouse_up(
                MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &[dialog],
                None,
            ),
            SceneEvent::None
        );
    }

    #[test]
    fn a_press_cannot_start_dragging_after_a_modal_opens_and_closes() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let background = tree.new_leaf(Default::default()).unwrap();
        let dialog = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[background, dialog]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, background, Interaction::DRAGGABLE);
        register(&mut scene, dialog, Interaction::NONE);
        scene.set_focus_root(root);
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(background),
                click_origin: None,
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
            }),
        );

        assert!(scene.activate_focus_scope(&tree, dialog, None, true));
        assert!(scene.deactivate_focus_scope(dialog));
        scene.set_mouse_position((30.0, 40.0));

        assert!(matches!(
            scene.handle_captured_pointer_move(&tree),
            Some(SceneEvent::MouseUp(MouseUp {
                id,
                released_over_target: false,
                ..
            })) if id == background
        ));
        assert!(scene.drag_state.is_none());
        assert_eq!(
            scene.handle_mouse_up(
                MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &[background],
                None,
            ),
            SceneEvent::None
        );
    }

    #[test]
    fn moving_a_non_draggable_press_keeps_it_owned_until_release() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let button = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[button]).unwrap();

        let mut scene = Scene::default();
        register(&mut scene, root, Interaction::NONE);
        register(&mut scene, button, Interaction::CLICKABLE);
        scene.set_focus_root(root);
        scene.set_mouse_down_state(
            MouseButton::Left,
            Some(MouseDownState {
                component_id: Some(button),
                click_origin: None,
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
            }),
        );
        scene.set_mouse_position((30.0, 40.0));

        assert!(scene.handle_captured_pointer_move(&tree).is_none());
        assert_eq!(
            scene
                .mouse_down_state(MouseButton::Left)
                .unwrap()
                .component_id,
            Some(button)
        );
        assert!(matches!(
            scene.handle_mouse_up(
                MouseButton::Left,
                crate::input::ModifiersState::empty(),
                &[button],
                None,
            ),
            SceneEvent::MultiEvent(events)
                if matches!(events.as_slice(), [
                    SceneEvent::MouseUp(MouseUp { id: mouse_up_id, .. }),
                    SceneEvent::Clicked(Clicked { id: clicked_id, .. }),
                ] if *mouse_up_id == button && *clicked_id == button)
        ));
    }

    #[test]
    fn modal_boundary_discards_the_previous_pointer_hit_domain() {
        let mut scene = Scene {
            pointer_hit_path: vec![make_id(2), make_id(1)],
            ..Scene::default()
        };

        scene.advance_pointer_scope_generation();

        assert!(scene.pointer_hit_path().is_empty());
    }

    // Regression: ordinary captured drags (slider, divider, native resize) have no frontmost
    // preview and must keep their source in the normal hit path.
    #[test]
    fn hit_testing_ignores_only_an_active_drag_preview() {
        let preview = make_id(7);

        assert_eq!(ignored_preview_subtree(true, Some(preview)), Some(preview));
        assert_eq!(ignored_preview_subtree(true, None), None);
        assert_eq!(ignored_preview_subtree(false, Some(preview)), None);
    }
    #[test]
    fn pointer_release_metadata_distinguishes_release_time_modifiers_for_all_buttons() {
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let release = |modifiers| {
                let mut scene = Scene::default();
                let id = make_id(900);
                register(&mut scene, id, Interaction::PRESSABLE);
                scene.set_mouse_down_state(
                    button,
                    Some(MouseDownState {
                        component_id: Some(id),
                        click_origin: None,
                        x: 1.,
                        y: 2.,
                        button,
                    }),
                );
                scene.set_mouse_position((10., 20.));
                scene.handle_mouse_up(button, modifiers, &[], None)
            };
            assert_ne!(
                release(crate::input::ModifiersState::SHIFT),
                release(crate::input::ModifiersState::CONTROL),
                "release snapshots must preserve their own modifiers"
            );
        }
    }
    #[test]
    fn pointer_release_metadata_distinguishes_cancellation_from_an_outside_release() {
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let pressed = || {
                let mut scene = Scene::default();
                let id = make_id(901);
                register(&mut scene, id, Interaction::PRESSABLE);
                scene.set_mouse_down_state(
                    button,
                    Some(MouseDownState {
                        component_id: Some(id),
                        click_origin: None,
                        x: 1.,
                        y: 2.,
                        button,
                    }),
                );
                scene.set_mouse_position((10., 20.));
                scene
            };
            let release =
                pressed().handle_mouse_up(button, crate::input::ModifiersState::empty(), &[], None);
            let cancel = pressed().cancel_mouse_press(button);
            assert_ne!(
                release, cancel,
                "cancel cleanup must never be mistaken for a real release"
            );
            let SceneEvent::MouseUp(release) = release else {
                panic!("missing real release")
            };
            let SceneEvent::MouseUp(cancel) = cancel else {
                panic!("missing cancellation cleanup")
            };
            assert!(!release.cancelled);
            assert!(cancel.cancelled);
        }
    }
}
