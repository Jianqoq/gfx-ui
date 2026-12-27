use crate::motion::Ease;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use anyhow::{Result, bail};
use peniko::kurbo::Affine;
use rustc_hash::FxHashMap;

use crate::{
    MotionPolicy,
    build::{BuildContext, Widget},
    ids::ElementId,
    motion::binding::{BindingId, property::Keyframe},
    scene::event_ctx::EventCtx,
    var::StateCell,
};

use super::ReorderId;

const DEFAULT_DURATION: Duration = Duration::from_millis(180);
const MOTION_EPSILON: f32 = 0.01;
type DragPreviewOverlay = Rc<Cell<Option<ElementId>>>;

/// Pointer-following presentation for a drag source.
///
/// Automatic previews are created by [`DragMotion::attach`]. Complex components whose preview
/// geometry is driven by their own layout model use [`DragPreviewController`].
#[derive(Clone, Default)]
pub struct DragPreview(Option<MotionItem>);

#[derive(Clone)]
struct ManualPreview {
    element: ElementId,
    overlay: Rc<RefCell<Option<DragPreviewOverlay>>>,
}

/// Completion handle for a manually positioned drag preview.
#[derive(Clone)]
pub struct DragPreviewController {
    preview: ManualPreview,
}

impl DragPreviewController {
    /// Create a manually positioned preview for `element`.
    pub fn new(element: &impl Widget) -> Self {
        Self {
            preview: ManualPreview {
                element: element.id(),
                overlay: Rc::new(RefCell::new(None)),
            },
        }
    }

    /// Show the component-controlled preview in the frontmost drag layer.
    pub fn show<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        self.preview.begin(ctx);
    }

    /// Remove the preview and schedule the frame that reveals its normal presentation.
    pub fn dismiss_with<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        if self.preview.dismiss() {
            ctx.request_redraw();
        }
    }

    /// Remove the preview from the frontmost drag layer.
    pub fn dismiss(&self) {
        self.preview.dismiss();
    }
}

impl DragPreview {
    fn source(item: MotionItem) -> Self {
        Self(Some(item))
    }

    /// Forget motion inherited from the logical item previously hosted by a recycled widget.
    ///
    /// Call this when a stable widget instance is rebound to another item. Active and landing
    /// previews retain their baseline until they leave the drag overlay.
    pub fn reset_layout_tracking(&self) {
        if let Some(preview) = &self.0 {
            preview.state.reset_layout_tracking();
        }
    }

    /// Reactive lifetime of the frontmost source presentation, including its landing animation.
    ///
    /// A default preview has no source presentation and returns `None`.
    pub fn presentation_active(&self) -> Option<StateCell<bool>> {
        self.0
            .as_ref()
            .map(|preview| preview.state.preview_active.clone())
    }

    /// Reactive affine used by the frontmost source presentation.
    ///
    /// Composite controls use this to move visual companions that are not descendants of the
    /// source widget. A default preview has no transform and returns `None`.
    #[doc(hidden)]
    pub fn presentation_transform(&self) -> Option<StateCell<Affine>> {
        self.0
            .as_ref()
            .map(|preview| preview.state.transform.clone())
    }

    /// Add a screen-space translation to the current automatic source preview.
    ///
    /// This is intended for application-owned motion constraints such as grid or alignment
    /// snapping. Call it from the source's [`super::DragSource::on_event`] callback after a
    /// `Moved` event; the framework has already applied the raw pointer delta at that point.
    /// The adjustment becomes part of the landing origin instead of modifying only the exposed
    /// transform state.
    pub fn translate_presentation_by(&self, delta: (f32, f32)) -> bool {
        self.0
            .as_ref()
            .is_some_and(|preview| preview.state.translate_drag_presentation_by(delta))
    }

