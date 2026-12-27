use gfx_ui::motion::Ease;
use std::{cell::Cell, rc::Rc, time::Duration};

use gfx_ui::{
    MotionPolicy,
    build::BuildContext,
    motion::binding::{BindingId, property::Keyframe},
    scene::event_ctx::EventCtx,
    var::StateCell,
};

/// Wheel messages do not include an end phase on every platform. Treat a short input gap as the
/// end of one gesture before applying the configured hide delay.
const WHEEL_IDLE_DELAY: Duration = Duration::from_millis(120);

#[derive(Clone)]
struct ActivityState {
    owner_visible: Rc<Cell<bool>>,
    pointer_hovered: Rc<Cell<bool>>,
    scrollbar_hovered: Rc<Cell<bool>>,
    drag_active: Rc<Cell<bool>>,
    wheel_active: Rc<Cell<bool>>,
}

impl ActivityState {
    fn new() -> Self {
        Self {
            owner_visible: Rc::new(Cell::new(false)),
            pointer_hovered: Rc::new(Cell::new(false)),
            scrollbar_hovered: Rc::new(Cell::new(false)),
            drag_active: Rc::new(Cell::new(false)),
            wheel_active: Rc::new(Cell::new(false)),
        }
    }

    fn expansion_requested(&self) -> bool {
        self.scrollbar_hovered.get() || self.drag_active.get()
    }

    #[cfg(test)]
    fn visibility_requested(&self, persistent: bool) -> bool {
        self.owner_visible.get()
            && (persistent
                || self.pointer_hovered.get()
                || self.drag_active.get()
                || self.wheel_active.get())
    }

    fn activate(&self) {
        self.owner_visible.set(true);
        self.reset_interaction();
    }

    fn deactivate(&self) {
        self.owner_visible.set(false);
        self.reset_interaction();
    }

    fn reset_interaction(&self) {
        self.pointer_hovered.set(false);
        self.scrollbar_hovered.set(false);
        self.drag_active.set(false);
        self.wheel_active.set(false);
    }

    fn enter_owner(&self) {
        self.pointer_hovered.set(true);
        self.wheel_active.set(false);
    }

    fn enter_scrollbar(&self) {
        self.enter_owner();
        self.scrollbar_hovered.set(true);
    }

    fn leave_owner(&self) {
        self.pointer_hovered.set(false);
        self.scrollbar_hovered.set(false);
    }

    fn leave_scrollbar(&self) {
        self.scrollbar_hovered.set(false);
    }

    fn begin_drag(&self) {
        self.drag_active.set(true);
        self.wheel_active.set(false);
    }

    fn end_drag(&self, inside_owner: bool, over_scrollbar: bool) {
        self.drag_active.set(false);
        self.pointer_hovered.set(inside_owner);
        self.scrollbar_hovered.set(over_scrollbar);
    }

    fn begin_wheel(&self) {
        self.wheel_active.set(true);
    }
}

#[derive(Clone)]
pub(crate) struct ScrollBarMotion {
    visibility_progress: StateCell<f32>,
    expansion_progress: StateCell<f32>,
    activity: ActivityState,
    reveal_running: Rc<Cell<bool>>,
    persistent_visibility: bool,
    expands: bool,
    show_animation: Option<BindingId>,
    hide_animation: Option<BindingId>,
    wheel_hide_animation: Option<BindingId>,
    thickness_animation: Option<BindingId>,
    fade_duration: Option<Duration>,
    thickness_duration: Option<Duration>,
}

