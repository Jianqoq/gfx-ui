use std::{cell::Cell, rc::Rc};

use crate::{
    core::event::{BubbleFlags, NO_BUBBLE},
    input::CursorIcon,
    interaction::flags::Interaction,
    semantics::SemanticsHandle,
    utils::flags::{common::CommonFlag, flag::Flag},
    var::{StateCell, Subscription, VarCellArg},
};
use peniko::kurbo::{Affine, Point, Rect};

/// Shared layout, dirty, and interaction state for built-in widgets.
///
/// Access through [`crate::build::Widget::get_base`] rather than constructing directly.
pub struct ElementBase {
    pub(super) geometry: Option<Rc<super::geometry_reader::GeometrySource>>,
    /// taffy layout + offset
    pub(crate) global_x: f32,
    /// taffy layout + offset
    pub(crate) global_y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) hit_geometry_visible: bool,
    paint_visibility: Option<Box<crate::var::VariableCell<crate::layout::PaintVisibility>>>,
    pub(crate) paint_hidden: bool,
    /// parent position, global
    parent_pos: (f32, f32),
    /// Affine inherited from an explicit transformed scene subtree.
    ancestor_transform: Affine,
    ancestor_collapsed: bool,
    // Only opt-in Motion roots allocate a presentation scope; ordinary widgets keep None.
    motion_scope: Option<Box<MotionScope>>,
    subtree_opacity: Option<Box<super::subtree_opacity::SubtreeOpacity>>,
    pub(crate) content_size: (f32, f32),
    /// Element-local transform applied after its taffy layout translation.
    pub(crate) transform: StateCell<Affine>,
    transform_subscription: Option<Subscription>,
    pub(super) pixel_snap: super::pixel_snap::PixelSnapPolicy,
    pub(super) pixel_snap_scope: super::pixel_snap::PixelSnapPolicy,
    /// Framework-owned transient motion composed before the application transform.
    ///
    /// Drag previews and FLIP motion use a separate channel so attaching interaction motion never
    /// replaces an application's reactive translate/scale/rotation binding.
    interaction_transform: StateCell<Affine>,
    interaction_transform_subscription: Option<Subscription>,

    dirty: Rc<Cell<Flag>>,
    redraw_signal: Rc<Cell<bool>>,
    common_dirty: Rc<Cell<Flag>>,
    interaction_flags: Rc<Cell<Interaction>>,
    bubble_flags: Rc<Cell<BubbleFlags>>,
    cursor: Option<CursorIcon>,
    paint_layer: i32,
    scoped_foreground: bool,
    positioned_paint: bool,
    clips_children: bool,
    pub(crate) child_positioning_clips:
        Option<Rc<crate::scene::positioning_clip::PositioningClips>>,
    pub(crate) positioning_clips: Option<Rc<crate::scene::positioning_clip::PositioningClips>>,
    semantics: Option<SemanticsHandle>,
}

/// Complete presentation of an opt-in native root, also used by externally declared children.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct MotionScope {
    pub transform: Affine,
    pub unprojected: Option<Affine>,
    pub collapsed: bool,
    pub scale: Option<[f64; 2]>,
}

/// Lightweight access to an element's interaction availability.
///
/// Components retain this handle in their own reactive bindings instead of placing reactive
/// policy in every [`ElementBase`].
#[derive(Clone)]
pub struct InteractionHandle {
    interaction_flags: Rc<Cell<Interaction>>,
    redraw_signal: Rc<Cell<bool>>,
    common_dirty: Rc<Cell<Flag>>,
}