    /// Preserve the current preview position across a component-owned layout-base shift.
    ///
    /// `delta` is the old layout origin minus the new layout origin. Composite virtualized
    /// controls use this when the logical source moves between physical presentation slots before
    /// the generic preview begins its landing animation.
    #[doc(hidden)]
    pub fn rebase_layout_by(&self, delta: (f32, f32)) {
        if let Some(preview) = &self.0 {
            preview.state.rebase_layout_by(delta);
        }
    }

    pub(super) fn begin<Event>(
        &self,
        ctx: &mut EventCtx<'_, Event>,
        pointer: (f32, f32),
    ) -> Result<()> {
        if let Some(preview) = &self.0 {
            preview.begin(ctx, pointer)?;
        }
        Ok(())
    }

    pub(super) fn move_to<Event>(&self, ctx: &mut EventCtx<'_, Event>, pointer: (f32, f32)) {
        if let Some(preview) = &self.0 {
            preview.move_to(ctx, pointer);
        }
    }

    pub(super) fn finish<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        if let Some(preview) = &self.0 {
            preview.finish(ctx);
        }
    }

    pub(super) fn abort(&self, ctx: &mut BuildContext<'_>) {
        if let Some(preview) = &self.0 {
            preview.abort(ctx);
        }
    }
}

impl ManualPreview {
    fn begin<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        let overlay = ctx.scene.drag_preview_handle();
        overlay.set(Some(self.element));
        *self.overlay.borrow_mut() = Some(overlay);
        ctx.request_redraw();
    }

    fn dismiss(&self) -> bool {
        if let Some(overlay) = self.overlay.borrow_mut().take()
            && overlay.get() == Some(self.element)
        {
            overlay.set(None);
            return true;
        }
        false
    }
}

/// Generic pointer-following motion independent of reorder semantics.
#[derive(Clone)]
pub struct DragMotion {
    transition: MotionPolicy,
    animate_layout: LayoutAnimation,
    ignore_ancestor_movement: bool,
}

#[derive(Clone, Default)]
enum LayoutAnimation {
    #[default]
    Never,
    Always,
    While(StateCell<bool>),
}

impl LayoutAnimation {
    fn active(&self) -> bool {
        match self {
            Self::Never => false,
            Self::Always => true,
            Self::While(active) => active.get_val(),
        }
    }
}

impl Default for DragMotion {
    fn default() -> Self {
        Self::new(MotionPolicy::Animated(DEFAULT_DURATION))
    }
}

impl DragMotion {
    pub const fn new(transition: MotionPolicy) -> Self {
        Self {
            transition: transition.normalized(),
            animate_layout: LayoutAnimation::Never,
            ignore_ancestor_movement: false,
        }
    }

    /// Animate non-source layout movement only while `active` is true.
    ///
    /// Virtualized reorder adapters use this to animate projected row movement during a drag
    /// without turning ordinary scrolling or window resize into FLIP animations.
    pub fn animate_layout_changes_while(mut self, active: &StateCell<bool>) -> Self {
        self.animate_layout = LayoutAnimation::While(active.clone());
        self
    }

    /// Animate layout changes relative to the widget's parent instead of ancestor movement.
    ///
    /// Recycled viewport rows use this so scrolling the viewport does not become a FLIP animation.
    /// An active source preview still follows global movement and therefore remains under the
    /// pointer while its scroll container moves.
    pub fn ignore_ancestor_movement(mut self) -> Self {
        self.ignore_ancestor_movement = true;
        self
    }

    /// Replace the motion transition without changing its layout-animation policy.
    pub fn transition(mut self, transition: MotionPolicy) -> Self {
        self.transition = transition.normalized();
        self
    }

    /// Attach a pointer-following preview to a widget without adding reorder behavior.
    pub fn attach<W: Widget>(self, ctx: &mut BuildContext<'_>, widget: &mut W) -> DragPreview {
        DragPreview::source(MotionItem::attach_with_layout(
            ctx,
            widget,
            self.transition,
            self.animate_layout,
            self.ignore_ancestor_movement,
        ))
    }
}