impl ScrollBarMotion {
    pub(crate) fn new(
        ctx: &mut BuildContext,
        owner: gfx_ui::ids::ElementId,
        visibility_progress: &StateCell<f32>,
        visibility: super::ScrollBarVisibility,
        expansion_progress: &StateCell<f32>,
        thickness_transition: MotionPolicy,
        expands: bool,
    ) -> Self {
        let (persistent_visibility, fade_duration, show_delay, hide_delay) = match visibility {
            super::ScrollBarVisibility::Always => (true, None, None, None),
            super::ScrollBarVisibility::OnHover {
                transition,
                show_delay,
                hide_delay,
            } => (false, transition.duration(), show_delay, hide_delay),
        };
        let show_delay = nonzero_delay(show_delay);
        let hide_delay = nonzero_delay(hide_delay);
        let activity = ActivityState::new();
        let reveal_running = Rc::new(Cell::new(false));
        let show_animation = (!persistent_visibility)
            .then(|| {
                transition_timing(fade_duration, show_delay).map(|(duration, delay)| {
                    tracked_progress_animation(
                        ctx,
                        owner,
                        visibility_progress,
                        duration,
                        delay,
                        reveal_running.clone(),
                    )
                })
            })
            .flatten();
        let hide_animation = (!persistent_visibility)
            .then(|| {
                transition_animation(ctx, owner, visibility_progress, fade_duration, hide_delay)
            })
            .flatten();
        let wheel_hide_animation = (!persistent_visibility).then(|| {
            wheel_hide_animation(
                ctx,
                owner,
                visibility_progress,
                fade_duration,
                wheel_hide_delay(show_delay, hide_delay, fade_duration),
                activity.clone(),
            )
        });
        let thickness_duration = thickness_transition.duration();
        let thickness_animation = (expands && thickness_duration.is_some()).then(|| {
            progress_animation(
                ctx,
                owner,
                expansion_progress,
                thickness_duration.unwrap_or(Duration::from_nanos(1)),
                Duration::ZERO,
            )
        });
        Self {
            visibility_progress: visibility_progress.clone(),
            expansion_progress: expansion_progress.clone(),
            activity,
            reveal_running,
            persistent_visibility,
            expands,
            show_animation,
            hide_animation,
            wheel_hide_animation,
            thickness_animation,
            fade_duration,
            thickness_duration,
        }
    }

    fn reveal<Event>(&self, ctx: &mut EventCtx<Event>) {
        if !self.activity.owner_visible.get() {
            return;
        }
        if let Some(animation) = self.hide_animation {
            ctx.cancel_animation(animation);
        }
        if self.persistent_visibility {
            self.visibility_progress.set_if_changed(1.0);
            return;
        }
        let current = self.visibility_progress.get_val();
        let Some(animation) = self.show_animation else {
            self.visibility_progress.set_if_changed(1.0);
            return;
        };
        if current >= 1.0 || self.reveal_running.get() {
            return;
        }
        ctx.cancel_animation(animation);
        self.reveal_running.set(true);
        ctx.forward_property_animation_with(
            animation,
            Ease::EaseOut,
            transition_run_duration(self.fade_duration, 1.0 - current),
            progress_keyframes(current, 1.0),
        );
    }

    fn hide<Event>(&self, ctx: &mut EventCtx<Event>) {
        if !self.activity.owner_visible.get() {
            return;
        }
        if let Some(animation) = self.show_animation {
            ctx.cancel_animation(animation);
            self.reveal_running.set(false);
        }
        if self.persistent_visibility {
            return;
        }
        let current = self.visibility_progress.get_val();
        let Some(animation) = self.hide_animation else {
            self.visibility_progress.set_if_changed(0.0);
            return;
        };
        if current <= 0.0 {
            return;
        }
        ctx.cancel_animation(animation);
        ctx.forward_property_animation_with(
            animation,
            Ease::EaseOut,
            transition_run_duration(self.fade_duration, current),
            progress_keyframes(current, 0.0),
        );
    }

    pub(crate) fn owner_pointer_enter<Event>(&self, ctx: &mut EventCtx<Event>) {
        self.activity.enter_owner();
        if let Some(animation) = self.wheel_hide_animation {
            ctx.cancel_animation(animation);
        }
        self.reveal(ctx);
    }

    pub(crate) fn scrollbar_pointer_enter<Event>(&self, ctx: &mut EventCtx<Event>) {
        self.activity.enter_scrollbar();
        if let Some(animation) = self.wheel_hide_animation {
            ctx.cancel_animation(animation);
        }
        self.reveal(ctx);
        self.set_expanded(ctx, self.activity.expansion_requested());
    }

    pub(crate) fn owner_pointer_leave<Event>(&self, ctx: &mut EventCtx<Event>) {
        self.activity.leave_owner();
        if !self.activity.drag_active.get() {
            self.set_expanded(ctx, self.activity.expansion_requested());
            if !self.activity.wheel_active.get() {
                self.hide(ctx);
            }
        }
    }

    pub(crate) fn owner_pointer_leave_if_outside<Event>(
        &self,
        ctx: &mut EventCtx<Event>,
        hover_areas: &[gfx_ui::ids::ElementId],
        x: f32,
        y: f32,
    ) {
        if !pointer_inside_any(ctx, hover_areas, x, y) {
            self.owner_pointer_leave(ctx);
        }
    }