impl InteractionHandle {
    /// Change pointer targeting without disabling keyboard focus, Tab or native activation.
    pub fn set_pointer_events(&self, value: crate::interaction::PointerEvents) {
        let previous = self.interaction_flags.get();
        let mut next = previous;
        next.set_pointer_events(value);
        if next != previous {
            self.interaction_flags.set(next);
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }
    /// Declare an independent global surface, such as notifications, as a modal branch.
    /// Live descendants remain pointer-, programmatic-focus- and accessibility-accessible
    /// while background UI stays isolated. This grants no focus/activation capabilities,
    /// does not move focus, and does not replace the active modal's Tab or Escape ownership.
    /// Hidden, disabled, detached and retired ancestors still suppress the branch.
    pub fn set_modal_branch(&self, enabled: bool) {
        let previous = self.interaction_flags.get();
        let mut next = previous;
        next.set(Interaction::MODAL_BRANCH, enabled);
        if next != previous {
            self.interaction_flags.set(next);
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }

    pub fn pointer_events(&self) -> crate::interaction::PointerEvents {
        self.interaction_flags.get().pointer_events()
    }
    /// Enable pointer-move and hover targeting without changing other element capabilities.
    pub fn set_pointer_tracking(&self, enabled: bool) {
        self.set_capability(Interaction::MOUSE_MOVE | Interaction::HOVERABLE, enabled);
    }

    /// Keep hover entry and exit for a disabled element that has hover handlers.
    ///
    /// The surface still respects pointer-events inheritance. Activation, raw pointer movement,
    /// keyboard focus and accessibility remain subject to native enabled state.
    pub fn set_hover_when_disabled(&self, enabled: bool) {
        let mut flags = self.interaction_flags.get();
        if flags.contains(Interaction::HOVER_WHEN_DISABLED) != enabled {
            flags.set(Interaction::HOVER_WHEN_DISABLED, enabled);
            self.interaction_flags.set(flags);
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }

    /// Enable keyboard traversal and pointer focus for an element that owns its input policy.
    /// Register focus handlers once, then change this policy independently of their lifetime.
    pub fn set_focus_target(&self, enabled: bool) {
        self.set_capability(Interaction::FOCUSABLE | Interaction::PRESSABLE, enabled);
    }

    /// Enable semantic activation without changing focus, hover, raw input handlers or availability.
    /// Components may retain one activation callback while changing whether it is a valid action.
    pub fn set_activation_target(&self, enabled: bool) {
        self.set_capability(Interaction::ACTIVATABLE, enabled);
    }

    /// Primary presses on custom content can focus this control. Matching press and release
    /// within the control route the click from their lowest common ancestor.
    /// Child handlers can stop propagation. Independent focus, activation and drag owners
    /// retain their input.
    pub fn set_descendant_click_activation(&self, enabled: bool) {
        self.set_capability(Interaction::DESCENDANT_CLICK_ACTIVATION, enabled);
    }

    /// Include this element in Tab/Shift+Tab traversal independently of pointer/programmatic focus.
    /// Composite controls use this for roving tab stops without disabling their other members.
    pub fn set_tab_stop(&self, enabled: bool) {
        self.set_capability(Interaction::SKIP_TAB, !enabled);
    }

    /// Effective sequential traversal policy; availability and focus capability remain independent.
    pub fn is_tab_stop(&self) -> bool {
        self.interaction_flags.get().allows_tab_stop()
    }

    /// Keep programmatic focus independent of pointer and sequential focus entry.
    /// A restrictive policy can temporarily suppress an authored tab stop without replacing it.
    pub fn set_focus_policy(&self, policy: crate::interaction::FocusPolicy) {
        let previous = self.interaction_flags.get();
        let mut next = previous;
        next.set_focus_policy(policy);
        if next != previous {
            self.interaction_flags.set(next);
            self.redraw_signal.set(true);
        }
    }

    /// Let a primary press on a disabled, input-blocking surface clear the previous focus.
    /// The surface stays disabled and never transfers the press to its children or ancestors.
    pub fn set_blur_on_disabled_pointer_press(&self, enabled: bool) {
        self.set_capability(Interaction::BLUR_ON_DISABLED_POINTER_PRESS, enabled);
    }

    pub fn focus_policy(&self) -> crate::interaction::FocusPolicy {
        self.interaction_flags.get().focus_policy()
    }

    /// Mark a custom focused surface as text input for shortcut routing and native semantics.
    /// This preserves its focus/availability policy and does not install editing handlers.
    pub fn set_text_input(&self, enabled: bool) {
        self.set_capability(Interaction::EDITABLE, enabled);
    }

    fn set_capability(&self, capability: Interaction, enabled: bool) {
        let previous = self.interaction_flags.get();
        let mut next = previous;
        next.set(capability, enabled);
        if next != previous {
            self.interaction_flags.set(next);
            self.redraw_signal.set(true);
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        if set_interaction_enabled(&self.interaction_flags, enabled) {
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }

    /// Set the control's semantic keyboard activation keys without bypassing normal key routing.
    pub fn set_activation_keys(&self, keys: crate::interaction::ActivationKeys) {
        let previous = self.interaction_flags.get();
        let mut next = previous;
        next.set_activation_keys(keys);
        if next != previous {
            self.interaction_flags.set(next);
            self.redraw_signal.set(true);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.interaction_flags.get().is_enabled()
    }

    /// Activate on each Space down, including repeats. Release remains the default.
    /// The control still needs a semantic activation handler and Space enabled.
    pub fn set_space_activation_on_press(&self, on_press: bool) {
        self.set_capability(Interaction::SPACE_ACTIVATION_ON_PRESS, on_press);
    }

    /// Allow a repeated Space down to start a release-activated press if no press is pending.
    /// Focus, availability, and the normal key filter still apply.
    pub fn set_space_capture_repeats(&self, repeats: bool) {
        self.set_capability(Interaction::SPACE_CAPTURE_REPEATS, repeats);
    }

    /// Route Space release to the currently focused control even without a captured press.
    /// This mirrors custom browser button roots. Press activation takes precedence.
    pub fn set_space_activation_on_focused_release(&self, enabled: bool) {
        self.set_capability(Interaction::SPACE_ACTIVATION_ON_FOCUSED_RELEASE, enabled);
    }

    /// Allow repeating Enter down events to use the ordinary keyboard activation route.
    /// The control still needs a semantic activation handler and Enter enabled.
    pub fn set_enter_activation_repeats(&self, repeats: bool) {
        self.set_capability(Interaction::ENTER_ACTIVATION_REPEATS, repeats);
    }

    /// Temporarily give this focused element first refusal over every keyboard event.
    ///
    /// Shortcut recorders use this only while actively recording. Clear it on completion or blur
    /// so ordinary Escape dismissal, Tab traversal, Command routing, and activation resume.
    pub fn set_key_capture(&self, capturing: bool) {
        let mut interaction = self.interaction_flags.get();
        let previous = interaction.contains(Interaction::KEY_CAPTURE);
        if previous == capturing {
            return;
        }
        interaction.set(Interaction::KEY_CAPTURE, capturing);
        self.interaction_flags.set(interaction);
        self.redraw_signal.set(true);
    }

    pub fn is_key_capture(&self) -> bool {
        self.interaction_flags
            .get()
            .contains(Interaction::KEY_CAPTURE)
    }

    /// Let this focused control implement its own plain Tab/Shift+Tab navigation.
    ///
    /// Unlike [`Self::set_key_capture`], this does not bypass Escape dismissal, Commands, or
    /// ordinary keyboard activation. Composite editors use it to navigate inside their logical
    /// model before returning focus to the window traversal order.
    pub fn set_tab_capture(&self, capturing: bool) {
        let mut interaction = self.interaction_flags.get();
        if interaction.contains(Interaction::TAB_CAPTURE) == capturing {
            return;
        }
        interaction.set(Interaction::TAB_CAPTURE, capturing);
        self.interaction_flags.set(interaction);
        self.redraw_signal.set(true);
    }

    pub fn is_tab_capture(&self) -> bool {
        self.interaction_flags
            .get()
            .contains(Interaction::TAB_CAPTURE)
    }
}

impl Clone for ElementBase {
    fn clone(&self) -> Self {
        Self {
            // Paint/property copies do not own or publish the source widget geometry.
            geometry: None,
            global_x: self.global_x,
            global_y: self.global_y,
            width: self.width,
            height: self.height,
            hit_geometry_visible: self.hit_geometry_visible,
            paint_visibility: self.paint_visibility.clone(),
            paint_hidden: self.paint_hidden,
            parent_pos: self.parent_pos,
            ancestor_transform: self.ancestor_transform,
            ancestor_collapsed: self.ancestor_collapsed,
            motion_scope: self.motion_scope.clone(),
            subtree_opacity: None,
            content_size: self.content_size,
            transform: self.transform.clone(),
            transform_subscription: None,
            pixel_snap: self.pixel_snap.clone(),
            pixel_snap_scope: self.pixel_snap_scope.clone(),
            interaction_transform: self.interaction_transform.clone(),
            interaction_transform_subscription: None,
            dirty: self.dirty.clone(),
            redraw_signal: self.redraw_signal.clone(),
            common_dirty: self.common_dirty.clone(),
            interaction_flags: self.interaction_flags.clone(),
            bubble_flags: self.bubble_flags.clone(),
            cursor: self.cursor,
            paint_layer: self.paint_layer,
            scoped_foreground: self.scoped_foreground,
            positioned_paint: self.positioned_paint,
            clips_children: self.clips_children,
            child_positioning_clips: None,
            positioning_clips: None,
            semantics: self.semantics.clone(),
        }
    }
}

impl Default for ElementBase {
    fn default() -> Self {
        ElementBase::new()
    }
}

impl ElementBase {
    pub fn new() -> Self {
        ElementBase {
            geometry: None,
            global_x: 0.0,
            global_y: 0.0,
            width: 0.0,
            height: 0.0,
            hit_geometry_visible: false,
            paint_visibility: None,
            paint_hidden: false,
            parent_pos: (0.0, 0.0),
            ancestor_transform: Affine::IDENTITY,
            ancestor_collapsed: false,
            motion_scope: None,
            subtree_opacity: None,
            content_size: (0.0, 0.0),
            transform: StateCell::new(Affine::IDENTITY),
            transform_subscription: None,
            pixel_snap: super::pixel_snap::PixelSnapPolicy::Static(false),
            pixel_snap_scope: super::pixel_snap::PixelSnapPolicy::Static(true),
            interaction_transform: StateCell::new(Affine::IDENTITY),
            interaction_transform_subscription: None,
            dirty: Rc::new(Cell::new(Flag::from(0))),
            redraw_signal: Rc::new(Cell::new(false)),
            common_dirty: Rc::new(Cell::new(CommonFlag::UNINITIALIZED)),
            bubble_flags: Rc::new(Cell::new(NO_BUBBLE)),
            interaction_flags: Rc::new(Cell::new(Interaction::NONE)),
            cursor: None,
            paint_layer: 0,
            scoped_foreground: false,
            positioned_paint: false,
            clips_children: false,
            child_positioning_clips: None,
            positioning_clips: None,
            semantics: None,
        }
    }
    /// Resolved paint visibility from the last scene commit. Layout visibility is separate.
    pub fn is_paint_visible(&self) -> bool {
        !self.paint_hidden
    }

    pub(crate) fn authored_paint_visibility(&self) -> crate::layout::PaintVisibility {
        self.paint_visibility.as_deref().map_or(
            crate::layout::PaintVisibility::Inherit,
            crate::var::VariableCell::get,
        )
    }

    pub(crate) fn set_paint_visibility<'a>(
        &mut self,
        id: crate::ids::ElementId,
        visibility: VarCellArg<'a, crate::layout::PaintVisibility>,
    ) {
        use crate::layout::PaintVisibility;
        if matches!(visibility, VarCellArg::Value(PaintVisibility::Inherit)) {
            if self.paint_visibility.take().is_some() {
                self.request_redraw();
            }
            return;
        }
        let flags = self.common_dirty.clone();
        let redraw = self.redraw_signal.clone();
        let value = self
            .paint_visibility
            .get_or_insert_with(|| Box::new(PaintVisibility::Inherit.into()));
        crate::utils::state::handle_cell_arg_if_changed(
            id,
            value,
            flags,
            redraw,
            CommonFlag::POINTER_DIRTY,
            visibility,
        );
    }

    pub(crate) fn bind_subtree_opacity(
        &mut self,
        source: Option<&StateCell<f32>>,
    ) -> crate::errors::Result<()> {
        super::subtree_opacity::SubtreeOpacity::bind(
            &mut self.subtree_opacity,
            source,
            &self.redraw_signal,
        )
    }

    pub(crate) fn has_bound_subtree_opacity(&self) -> bool {
        self.subtree_opacity.is_some()
    }

    pub(crate) fn needs_subtree_opacity_group(&self) -> bool {
        self.subtree_opacity
            .as_deref()
            .is_some_and(super::subtree_opacity::SubtreeOpacity::needs_group)
    }

    pub(crate) fn begin_subtree_opacity(
        &mut self,
        ctx: &mut crate::core::RenderCtx<'_>,
    ) -> crate::errors::Result<()> {
        if let Some(scope) = &mut self.subtree_opacity {
            scope.begin(ctx)?;
        }
        Ok(())
    }

    pub(crate) fn end_subtree_opacity(
        &mut self,
        ctx: &mut crate::core::RenderCtx<'_>,
    ) -> crate::errors::Result<()> {
        if let Some(scope) = &mut self.subtree_opacity {
            scope.end(ctx)?;
        }
        Ok(())
    }

    pub(crate) fn projection_scale(&self) -> [f64; 2] {
        self.motion_scope
            .as_deref()
            .and_then(|scope| scope.scale)
            .unwrap_or([1.0, 1.0])
    }
    pub(crate) fn motion_scope(&self) -> Option<MotionScope> {
        self.motion_scope.as_deref().copied()
    }
    pub(crate) fn set_motion_scope(&mut self, scope: Option<MotionScope>) {
        match scope {
            Some(scope) => match &mut self.motion_scope {
                Some(current) => **current = scope,
                None => self.motion_scope = Some(Box::new(scope)),
            },
            None => self.motion_scope = None,
        }
    }
    /// Peer paint/hit priority. Layout, semantic and keyboard order are independent.
    pub fn paint_layer(&self) -> i32 {
        self.paint_layer
    }
    #[doc(hidden)]
    pub fn scoped_foreground(&self) -> bool {
        self.scoped_foreground
    }
    pub(crate) fn set_scoped_foreground(&mut self, foreground: bool) {
        if self.scoped_foreground != foreground {
            self.scoped_foreground = foreground;
            self.request_redraw();
        }
    }
    pub(crate) fn set_paint_layer(&mut self, layer: i32) {
        if self.paint_layer != layer {
            self.paint_layer = layer;
            super::paint_order::changed();
            // A higher peer changes stationary pointer ownership as well as painter order.
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }
    pub(crate) fn paint_order(&self) -> (i32, bool) {
        (
            self.paint_layer,
            self.paint_layer == 0 && self.positioned_paint,
        )
    }

    pub(crate) fn set_positioned_paint(&mut self, enabled: bool) {
        if self.positioned_paint != enabled {
            self.positioned_paint = enabled;
            super::paint_order::changed();
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }

    /// Whether this surface declares clipping for its ordinary native descendants.
    pub fn clips_children(&self) -> bool {
        self.clips_children
    }
    pub(crate) fn set_clips_children(&mut self, enabled: bool) -> bool {
        if self.clips_children == enabled {
            return false;
        }
        self.clips_children = enabled;
        if let Some(source) = &self.geometry {
            source.invalidate();
        }
        self.request_redraw();
        true
    }
    pub(crate) fn add_interaction(&mut self, flag: Interaction) {
        self.interaction_flags
            .set(self.interaction_flags.get() | flag);
    }
    pub(crate) fn remove_interaction(&mut self, flag: Interaction) {
        self.interaction_flags
            .set(Interaction(self.interaction_flags.get().0 & !flag.0));
    }
    pub(crate) fn get_interaction(&self) -> Rc<Cell<Interaction>> {
        self.interaction_flags.clone()
    }
    pub(crate) fn exposes_semantics(&self) -> bool {
        self.semantics.is_some() || self.interaction_flags.get().exposes_semantics()
    }
    pub(crate) fn keeps_hover_when_disabled(&self) -> bool {
        self.interaction_flags.get().keeps_hover_when_disabled()
    }

    /// Native input availability, independent of authored pointer/cursor geometry policy.
    pub fn is_enabled(&self) -> bool {
        self.interaction_flags.get().is_enabled()
    }
    pub(crate) fn pointer_events(&self) -> crate::interaction::PointerEvents {
        self.interaction_flags.get().pointer_events()
    }
    pub(crate) fn set_enabled(&self, enabled: bool) {
        if set_interaction_enabled(&self.interaction_flags, enabled) {
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }
    pub fn interaction_handle(&self) -> InteractionHandle {
        InteractionHandle {
            interaction_flags: self.interaction_flags.clone(),
            redraw_signal: self.redraw_signal.clone(),
            common_dirty: self.common_dirty.clone(),
        }
    }
    pub fn semantics_handle(&mut self) -> SemanticsHandle {
        self.semantics
            .get_or_insert_with(|| SemanticsHandle::with_redraw_signal(self.redraw_signal.clone()))
            .clone()
    }
    pub(crate) fn get_semantics(&self) -> Option<SemanticsHandle> {
        self.semantics.clone()
    }
    pub fn contains_bubble_flags(&self, flag: BubbleFlags) -> bool {
        self.bubble_flags.get() & flag != 0
    }
    pub fn set_bubble_flags(&mut self, bubble_flags: BubbleFlags) {
        self.bubble_flags.set(bubble_flags);
    }
    pub fn get_bubble_flags(&self) -> Rc<Cell<BubbleFlags>> {
        self.bubble_flags.clone()
    }
    pub fn is_dirty(&self, flag: Flag) -> bool {
        self.dirty.get().contains(flag)
    }
    pub fn is_common_dirty(&self, flag: CommonFlag) -> bool {
        self.common_dirty.get().contains(flag)
    }
    pub fn add_common_dirty(&mut self, flag: CommonFlag) {
        let mut tmp = self.common_dirty.get();
        tmp.add(flag);
        self.common_dirty.set(tmp);
    }
    pub fn remove_common_dirty(&mut self, flag: CommonFlag) {
        let mut tmp = self.common_dirty.get();
        tmp.remove(flag);
        self.common_dirty.set(tmp);
    }
    pub fn add_dirty(&mut self, flag: Flag) {
        let mut dirty = self.dirty.get();
        dirty.add(flag);
        self.dirty.set(dirty);
    }
    pub fn remove_dirty(&mut self, flag: Flag) {
        let mut dirty = self.dirty.get();
        dirty.remove(flag);
        self.dirty.set(dirty);
    }
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }
    pub fn get_size(&self) -> (f32, f32) {
        (self.width, self.height)
    }
    pub fn get_global_pos(&self) -> (f32, f32) {
        let origin = self.world_transform() * Point::ORIGIN;
        (origin.x as f32, origin.y as f32)
    }
    /// Visual origin inherited by descendants during layout/scene traversal.
    ///
    /// Application transforms participate in parent geometry. Framework interaction motion is
    /// bound to every concrete descendant separately, so propagating it here would apply the same
    /// drag offset once per hierarchy depth.
    pub fn get_child_origin(&self) -> (f32, f32) {
        let origin = (Affine::translate((self.global_x as f64, self.global_y as f64))
            * self.local_transform())
            * Point::ORIGIN;
        (origin.x as f32, origin.y as f32)
    }
    pub(crate) fn motion_subscription<T: Copy + 'static>(
        &self,
        id: crate::ids::ElementId,
        signal: &StateCell<T>,
    ) -> Subscription {
        signal.subscribe(
            id,
            self.common_dirty.clone(),
            self.redraw_signal.clone(),
            CommonFlag::POSITION_DIRTY,
        )
    }
    pub fn local_transform(&self) -> Affine {
        self.transform.get_val()
    }
    /// Additional layout-space affine for an explicitly transformed child view.
    ///
    /// Child origins already contain the local translation. Apply only the linear part about
    /// that origin so translation is inherited once, while normal containers remain unscaled.
    pub fn child_view_transform(&self) -> Affine {
        let [a, b, c, d, _, _] = self.local_transform().as_coeffs();
        let (x, y) = self.get_child_origin();
        let origin = (f64::from(x), f64::from(y));
        Affine::translate(origin)
            * Affine::new([a, b, c, d, 0.0, 0.0])
            * Affine::translate((-origin.0, -origin.1))
    }
    pub(super) fn inherited_transform(&self) -> Affine {
        self.interaction_transform.get_val() * self.ancestor_transform
    }
    pub fn world_transform(&self) -> Affine {
        self.inherited_transform()
            * Affine::translate((self.global_x as f64, self.global_y as f64))
            * self.local_transform()
    }

    pub(crate) fn set_ancestor_presentation(&mut self, transform: Affine, collapsed: bool) -> bool {
        if self.ancestor_transform == transform && self.ancestor_collapsed == collapsed {
            return false;
        }
        self.ancestor_transform = transform;
        self.ancestor_collapsed = collapsed;
        true
    }
    fn presentation_is_collapsed(&self) -> bool {
        self.ancestor_collapsed
            || crate::utils::transform::is_collapsed(self.ancestor_transform)
            || crate::utils::transform::is_collapsed(self.local_transform())
            || crate::utils::transform::is_collapsed(self.interaction_transform.get_val())
    }
    /// Whether this surface has two-dimensional presentation. A finite collapsed affine keeps
    /// its real layout/semantic owner and emits no pixels or pointer target. Invalid geometry
    /// still reports an error; no epsilon or replacement matrix is used.
    pub fn has_presentation_area(&self, id: crate::ids::ElementId) -> crate::errors::Result<bool> {
        if !self.presentation_is_collapsed() {
            return Ok(true);
        }
        let transform = self.world_transform();
        let bounds = self.world_bounds();
        if transform.as_coeffs().iter().all(|value| value.is_finite())
            && [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
                .iter()
                .all(|value| value.is_finite())
        {
            Ok(false)
        } else {
            Err(crate::errors::AppError::InvalidTransform { id })
        }
    }
    /// A subtree inherits only the explicit ancestor-view presentation. Ordinary local
    /// transforms affect this surface alone, so collapsing a container must not cull its
    /// overflow-visible children or independently placed portals.
    pub fn has_subtree_presentation_area(
        &self,
        id: crate::ids::ElementId,
    ) -> crate::errors::Result<bool> {
        if self.ancestor_collapsed || crate::utils::transform::is_collapsed(self.ancestor_transform)
        {
            self.has_presentation_area(id)
        } else {
            Ok(true)
        }
    }
    pub(crate) fn hit_inverse(
        &self,
        id: crate::ids::ElementId,
    ) -> crate::errors::Result<Option<Affine>> {
        if !self.has_presentation_area(id)? {
            return Ok(None);
        }
        crate::utils::transform::try_inverse(self.world_transform())
            .map(Some)
            .ok_or(crate::errors::AppError::InvalidTransform { id })
    }
    pub fn validated_world_transform(
        &self,
        id: crate::ids::ElementId,
    ) -> crate::errors::Result<Affine> {
        let transform = self.world_transform();
        if self.inverse_world_transform().is_some() {
            Ok(transform)
        } else {
            Err(crate::errors::AppError::InvalidTransform { id })
        }
    }
    pub fn world_bounds(&self) -> Rect {
        self.world_transform().transform_rect_bbox(Rect::new(
            0.0,
            0.0,
            self.width as f64,
            self.height as f64,
        ))
    }
    pub fn inverse_world_transform(&self) -> Option<Affine> {
        if self.presentation_is_collapsed() {
            return None;
        }
        crate::utils::transform::try_inverse(self.world_transform())
    }
    pub(crate) fn set_transform<'a>(
        &mut self,
        id: crate::ids::ElementId,
        dirty_flag: CommonFlag,
        transform: impl Into<VarCellArg<'a, Affine>>,
    ) {
        // Geometry and primitive paint have separate bitsets with overlapping bit numbers.
        // Affine input also updates the boundary independently of late pointer metadata.
        let previous = self.transform.get_val();
        let transform_dirty = dirty_flag | CommonFlag::POINTER_TRANSFORM_DIRTY;
        self.transform_subscription = None;
        match transform.into() {
            VarCellArg::Value(value) => self.transform = StateCell::new(value),
            VarCellArg::State(state) => {
                self.transform = state.clone();
                self.transform_subscription = Some(state.subscribe(
                    id,
                    self.common_dirty.clone(),
                    self.redraw_signal.clone(),
                    transform_dirty,
                ));
            }
        }
        self.add_common_dirty(if self.transform.get_val() != previous {
            transform_dirty
        } else {
            dirty_flag
        });
        self.redraw_signal.set(true);
    }
    pub(crate) fn set_interaction_transform(
        &mut self,
        id: crate::ids::ElementId,
        dirty_flag: CommonFlag,
        transform: &StateCell<Affine>,
    ) {
        let transform_dirty = dirty_flag | CommonFlag::POINTER_TRANSFORM_DIRTY;
        let changed = self.interaction_transform.get_val() != transform.get_val();
        self.interaction_transform = transform.clone();
        self.interaction_transform_subscription = Some(transform.subscribe(
            id,
            self.common_dirty.clone(),
            self.redraw_signal.clone(),
            transform_dirty,
        ));
        self.add_common_dirty(if changed { transform_dirty } else { dirty_flag });
        self.redraw_signal.set(true);
    }
    pub fn set_content_size(&mut self, content_size: (f32, f32)) {
        self.content_size = content_size;
    }
    pub fn get_content_size(&self) -> (f32, f32) {
        self.content_size
    }
    pub fn set_parent_pos(&mut self, parent_pos: (f32, f32)) {
        self.parent_pos = parent_pos;
    }
    pub fn get_parent_pos(&self) -> (f32, f32) {
        self.parent_pos
    }
    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        if self.cursor != Some(icon) {
            self.cursor = Some(icon);
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }
    /// Resume ancestor/default cursor resolution instead of forcing the system arrow.
    pub fn clear_cursor_icon(&mut self) {
        if self.cursor.take().is_some() {
            invalidate_pointer(&self.common_dirty, &self.redraw_signal);
        }
    }
    pub fn get_cursor(&self) -> Option<CursorIcon> {
        self.cursor
    }
    pub fn get_dirty(&self) -> Rc<Cell<Flag>> {
        self.dirty.clone()
    }
    pub fn get_common_dirty(&self) -> Rc<Cell<CommonFlag>> {
        self.common_dirty.clone()
    }
    pub(crate) fn set_redraw_signal(&mut self, redraw_signal: Rc<Cell<bool>>) {
        self.redraw_signal = redraw_signal;
        if let Some(semantics) = &self.semantics {
            semantics.set_redraw_signal(self.redraw_signal.clone());
        }
    }
    pub fn get_redraw_signal(&self) -> Rc<Cell<bool>> {
        self.redraw_signal.clone()
    }
    pub fn request_redraw(&self) {
        self.redraw_signal.set(true);
    }
}

// Input metadata changes must reconcile a stationary pointer after the committed frame.
// This shared bit never invalidates Taffy style or a retained paint cache.
fn invalidate_pointer(dirty: &Cell<Flag>, redraw: &Cell<bool>) {
    dirty.set(dirty.get() | CommonFlag::POINTER_DIRTY);
    redraw.set(true);
}

fn set_interaction_enabled(interaction_flags: &Cell<Interaction>, enabled: bool) -> bool {
    let mut interaction = interaction_flags.get();
    if interaction.is_enabled() == enabled {
        return false;
    }
    interaction.set_enabled(enabled);
    interaction_flags.set(interaction);
    true
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod external_input_tests {
    use super::*;
    use crate::{build::Widget, elements::Rect, testing::with_build_context};

    #[test]
    fn disabled_visual_hover_requires_native_geometry_and_respects_pointer_inheritance() {
        use crate::{
            hit_test::result::BoxHitTestResult, interaction::PointerEvents, layout::StyleExt,
            prelude::*, testing::settled_semantic_snapshot,
        };

        with_build_context(|ctx| {
            let mut root = Rect::build(ctx).unwrap();
            root.width(px(80.)).height(px(40.));
            root.on_hovered(ctx, |_| Ok(()));
            root.set_enabled(false);
            settled_semantic_snapshot(root.as_mut(), ctx, (120., 90.)).unwrap();
            let handle = root.interaction_handle();
            let pos = (20., 15.);
            let hit = |include_disabled, ancestor_policy| {
                let mut result = BoxHitTestResult::new();
                if include_disabled {
                    result.include_disabled_pointer_geometry();
                }
                result.with_pointer_events(ancestor_policy, |result| {
                    root.hit_test(result, pos, None).unwrap();
                });
                (
                    result.input_blocked(),
                    result.entries().first().map(|entry| entry.target),
                )
            };
            assert_eq!(hit(true, PointerEvents::Inherit), (false, None));
            handle.set_hover_when_disabled(true);
            assert_eq!(hit(false, PointerEvents::Inherit), (false, None));
            assert_eq!(hit(true, PointerEvents::Inherit), (true, Some(root.id())));
            assert_eq!(hit(true, PointerEvents::None), (false, None));
            assert!(!handle.is_enabled());
            handle.set_hover_when_disabled(false);
            assert_eq!(hit(true, PointerEvents::Inherit), (false, None));
        });
    }

    #[test]
    fn custom_text_input_capability_preserves_focus_and_disabled_policy() {
        with_build_context(|ctx| {
            let root = Rect::build(ctx).unwrap();
            let handle = root.interaction_handle();
            handle.set_focus_target(true);
            handle.set_text_input(true);
            handle.set_enabled(false);
            let flags = handle.interaction_flags.get();
            assert!(
                flags.contains(
                    Interaction::EDITABLE | Interaction::FOCUSABLE | Interaction::DISABLED
                )
            );
            handle.set_text_input(false);
            let flags = handle.interaction_flags.get();
            assert!(!flags.contains(Interaction::EDITABLE));
            assert!(flags.contains(Interaction::FOCUSABLE | Interaction::DISABLED));
        });
    }
}