/// Shared FLIP motion for a stable-ID reorder collection.
///
/// Attach each item once. Whenever layout moves an attached item, its previous painted position is
/// preserved and the framework-owned transform animates back to zero. Layout remains the sole order
/// model and Taffy is not rerun on animation frames.
#[derive(Clone)]
pub struct ReorderMotion {
    inner: Rc<RefCell<ReorderMotionInner>>,
    transition: MotionPolicy,
}

impl Default for ReorderMotion {
    fn default() -> Self {
        Self::new(MotionPolicy::Animated(DEFAULT_DURATION))
    }
}

impl ReorderMotion {
    pub fn new(transition: MotionPolicy) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ReorderMotionInner::default())),
            transition: transition.normalized(),
        }
    }

    /// Bind one stable item to this motion group and return its source-preview handle.
    pub fn attach<W: Widget>(
        &self,
        ctx: &mut BuildContext<'_>,
        widget: &mut W,
        item: ReorderId,
    ) -> Result<DragPreview> {
        if self
            .inner
            .borrow()
            .items
            .get(&item)
            .is_some_and(RegisteredMotionItem::is_live)
        {
            bail!("reorder motion item `{item}` is already attached");
        }

        let mut runtime = MotionItem::attach_with_layout(
            ctx,
            widget,
            self.transition,
            LayoutAnimation::Always,
            false,
        );
        runtime.registration = Some(register_motion_item(&self.inner, item, &runtime.state));
        Ok(DragPreview::source(runtime))
    }
}

#[derive(Default)]
struct ReorderMotionInner {
    items: FxHashMap<ReorderId, RegisteredMotionItem>,
}

#[derive(Clone)]
struct RegisteredMotionItem {
    state: Weak<MotionState>,
}

impl RegisteredMotionItem {
    fn is_live(&self) -> bool {
        self.state.strong_count() > 0
    }
}

fn register_motion_item(
    owner: &Rc<RefCell<ReorderMotionInner>>,
    item: ReorderId,
    state: &Rc<MotionState>,
) -> Rc<MotionRegistration> {
    let state = Rc::downgrade(state);
    owner.borrow_mut().items.insert(
        item.clone(),
        RegisteredMotionItem {
            state: state.clone(),
        },
    );
    Rc::new(MotionRegistration {
        owner: Rc::downgrade(owner),
        item,
        state,
    })
}

struct MotionRegistration {
    owner: Weak<RefCell<ReorderMotionInner>>,
    item: ReorderId,
    state: Weak<MotionState>,
}

impl Drop for MotionRegistration {
    fn drop(&mut self) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let mut owner = owner.borrow_mut();
        if owner
            .items
            .get(&self.item)
            .is_some_and(|registered| Weak::ptr_eq(&registered.state, &self.state))
        {
            owner.items.remove(&self.item);
        }
    }
}

struct MotionState {
    transform: StateCell<Affine>,
    offset: Cell<(f32, f32)>,
    from: Cell<(f32, f32)>,
    to: Cell<(f32, f32)>,
    animation: Cell<Option<BindingId>>,
    identity_generation: Cell<u64>,
    animation_identity_generation: Cell<u64>,
    layout_position: Cell<Option<LayoutPosition>>,
    dragging: Cell<bool>,
    preview_active: StateCell<bool>,
    drag_pointer_origin: Cell<(f32, f32)>,
    drag_offset_origin: Cell<(f32, f32)>,
    overlay: RefCell<Option<DragPreviewOverlay>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LayoutPosition {
    global: (f32, f32),
    parent: (f32, f32),
}

impl MotionState {
    fn new() -> Self {
        Self {
            transform: StateCell::new(Affine::IDENTITY),
            offset: Cell::new((0.0, 0.0)),
            from: Cell::new((0.0, 0.0)),
            to: Cell::new((0.0, 0.0)),
            animation: Cell::new(None),
            identity_generation: Cell::new(0),
            animation_identity_generation: Cell::new(0),
            layout_position: Cell::new(None),
            dragging: Cell::new(false),
            preview_active: StateCell::new(false),
            drag_pointer_origin: Cell::new((0.0, 0.0)),
            drag_offset_origin: Cell::new((0.0, 0.0)),
            overlay: RefCell::new(None),
        }
    }