    pub(crate) fn scrollbar_pointer_leave_if_outside<Event>(
        &self,
        ctx: &mut EventCtx<Event>,
        scrollbar: gfx_ui::ids::ElementId,
        hover_areas: &[gfx_ui::ids::ElementId],
        x: f32,
        y: f32,
    ) {
        if !pointer_inside_any(ctx, &[scrollbar], x, y) && !self.activity.drag_active.get() {
            self.activity.leave_scrollbar();
            self.set_expanded(ctx, self.activity.expansion_requested());
        }
        self.owner_pointer_leave_if_outside(ctx, hover_areas, x, y);
    }

    pub(crate) fn drag_start<Event>(&self, ctx: &mut EventCtx<Event>) {
        if !self.activity.owner_visible.get() {
            return;
        }
        self.activity.begin_drag();
        if let Some(animation) = self.wheel_hide_animation {
            ctx.cancel_animation(animation);
        }
        if let Some(animation) = self.show_animation {
            ctx.cancel_animation(animation);
            self.reveal_running.set(false);
        }
        if let Some(animation) = self.hide_animation {
            ctx.cancel_animation(animation);
        }
        self.visibility_progress.set_if_changed(1.0);
        self.set_expanded(ctx, self.activity.expansion_requested());
    }

    pub(crate) fn drag_end_if_outside<Event>(
        &self,
        ctx: &mut EventCtx<Event>,
        scrollbar: gfx_ui::ids::ElementId,
        hover_areas: &[gfx_ui::ids::ElementId],
        x: f32,
        y: f32,
    ) {
        let still_inside = pointer_inside_any(ctx, hover_areas, x, y);
        let still_over_scrollbar = pointer_inside_any(ctx, &[scrollbar], x, y);
        self.activity.end_drag(still_inside, still_over_scrollbar);
        self.set_expanded(ctx, self.activity.expansion_requested());
        if !still_inside && !self.activity.wheel_active.get() {
            self.hide(ctx);
        }
    }

    pub(crate) fn wheel_activity<Event>(&self, ctx: &mut EventCtx<Event>) {
        if !self.activity.owner_visible.get() {
            return;
        }
        if let Some(animation) = self.wheel_hide_animation {
            ctx.cancel_animation(animation);
            self.activity.begin_wheel();
        }
        self.reveal(ctx);
        if let Some(animation) = self.wheel_hide_animation {
            ctx.forward_animation(animation);
        }
    }

    pub(crate) fn activate(&self) {
        self.activity.activate();
        self.reveal_running.set(false);
        self.visibility_progress
            .set_if_changed(if self.persistent_visibility { 1.0 } else { 0.0 });
        self.expansion_progress.set_if_changed(0.0);
    }

    pub(crate) fn deactivate<Event>(&self, ctx: &mut EventCtx<Event>) {
        self.activity.deactivate();
        if let Some(animation) = self.show_animation {
            ctx.cancel_animation(animation);
        }
        if let Some(animation) = self.hide_animation {
            ctx.cancel_animation(animation);
        }
        if let Some(animation) = self.wheel_hide_animation {
            ctx.cancel_animation(animation);
        }
        if let Some(animation) = self.thickness_animation {
            ctx.cancel_animation(animation);
        }
        self.reveal_running.set(false);
        self.visibility_progress.set_if_changed(0.0);
        self.expansion_progress.set_if_changed(0.0);
    }