    fn set_offset(&self, offset: (f32, f32)) {
        self.offset.set(offset);
        self.transform
            .set_if_changed(Affine::translate((offset.0 as f64, offset.1 as f64)));
    }

    fn rebase_layout_by(&self, delta: (f32, f32)) {
        let current = self.offset.get();
        self.set_offset((current.0 + delta.0, current.1 + delta.1));
        if let Some(mut position) = self.layout_position.get() {
            position.global = (position.global.0 - delta.0, position.global.1 - delta.1);
            self.layout_position.set(Some(position));
        }
    }

    fn translate_drag_presentation_by(&self, delta: (f32, f32)) -> bool {
        if !self.dragging.get() || !delta.0.is_finite() || !delta.1.is_finite() {
            return false;
        }
        let current = self.offset.get();
        self.set_offset((current.0 + delta.0, current.1 + delta.1));
        true
    }

    fn sample(&self, progress: f32) {
        if self.animation_identity_generation.get() == self.identity_generation.get() {
            self.set_offset(lerp_offset(self.from.get(), self.to.get(), progress));
        }
    }

    fn complete_overlay(&self, element: ElementId) {
        let Some(overlay) = self.overlay.borrow_mut().take() else {
            return;
        };
        // A later drag may already own the shared scene overlay while this source's landing
        // animation is completing. Retire our local presentation state unconditionally, but clear
        // the shared handle only while it still points at this source.
        if overlay.get() == Some(element) {
            overlay.set(None);
        }
        self.preview_active.set_if_changed(false);
    }

    fn reset_layout_tracking(&self) {
        if self.overlay.borrow().is_none() {
            self.identity_generation
                .set(self.identity_generation.get().wrapping_add(1));
            self.layout_position.set(None);
            self.set_offset((0.0, 0.0));
        }
    }
}

#[derive(Clone)]
pub(super) struct MotionItem {
    element: ElementId,
    state: Rc<MotionState>,
    duration: Option<Duration>,
    ignore_ancestor_movement: bool,
    registration: Option<Rc<MotionRegistration>>,
}

impl MotionItem {
    fn attach_with_layout<W: Widget>(
        ctx: &mut BuildContext<'_>,
        widget: &mut W,
        transition: MotionPolicy,
        animate_layout: LayoutAnimation,
        ignore_ancestor_movement: bool,
    ) -> Self {
        let mut runtime = Self::attach(ctx, widget, transition);
        runtime.ignore_ancestor_movement = ignore_ancestor_movement;
        let runtime_for_position = runtime.clone();
        let position_animation = animate_layout.clone();
        widget.on_pos_update(ctx, move |ctx| {
            if let Some(position) =
                runtime_for_position.current_layout_position(ctx.tree, ctx.layout_global_pos)?
            {
                runtime_for_position.layout_moved(ctx, position, position_animation.active());
            }
            Ok(())
        });
        let runtime_for_layout = runtime.clone();
        widget.on_layout_update(ctx, move |ctx| {
            // Rebinding a pooled widget can invalidate its logical motion identity without moving
            // its physical box. Position hooks do not run in that case, so seed the new identity's
            // baseline from the completed layout before a later reorder projection moves it.
            if let Some(position) =
                runtime_for_layout.current_layout_position(ctx.tree, ctx.layout_global_pos)?
            {
                runtime_for_layout.layout_moved(ctx, position, animate_layout.active());
            }
            Ok(())
        });
        runtime
    }

    fn attach<W: Widget>(
        ctx: &mut BuildContext<'_>,
        widget: &mut W,
        transition: MotionPolicy,
    ) -> Self {
        let state = Rc::new(MotionState::new());
        let element = widget.id();
        widget.bind_interaction_transform(&state.transform);
        if let Some(duration) = transition.duration() {
            let sample = state.clone();
            let completion = state.clone();
            let animation = ctx
                .motion_manager
                .binding(element, duration)
                .property(progress_keyframes(), move |progress| {
                    sample.sample(progress)
                })
                .on_complete(move || completion.complete_overlay(element))
                .build();
            state.animation.set(Some(animation));
        }
        Self {
            element,
            state,
            duration: transition.duration(),
            ignore_ancestor_movement: false,
            registration: None,
        }
    }

    pub(super) fn begin<Event>(
        &self,
        ctx: &mut EventCtx<'_, Event>,
        pointer: (f32, f32),
    ) -> Result<()> {
        let position = self.current_layout_position(ctx.tree, ctx.layout_global_pos)?;
        self.cancel(ctx);
        if let Some(position) = position {
            self.state.layout_position.set(Some(position));
        }
        self.state.dragging.set(true);
        self.state.preview_active.set_if_changed(true);
        let overlay = ctx.scene.drag_preview_handle();
        overlay.set(Some(self.element));
        *self.state.overlay.borrow_mut() = Some(overlay);
        self.state.drag_pointer_origin.set(pointer);
        self.state.drag_offset_origin.set(self.state.offset.get());
        Ok(())
    }

    pub(super) fn move_to<Event>(&self, _ctx: &mut EventCtx<'_, Event>, pointer: (f32, f32)) {
        let offset = drag_offset(
            self.state.drag_offset_origin.get(),
            self.state.drag_pointer_origin.get(),
            pointer,
        );
        self.state.set_offset(offset);
    }

    pub(super) fn finish<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        self.state.dragging.set(false);
        self.animate_to_origin(ctx);
    }

    fn layout_moved<Event>(
        &self,
        ctx: &mut EventCtx<'_, Event>,
        new_position: LayoutPosition,
        animate_idle_layout: bool,
    ) {
        let Some(old_position) = self.state.layout_position.replace(Some(new_position)) else {
            return;
        };
        let dragging = self.state.dragging.get();
        let has_preview = self.state.overlay.borrow().is_some();
        let (old_position, new_position) = layout_motion_positions(
            old_position,
            new_position,
            self.ignore_ancestor_movement,
            dragging || has_preview,
        );
        if nearly_equal(old_position, new_position)
            || !should_animate_layout_change(animate_idle_layout, dragging, has_preview)
        {
            return;
        }

        self.cancel(ctx);
        let flipped = flip_offset(old_position, self.state.offset.get(), new_position);
        self.state.set_offset(flipped);
        if dragging {
            // Keep the next pointer sample in the same coordinate space after an external layout
            // change during capture.
            let origin = self.state.drag_offset_origin.get();
            self.state.drag_offset_origin.set((
                origin.0 + old_position.0 - new_position.0,
                origin.1 + old_position.1 - new_position.1,
            ));
        } else {
            self.animate_to_origin(ctx);
        }
    }

    fn current_layout_position(
        &self,
        tree: &crate::layout::LayoutTree,
        positions: &FxHashMap<ElementId, (f32, f32)>,
    ) -> Result<Option<LayoutPosition>> {
        let location = tree.node(self.element)?.location_in_parent();
        let Some(global) = positions.get(&self.element).copied() else {
            return Ok(None);
        };
        Ok(Some(LayoutPosition {
            // This layout-space sample belongs to the same scene traversal as this hook. Deriving
            // it from a cached visual position and a live animation offset can mix samples from
            // different stabilization attempts and apply an old drag translation twice.
            global,
            parent: (location.x, location.y),
        }))
    }