    fn set_expanded<Event>(&self, ctx: &mut EventCtx<Event>, expanded: bool) {
        if !self.activity.owner_visible.get() || !self.expands {
            return;
        }
        let target = if expanded { 1.0 } else { 0.0 };
        let current = self.expansion_progress.get_val().clamp(0.0, 1.0);
        retarget_thickness(
            current,
            target,
            self.thickness_animation,
            self.thickness_duration,
            |command| match command {
                ThicknessRetarget::Cancel(animation) => {
                    ctx.cancel_animation(animation);
                }
                ThicknessRetarget::Set(value) => {
                    self.expansion_progress.set_if_changed(value);
                }
                ThicknessRetarget::Animate {
                    animation,
                    duration,
                    start,
                    end,
                } => {
                    ctx.forward_property_animation_with(
                        animation,
                        Ease::EaseOut,
                        duration,
                        progress_keyframes(start, end),
                    );
                }
            },
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ThicknessRetarget<Binding> {
    Cancel(Binding),
    Set(f32),
    Animate {
        animation: Binding,
        duration: Duration,
        start: f32,
        end: f32,
    },
}

fn retarget_thickness<Binding: Copy>(
    current: f32,
    target: f32,
    animation: Option<Binding>,
    duration: Option<Duration>,
    mut emit: impl FnMut(ThicknessRetarget<Binding>),
) {
    if let Some(animation) = animation {
        // Cancel before the endpoint fast path: the opposite animation may be queued but not have
        // sampled its first frame yet, so `current` can still equal the new target.
        emit(ThicknessRetarget::Cancel(animation));
    }
    if current == target {
        return;
    }
    match animation {
        Some(animation) => emit(ThicknessRetarget::Animate {
            animation,
            duration: transition_run_duration(duration, (target - current).abs()),
            start: current,
            end: target,
        }),
        None => emit(ThicknessRetarget::Set(target)),
    }
}

fn point_inside(point: (f32, f32), origin: (f32, f32), size: (f32, f32)) -> bool {
    point.0 >= origin.0
        && point.0 < origin.0 + size.0
        && point.1 >= origin.1
        && point.1 < origin.1 + size.1
}

fn pointer_inside_any<Event>(
    ctx: &mut EventCtx<Event>,
    hover_areas: &[gfx_ui::ids::ElementId],
    x: f32,
    y: f32,
) -> bool {
    hover_areas.iter().copied().any(|hover_area| {
        ctx.global_pos(hover_area).is_some_and(|(left, top)| {
            ctx.size(hover_area)
                .is_ok_and(|size| point_inside((x, y), (left, top), size))
        })
    })
}

fn wheel_hide_delay(
    show_delay: Option<Duration>,
    hide_delay: Option<Duration>,
    fade_duration: Option<Duration>,
) -> Duration {
    let after_idle = WHEEL_IDLE_DELAY.saturating_add(hide_delay.unwrap_or_default());
    let reveal_end = show_delay
        .unwrap_or_default()
        .saturating_add(fade_duration.unwrap_or_default());
    after_idle.max(reveal_end)
}

fn nonzero_delay(delay: Option<Duration>) -> Option<Duration> {
    delay.filter(|delay| !delay.is_zero())
}

fn transition_animation(
    ctx: &mut BuildContext,
    id: gfx_ui::ids::ElementId,
    progress: &StateCell<f32>,
    fade_duration: Option<Duration>,
    delay: Option<Duration>,
) -> Option<BindingId> {
    transition_timing(fade_duration, delay)
        .map(|(duration, delay)| progress_animation(ctx, id, progress, duration, delay))
}

fn transition_timing(
    fade_duration: Option<Duration>,
    delay: Option<Duration>,
) -> Option<(Duration, Duration)> {
    (fade_duration.is_some() || delay.is_some()).then(|| {
        // A one-nanosecond duration is the animation-manager equivalent of a delayed assignment.
        (
            fade_duration.unwrap_or(Duration::from_nanos(1)),
            delay.unwrap_or_default(),
        )
    })
}

fn progress_animation(
    ctx: &mut BuildContext,
    id: gfx_ui::ids::ElementId,
    progress: &StateCell<f32>,
    duration: Duration,
    delay: Duration,
) -> BindingId {
    let progress = progress.clone();
    ctx.motion_manager
        .binding(id, duration)
        .delay(delay)
        .easing(Ease::EaseOut)
        .property(progress_keyframes(0.0, 1.0), move |value| {
            progress.set_if_changed(value)
        })
        .build()
}

fn tracked_progress_animation(
    ctx: &mut BuildContext,
    id: gfx_ui::ids::ElementId,
    progress: &StateCell<f32>,
    duration: Duration,
    delay: Duration,
    running: Rc<Cell<bool>>,
) -> BindingId {
    let progress = progress.clone();
    ctx.motion_manager
        .binding(id, duration)
        .delay(delay)
        .easing(Ease::EaseOut)
        .property(progress_keyframes(0.0, 1.0), move |value| {
            progress.set_if_changed(value)
        })
        .on_complete(move || running.set(false))
        .build()
}

fn wheel_hide_animation(
    ctx: &mut BuildContext,
    id: gfx_ui::ids::ElementId,
    progress: &StateCell<f32>,
    fade_duration: Option<Duration>,
    delay: Duration,
    activity: ActivityState,
) -> BindingId {
    let progress = progress.clone();
    let completed_activity = activity.clone();
    ctx.motion_manager
        .binding(id, fade_duration.unwrap_or(Duration::from_nanos(1)))
        .delay(delay)
        .easing(Ease::EaseOut)
        .property(progress_keyframes(1.0, 0.0), move |value| {
            if activity.owner_visible.get()
                && !activity.pointer_hovered.get()
                && !activity.drag_active.get()
            {
                progress.set_if_changed(value);
            }
        })
        .on_complete(move || completed_activity.wheel_active.set(false))
        .build()
}

fn progress_keyframes(start: f32, end: f32) -> [Keyframe; 2] {
    [
        Keyframe {
            time: 0.0,
            value: start.into(),
        },
        Keyframe {
            time: 1.0,
            value: end.into(),
        },
    ]
}

fn transition_run_duration(fade_duration: Option<Duration>, distance: f32) -> Duration {
    fade_duration
        .map(|duration| {
            duration
                .mul_f32(distance.clamp(0.0, 1.0))
                .max(Duration::from_nanos(1))
        })
        .unwrap_or(Duration::from_nanos(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_instant_transition_uses_a_timer_without_a_visible_fade() {
        let delay = Duration::from_millis(250);
        assert_eq!(transition_timing(None, None), None);
        assert_eq!(
            transition_timing(None, Some(delay)),
            Some((Duration::from_nanos(1), delay))
        );
        assert_eq!(nonzero_delay(Some(Duration::ZERO)), None);
        assert_eq!(transition_run_duration(None, 1.0), Duration::from_nanos(1));
    }

    #[test]
    fn wheel_hide_waits_for_gesture_idle_and_configured_transition_boundaries() {
        assert_eq!(
            wheel_hide_delay(
                Some(Duration::from_millis(250)),
                Some(Duration::from_millis(500)),
                Some(Duration::from_millis(120)),
            ),
            Duration::from_millis(620)
        );
        assert_eq!(
            wheel_hide_delay(
                Some(Duration::from_millis(250)),
                None,
                Some(Duration::from_millis(120)),
            ),
            Duration::from_millis(370)
        );
        assert_eq!(wheel_hide_delay(None, None, None), WHEEL_IDLE_DELAY);
    }

    #[test]
    fn scroll_area_hover_ownership_includes_content_and_excludes_outside_pixels() {
        let viewport_origin = (0.0, 0.0);
        let viewport_size = (300.0, 400.0);
        assert!(point_inside((180.0, 120.0), viewport_origin, viewport_size));
        assert!(point_inside((296.0, 120.0), viewport_origin, viewport_size));
        assert!(!point_inside(
            (301.0, 120.0),
            viewport_origin,
            viewport_size
        ));
    }

    #[test]
    fn hover_drag_and_wheel_sequence_resolves_distinct_visibility_and_thickness_targets() {
        let activity = ActivityState::new();
        activity.activate();
        assert!(!activity.visibility_requested(false));

        activity.enter_owner();
        assert!(activity.visibility_requested(false));
        assert!(!activity.expansion_requested());

        activity.begin_wheel();
        assert!(activity.visibility_requested(false));
        assert!(!activity.expansion_requested());

        activity.enter_scrollbar();
        assert!(activity.expansion_requested());
        activity.leave_scrollbar();
        assert!(!activity.expansion_requested());

        activity.begin_drag();
        assert!(activity.expansion_requested());
        activity.end_drag(true, false);
        assert!(!activity.expansion_requested());
        assert!(activity.visibility_requested(false));

        activity.leave_owner();
        assert!(!activity.visibility_requested(false));
        assert!(activity.visibility_requested(true));

        activity.deactivate();
        assert!(!activity.visibility_requested(true));
    }

    #[test]
    fn endpoint_retarget_cancels_a_queued_opposite_thickness_animation() {
        let mut commands = Vec::new();

        // The contract request arrived before the queued expand animation sampled its first frame,
        // so the progress is still at the contract endpoint. Cancellation must still be emitted.
        retarget_thickness(
            0.0,
            0.0,
            Some(7_u8),
            Some(Duration::from_millis(120)),
            |command| commands.push(command),
        );

        assert_eq!(commands, vec![ThicknessRetarget::Cancel(7)]);
    }
}