    fn animate_to_origin<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        let current = self.state.offset.get();
        if nearly_equal(current, (0.0, 0.0)) {
            self.state.set_offset((0.0, 0.0));
            self.state.complete_overlay(self.element);
            return;
        }
        let (Some(animation), Some(duration)) = (self.state.animation.get(), self.duration) else {
            self.state.set_offset((0.0, 0.0));
            self.state.complete_overlay(self.element);
            return;
        };
        ctx.cancel_animation(animation);
        self.state
            .animation_identity_generation
            .set(self.state.identity_generation.get());
        self.state.from.set(current);
        self.state.to.set((0.0, 0.0));
        ctx.forward_property_animation_with(
            animation,
            Ease::EaseOut,
            duration,
            progress_keyframes(),
        );
    }

    fn cancel<Event>(&self, ctx: &mut EventCtx<'_, Event>) {
        if let Some(animation) = self.state.animation.get() {
            ctx.cancel_animation(animation);
        }
    }

    fn abort(&self, ctx: &mut BuildContext<'_>) {
        if let Some(animation) = self.state.animation.get() {
            ctx.motion_manager.cancel_animation(animation);
        }
        self.state.dragging.set(false);
        self.state.set_offset((0.0, 0.0));
        self.state.complete_overlay(self.element);
        ctx.redraw_signal.set(true);
    }
}

fn progress_keyframes() -> [Keyframe; 2] {
    [
        Keyframe {
            time: 0.0,
            value: 0.0.into(),
        },
        Keyframe {
            time: 1.0,
            value: 1.0.into(),
        },
    ]
}

fn drag_offset(
    start_offset: (f32, f32),
    start_pointer: (f32, f32),
    pointer: (f32, f32),
) -> (f32, f32) {
    (
        start_offset.0 + pointer.0 - start_pointer.0,
        start_offset.1 + pointer.1 - start_pointer.1,
    )
}

fn layout_motion_positions(
    old: LayoutPosition,
    new: LayoutPosition,
    ignore_ancestor_movement: bool,
    active_preview: bool,
) -> ((f32, f32), (f32, f32)) {
    if ignore_ancestor_movement && !active_preview {
        (old.parent, new.parent)
    } else {
        (old.global, new.global)
    }
}

fn flip_offset(
    old_position: (f32, f32),
    current_offset: (f32, f32),
    new_position: (f32, f32),
) -> (f32, f32) {
    (
        old_position.0 + current_offset.0 - new_position.0,
        old_position.1 + current_offset.1 - new_position.1,
    )
}

fn lerp_offset(from: (f32, f32), to: (f32, f32), progress: f32) -> (f32, f32) {
    (
        from.0 + (to.0 - from.0) * progress,
        from.1 + (to.1 - from.1) * progress,
    )
}

fn nearly_equal(left: (f32, f32), right: (f32, f32)) -> bool {
    (left.0 - right.0).abs() <= MOTION_EPSILON && (left.1 - right.1).abs() <= MOTION_EPSILON
}

fn should_animate_layout_change(
    animate_idle_layout: bool,
    dragging: bool,
    has_preview: bool,
) -> bool {
    animate_idle_layout || dragging || has_preview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_layout_absence_does_not_hide_a_removed_element() {
        crate::testing::with_build_context(|ctx| {
            let mut root = crate::elements::Rect::build(ctx).unwrap();
            let motion = MotionItem::attach(ctx, root.as_mut(), MotionPolicy::Instant);
            let positions = FxHashMap::default();
            assert!(
                motion
                    .current_layout_position(ctx.tree, &positions)
                    .unwrap()
                    .is_none()
            );
            ctx.tree.remove(root.id()).unwrap();
            assert!(
                motion
                    .current_layout_position(ctx.tree, &positions)
                    .is_err()
            );
        });
    }

    #[test]
    fn source_preview_follows_the_pointer_without_losing_an_existing_offset() {
        assert_eq!(
            drag_offset((4.0, -2.0), (100.0, 80.0), (125.0, 95.0)),
            (29.0, 13.0)
        );
    }

    // Regression: writing only DragPreview::presentation_transform makes the landing animation
    // jump back to the unsnapped internal offset. Constrained motion must update both together.
    #[test]
    fn drag_presentation_adjustment_becomes_the_landing_origin() {
        let state = MotionState::new();
        state.dragging.set(true);
        state.set_offset((24.0, 18.0));

        assert!(state.translate_drag_presentation_by((3.0, -2.0)));
        assert_eq!(state.offset.get(), (27.0, 16.0));
        assert_eq!(state.transform.get_val(), Affine::translate((27.0, 16.0)));

        assert!(!state.translate_drag_presentation_by((f32::NAN, 0.0)));
        assert_eq!(state.offset.get(), (27.0, 16.0));
        state.dragging.set(false);
        assert!(!state.translate_drag_presentation_by((1.0, 1.0)));
        assert_eq!(state.offset.get(), (27.0, 16.0));
    }

    // Regression: a distributed DataGrid column can move its logical source to a new pooled slot
    // before DragPreview::finish runs. Rebasing must keep base + offset unchanged while advancing
    // the tracked layout baseline, otherwise landing starts from the new slot plus the old drag.
    #[test]
    fn external_layout_rebase_preserves_the_pointer_time_visual_position() {
        let state = MotionState::new();
        state.layout_position.set(Some(LayoutPosition {
            global: (275.0, 125.0),
            parent: (0.0, 0.0),
        }));
        state.set_offset((247.0, 107.5));

        state.rebase_layout_by((-210.0, 0.0));

        assert_eq!(state.offset.get(), (37.0, 107.5));
        assert_eq!(state.layout_position.get().unwrap().global, (485.0, 125.0));
        assert_eq!(275.0 + 247.0, 485.0 + state.offset.get().0);
    }

    // Parent scroll moves global coordinates but not a row's position in list content. Only the
    // active preview needs the global delta so it can compensate and stay under the pointer.
    #[test]
    fn recycled_rows_ignore_ancestor_scroll_but_the_source_preview_compensates_it() {
        let old = LayoutPosition {
            global: (80.0, 200.0),
            parent: (0.0, 40.0),
        };
        let new = LayoutPosition {
            global: (80.0, 190.0),
            parent: (0.0, 40.0),
        };

        assert_eq!(
            layout_motion_positions(old, new, true, false),
            ((0.0, 40.0), (0.0, 40.0))
        );
        assert_eq!(
            layout_motion_positions(old, new, true, true),
            ((80.0, 200.0), (80.0, 190.0))
        );
    }

    // A recycled widget must not display the outgoing logical row's unfinished FLIP transform.
    #[test]
    fn recycled_identity_reset_invalidates_old_animation_samples() {
        let state = MotionState::new();
        state.set_offset((0.0, -12.0));
        state.from.set((0.0, -12.0));
        state.to.set((0.0, 0.0));
        state
            .animation_identity_generation
            .set(state.identity_generation.get());

        state.reset_layout_tracking();
        state.sample(0.5);

        assert_eq!(state.offset.get(), (0.0, 0.0));
        assert_eq!(state.layout_position.get(), None);
    }

    // The authoritative collection may rebind the source in the same drop transaction. Its
    // landing preview still owns the old global baseline until it reaches the committed slot.
    #[test]
    fn recycled_identity_reset_does_not_interrupt_an_active_preview() {
        let state = MotionState::new();
        let position = LayoutPosition {
            global: (40.0, 80.0),
            parent: (0.0, 24.0),
        };
        state.layout_position.set(Some(position));
        state.set_offset((0.0, 12.0));
        *state.overlay.borrow_mut() = Some(Rc::new(Cell::new(Some(ElementId::new(7)))));

        state.reset_layout_tracking();

        assert_eq!(state.layout_position.get(), Some(position));
        assert_eq!(state.offset.get(), (0.0, 12.0));
    }

    #[test]
    fn replaced_preview_survives_while_the_previous_owner_retires() {
        let state = MotionState::new();
        let previous = ElementId::new(7);
        let replacement = ElementId::new(8);
        let overlay = Rc::new(Cell::new(Some(replacement)));
        state.preview_active.set(true);
        *state.overlay.borrow_mut() = Some(Rc::clone(&overlay));

        state.complete_overlay(previous);

        assert_eq!(overlay.get(), Some(replacement));
        assert!(state.overlay.borrow().is_none());
        assert!(!state.preview_active.get_val());
    }

    // Regression: DataGrid preview clipping and outline must remain active through the landing
    // animation, then clear with the overlay rather than at pointer release.
    #[test]
    fn preview_activity_ends_only_when_its_owned_overlay_completes() {
        let state = MotionState::new();
        let element = ElementId::new(7);
        state.preview_active.set(true);
        *state.overlay.borrow_mut() = Some(Rc::new(Cell::new(Some(element))));

        state.complete_overlay(element);

        assert!(!state.preview_active.get_val());
    }

    #[test]
    fn flip_preserves_the_current_painted_position() {
        let old = (20.0, 40.0);
        let current_offset = (5.0, -3.0);
        let new = (20.0, 100.0);
        let flipped = flip_offset(old, current_offset, new);

        assert_eq!(flipped, (5.0, -63.0));
        assert_eq!(
            (new.0 + flipped.0, new.1 + flipped.1),
            (old.0 + current_offset.0, old.1 + current_offset.1)
        );
    }

    #[test]
    fn two_dimensional_motion_retargets_from_the_visible_sample() {
        assert_eq!(lerp_offset((30.0, -20.0), (0.0, 0.0), 0.5), (15.0, -10.0));
    }

    #[test]
    fn zero_duration_uses_the_allocation_free_instant_path() {
        assert_eq!(
            ReorderMotion::new(MotionPolicy::Animated(Duration::ZERO))
                .transition
                .duration(),
            None
        );
    }

    // Regression: DragMotion is attached to every pooled row. Treating it like ReorderMotion made
    // ordinary window resize animate all rows and destabilized rendering and screenshot tests.
    #[test]
    fn source_motion_tracks_layout_only_during_drag_or_landing() {
        assert!(!should_animate_layout_change(false, false, false));
        assert!(should_animate_layout_change(false, true, false));
        assert!(should_animate_layout_change(false, false, true));
        assert!(should_animate_layout_change(true, false, false));
    }

    #[test]
    fn conditional_layout_motion_tracks_live_projection_state() {
        let active = StateCell::new(false);
        let policy = LayoutAnimation::While(active.clone());

        assert!(!policy.active());
        active.set(true);
        assert!(policy.active());
        active.set(false);
        assert!(!policy.active());
    }

    // Regression: weak state values alone did not retain widgets, but their stable-ID map entries
    // accumulated forever as dynamic rows were removed from a long-lived motion group.
    #[test]
    fn releasing_the_last_motion_handle_unregisters_its_stable_id() {
        let owner = Rc::new(RefCell::new(ReorderMotionInner::default()));
        let state = Rc::new(MotionState::new());
        let item = ReorderId::new("row-7").unwrap();
        let registration = register_motion_item(&owner, item.clone(), &state);

        assert!(owner.borrow().items.contains_key(&item));
        drop(registration);
        assert!(!owner.borrow().items.contains_key(&item));
    }

    // A delayed landing completion must never clear a newer preview that replaced it.
    #[test]
    fn manual_preview_dismisses_only_the_overlay_it_owns() {
        let overlay = Rc::new(Cell::new(Some(ElementId::new(7))));
        let preview = ManualPreview {
            element: ElementId::new(7),
            overlay: Rc::new(RefCell::new(Some(Rc::clone(&overlay)))),
        };
        assert!(preview.dismiss());
        assert_eq!(overlay.get(), None);

        overlay.set(Some(ElementId::new(9)));
        *preview.overlay.borrow_mut() = Some(Rc::clone(&overlay));
        assert!(!preview.dismiss());
        assert_eq!(overlay.get(), Some(ElementId::new(9)));
    }
}
