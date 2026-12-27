use crate::core::id::ElementId;
use crate::motion::Ease;

use crate::Brush;

use crate::motion::binding::property::NumberTrack;
use crate::motion::binding::property::{BrushKeyframe, BrushTrack, Keyframe};
use crate::motion::binding::{
    BindingTrack,
    track::{Binding, BindingId, BindingRepeat, BindingState},
    trigger::{BindingCommand, BindingCommandState, BrushMotion, NumberMotion, NumberMotionUpdate},
};
use slotmap::SlotMap;
use smallvec::SmallVec;
/// 动画管理器模块
///
/// 统一管理所有动画，提供高性能的动画更新和查询接口
use std::collections::HashMap;
use std::time::{Duration, Instant};
use std::{cell::Cell, rc::Rc};
mod edit;
pub use edit::BindingEdit;

fn restart_binding(animation: &mut Binding, easing: Ease, duration: Duration, delay: Duration) {
    animation.cancel();
    animation.delay = delay;
    animation.duration = duration;
    animation.easing = easing;
    animation.forward();
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MotionSchedule {
    /// At least one animation is past its delay and needs refresh-paced frames.
    pub(crate) continuous: bool,
    /// Earliest delayed animation boundary that must wake an otherwise idle window.
    pub(crate) next_wake: Option<Instant>,
}

/// 动画管理器
///
/// 负责管理所有动画的生命周期，提供统一的更新接口
pub struct MotionManager {
    /// 动画映射表（ID -> Binding）
    animations: SlotMap<BindingId, Binding>,
    /// 按组件ID分组的动画（用于快速查询）
    component_animations: HashMap<ElementId, Vec<BindingId>>,
    active_bindings: usize,
    triggers: HashMap<BindingId, Rc<BindingCommandState>>,
    pending_triggers: Option<Rc<Cell<usize>>>,
    motion_epoch: Instant,
    motion: Option<crate::motion::NativeRuntime>,
}

impl MotionManager {
    /// 创建新的动画管理器
    pub fn new() -> Self {
        Self {
            animations: SlotMap::with_key(),
            component_animations: HashMap::new(),
            active_bindings: 0,
            triggers: HashMap::new(),
            pending_triggers: None,
            motion_epoch: Instant::now(),
            motion: None,
        }
    }

    fn sync_active_transition(&mut self, was_active: bool, is_active: bool) {
        match (was_active, is_active) {
            (false, true) => self.active_bindings += 1,
            (true, false) => {
                self.active_bindings -= 1;
            }
            _ => {}
        }
    }

    fn with_animation<R>(&mut self, id: BindingId, f: impl FnOnce(&mut Binding) -> R) -> Option<R> {
        let (result, was_active, is_active) = {
            let animation = self.animations.get_mut(id)?;
            let was_active = animation.needs_update();
            let result = f(animation);
            let is_active = animation.needs_update();
            (result, was_active, is_active)
        };
        self.sync_active_transition(was_active, is_active);
        Some(result)
    }

    fn remove_animation_by_id(&mut self, id: BindingId) {
        self.remove_trigger(id);
        if let Some(animation) = self.animations.remove(id) {
            self.sync_active_transition(animation.needs_update(), false);
        }
    }

    /// Remove one dynamically owned animation and its owner index entry.
    pub(crate) fn remove_animation_id(&mut self, id: BindingId) -> bool {
        self.remove_trigger(id);
        let Some(animation) = self.animations.remove(id) else {
            return false;
        };
        self.sync_active_transition(animation.needs_update(), false);
        let owner = animation.node_id;
        if let Some(ids) = self.component_animations.get_mut(&owner) {
            ids.retain(|candidate| *candidate != id);
            if ids.is_empty() {
                self.component_animations.remove(&owner);
            }
        }
        true
    }

    pub(crate) fn motion_context(
        &mut self,
        owner: ElementId,
        redraw: Rc<Cell<bool>>,
    ) -> crate::motion::MotionContext<'_> {
        self.motion
            .get_or_insert_with(|| crate::motion::NativeRuntime::new(self.motion_epoch, redraw))
            .context(owner)
    }

    pub fn has_component_animation(&self, node_id: &ElementId) -> bool {
        self.component_animations.contains_key(node_id)
    }

    /// 添加新动画
    ///
    /// # 参数
    /// * `node_id` - 节点ID
    /// * `duration` - 动画持续时间
    ///
    /// # 返回
    /// 动画ID
    pub fn insert_animation(&mut self, animation: Binding) -> BindingId {
        let node_id = animation.node_id;
        if animation.needs_update() {
            self.active_bindings += 1;
        }
        let id = self.animations.insert(animation);
        self.component_animations
            .entry(node_id)
            .or_default()
            .push(id);
        id
    }

    pub fn get(&self, id: BindingId) -> Option<&Binding> {
        self.animations.get(id)
    }
    pub fn get_mut(&mut self, id: BindingId) -> Option<BindingEdit<'_>> {
        let animation = self.animations.get_mut(id)?;
        Some(BindingEdit::new(
            id,
            animation,
            &mut self.active_bindings,
            &mut self.component_animations,
        ))
    }

    /// 开始动画
    pub fn start_animation(&mut self, id: BindingId) -> bool {
        self.with_animation(id, |animation| animation.start())
            .is_some()
    }

    /// 正向播放动画
    pub fn forward_animation(&mut self, id: BindingId) -> bool {
        self.with_animation(id, |animation| animation.forward())
            .is_some()
    }

    pub fn forward_with_property_keyframes(
        &mut self,
        id: BindingId,
        keyframes: Vec<Keyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.forward_with_property_keyframes(keyframes)
        })
        .unwrap_or(false)
    }

    pub fn forward_with_brush_keyframes(
        &mut self,
        id: BindingId,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.forward_with_brush_keyframes(keyframes)
        })
        .unwrap_or(false)
    }

    pub fn forward_animation_with_duration(&mut self, id: BindingId, duration: Duration) -> bool {
        self.with_animation(id, |animation| animation.forward_with_duration(duration))
            .is_some()
    }

    pub fn forward_property_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        keyframes: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.forward_property_with(easing, duration, keyframes)
        })
        .unwrap_or(false)
    }

    pub fn forward_brush_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.forward_brush_with(easing, duration, keyframes)
        })
        .unwrap_or(false)
    }

    pub fn forward_animation_with(
        &mut self,
        id: BindingId,
        brush: BindingTrack<impl IntoIterator<Item = BrushKeyframe>>,
        property: BindingTrack<impl IntoIterator<Item = Keyframe>>,
    ) -> bool {
        if !matching_track_timing(&brush, &property) {
            return false;
        }
        self.with_animation(id, |animation| {
            let Some(brush_animation) = animation.brush_animation.as_mut() else {
                return false;
            };
            let previous_brush = brush_animation.keyframes.clone();
            if brush.duration.is_zero() || !brush_animation.replace_keyframes(brush.keyframes) {
                return false;
            }
            let Some(property_animation) = animation.property_animation.as_mut() else {
                brush_animation.keyframes = previous_brush;
                return false;
            };
            if property.duration.is_zero()
                || !property_animation.replace_keyframes(property.keyframes)
            {
                brush_animation.keyframes = previous_brush;
                return false;
            }
            animation.cancel();
            animation.duration = property.duration;
            animation.easing = property.easing;
            animation.forward();
            true
        })
        .unwrap_or(false)
    }

    pub fn backward_animation_with_duration(&mut self, id: BindingId, duration: Duration) -> bool {
        self.with_animation(id, |animation| animation.backward_with_duration(duration))
            .is_some()
    }

    pub fn backward_with_brush_keyframes(
        &mut self,
        id: BindingId,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.backward_with_brush_keyframes(keyframes)
        })
        .unwrap_or(false)
    }

    pub fn backward_brush_animation_with(
        &mut self,
        id: BindingId,
        easing: Ease,
        duration: Duration,
        brush_keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        self.with_animation(id, |animation| {
            animation.backward_brush_with(easing, duration, brush_keyframes)
        })
        .unwrap_or(false)
    }

    pub fn backward_animation_with(
        &mut self,
        id: BindingId,
        brush: BindingTrack<impl IntoIterator<Item = BrushKeyframe>>,
        property: BindingTrack<impl IntoIterator<Item = Keyframe>>,
    ) -> bool {
        if !matching_track_timing(&brush, &property) {
            return false;
        }
        self.with_animation(id, |animation| {
            let Some(brush_animation) = animation.brush_animation.as_mut() else {
                return false;
            };
            let previous_brush = brush_animation.keyframes.clone();
            if brush.duration.is_zero() || !brush_animation.replace_keyframes(brush.keyframes) {
                return false;
            }
            let Some(property_animation) = animation.property_animation.as_mut() else {
                brush_animation.keyframes = previous_brush;
                return false;
            };
            if property.duration.is_zero()
                || !property_animation.replace_keyframes(property.keyframes)
            {
                brush_animation.keyframes = previous_brush;
                return false;
            }
            animation.cancel();
            animation.duration = property.duration;
            animation.easing = property.easing;
            animation.forward();
            animation.seek(animation.duration);
            animation.backward();
            true
        })
        .unwrap_or(false)
    }

    /// 回滚动画
    pub fn backward_animation(&mut self, id: BindingId) -> bool {
        self.with_animation(id, |animation| animation.backward())
            .is_some()
    }

    /// 暂停动画
    pub fn pause_animation(&mut self, id: BindingId) -> bool {
        self.with_animation(id, |animation| animation.pause())
            .is_some()
    }

    /// 恢复动画
    pub fn resume_animation(&mut self, id: BindingId) -> bool {
        self.with_animation(id, |animation| animation.resume())
            .is_some()
    }

    /// 取消动画
    pub fn cancel_animation(&mut self, id: BindingId) -> bool {
        self.discard_trigger_command(id);
        self.with_animation(id, |animation| animation.cancel())
            .is_some()
    }

    /// 获取组件的所有动画ID
    pub fn get_component_animations(&self, component_id: &ElementId) -> Vec<BindingId> {
        self.component_animations
            .get(component_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Locate every track owned by this node, including native Motion springs. Time excludes
    /// delay, and publication still occurs atomically in the next normal window frame.
    pub fn seek_component_animations(
        &mut self,
        owner: &ElementId,
        time: Duration,
    ) -> anyhow::Result<()> {
        for id in self.get_component_animations(owner) {
            if let Some(mut animation) = self.get_mut(id) {
                animation.seek(time);
            }
        }
        if let Some(motion) = &self.motion {
            motion.seek(*owner, time)?;
        }
        Ok(())
    }

    /// 取消组件的所有动画
    pub fn cancel_component_animations(&mut self, node_id: &ElementId) {
        if let Some(motion) = &self.motion {
            motion.cancel(*node_id);
        }
        if let Some(animation_ids) = self.component_animations.get(node_id).cloned() {
            for id in animation_ids {
                self.cancel_animation(id);
            }
        }
    }

    /// 删除组件的所有动画
    pub fn remove_component_animations(&mut self, node_id: &ElementId) {
        if let Some(motion) = &mut self.motion {
            motion.remove(*node_id);
        }
        if let Some(animation_ids) = self.component_animations.remove(node_id) {
            for id in animation_ids {
                self.remove_animation_by_id(id);
            }
        }
    }

    pub(crate) fn flush_motion_sources(&mut self) -> anyhow::Result<bool> {
        self.motion
            .as_mut()
            .map_or(Ok(false), crate::motion::NativeRuntime::flush_sources)
    }
    /// 检查是否有正在运行的动画
    pub fn has_running_animations(&self) -> bool {
        self.active_bindings > 0
            || self.pending_trigger_count() > 0
            || self
                .motion
                .as_ref()
                .is_some_and(|motion| motion.has_running())
    }

    /// Separate delayed work from animations that are actively changing pixels.
    ///
    /// A delayed animation remains logically running (and therefore non-idle for automation), but
    /// it does not need refresh-paced redraws before its delay expires. The native event loop can
    /// sleep until `next_wake` instead.
    pub(crate) fn schedule(&self, now: Instant) -> MotionSchedule {
        if self.pending_trigger_count() > 0 {
            return MotionSchedule {
                continuous: true,
                next_wake: None,
            };
        }
        if self.active_bindings == 0 && self.motion.is_none() {
            return MotionSchedule::default();
        }
        let mut schedule = self
            .motion
            .as_ref()
            .map_or_else(MotionSchedule::default, |motion| motion.schedule(now));
        for animation in self
            .animations
            .values()
            .filter(|animation| animation.needs_update())
        {
            if animation.has_pending_sample() {
                schedule.continuous = true;
                continue;
            }
            let remaining = animation.delay_remaining(now);
            if remaining.is_zero() {
                schedule.continuous = true;
                continue;
            }
            let Some(wake) = now.checked_add(remaining) else {
                // An unrepresentable deadline is effectively beyond the lifetime of the process.
                // Keep the animation logically pending without overflowing `Instant`.
                continue;
            };
            schedule.next_wake = Some(schedule.next_wake.map_or(wake, |current| current.min(wake)));
        }
        if schedule.continuous {
            // Refresh pacing will revisit the manager before any later delayed boundary.
            schedule.next_wake = None;
        }
        schedule
    }

    /// Publish running or explicitly sought bindings; rejected samples retain their work.
    pub fn update_animations(&mut self) -> crate::errors::Result<()> {
        self.apply_trigger_commands();
        let now = Instant::now();
        let mut errors = crate::errors::TeardownErrors::default();
        for animation in self
            .animations
            .values_mut()
            .filter(|animation| animation.needs_update())
        {
            errors.record(animation.update_at(now).map(|_| ()));
            if !animation.needs_update() {
                self.active_bindings -= 1;
            }
        }
        if let Some(motion) = &mut self.motion {
            errors.record(motion.update(now));
        }
        errors.finish()
    }

    /// 暂停所有动画
    pub fn pause_all(&mut self) {
        // Typed triggers enqueue their commands. Consume the earlier snapshot before a
        // synchronous global control, so a start queued before this call is paused too.
        self.apply_trigger_commands();
        if let Some(motion) = &self.motion {
            motion.runtime.pause_all().expect("live motion tracks");
        }
        let running_ids: SmallVec<[BindingId; 32]> = self
            .animations
            .iter()
            .filter_map(|(id, animation)| animation.is_running().then_some(id))
            .collect();
        for id in running_ids {
            self.with_animation(id, |animation| animation.pause());
        }
    }

    /// 恢复所有动画
    pub fn resume_all(&mut self) {
        self.apply_trigger_commands();
        if let Some(motion) = &self.motion {
            motion.runtime.resume_all().expect("live motion tracks");
        }
        let paused_ids: SmallVec<[BindingId; 32]> = self
            .animations
            .iter()
            .filter_map(|(id, animation)| (animation.state() == BindingState::Paused).then_some(id))
            .collect();
        for id in paused_ids {
            self.with_animation(id, |animation| animation.resume());
        }
    }

    /// 取消所有动画
    pub fn cancel_all(&mut self) {
        if let Some(motion) = &self.motion {
            motion.runtime.cancel_all().expect("live motion tracks");
        }
        let ids: SmallVec<[BindingId; 32]> = self.animations.keys().collect();
        for id in ids {
            self.cancel_animation(id);
        }
    }

    /// 清空所有动画
    pub fn clear(&mut self) {
        self.clear_triggers();
        // The manager owns both kinds of animation work. Dropping the window runtime
        // retires its scopes, tracks and source subscriptions in the same operation.
        // Keep the window epoch so retained MotionValues can attach to the next runtime.
        self.motion = None;
        self.animations.clear();
        self.component_animations.clear();
        self.active_bindings = 0;
    }

    fn trigger_state(&mut self, id: BindingId) -> Rc<BindingCommandState> {
        let pending = self
            .pending_triggers
            .get_or_insert_with(|| Rc::new(Cell::new(0)));
        let state = Rc::new(BindingCommandState::new(Rc::clone(pending)));
        self.triggers.insert(id, Rc::clone(&state));
        state
    }

    fn apply_trigger_commands(&mut self) {
        let Some(pending) = self.pending_triggers.as_ref() else {
            return;
        };
        if pending.get() == 0 {
            return;
        }
        let commands: SmallVec<[(BindingId, BindingCommand); 8]> = self
            .triggers
            .iter()
            .filter_map(|(&id, state)| {
                state
                    .command
                    .borrow_mut()
                    .take()
                    .map(|command| (id, command))
            })
            .collect();
        pending.set(pending.get().saturating_sub(commands.len()));
        for (id, command) in commands {
            match command {
                BindingCommand::AnimateProperty {
                    easing,
                    duration,
                    delay,
                    keyframes,
                } => {
                    self.with_animation(id, |animation| {
                        let Some(property) = animation.property_animation.as_mut() else {
                            return;
                        };
                        if !property.replace_keyframes(keyframes) {
                            return;
                        }
                        // A trigger is a retarget operation, not a direction change. Reset the
                        // reusable timeline so interruption and replay both receive the full
                        // requested duration from the caller-supplied current-value keyframe.
                        restart_binding(animation, easing, duration, delay);
                    });
                }
                BindingCommand::AnimateBrush {
                    easing,
                    duration,
                    delay,
                    keyframes,
                } => {
                    self.with_animation(id, |animation| {
                        let Some(brush) = animation.brush_animation.as_mut() else {
                            return;
                        };
                        if !brush.replace_keyframes(keyframes) {
                            return;
                        }
                        restart_binding(animation, easing, duration, delay);
                    });
                }
                BindingCommand::RetargetNumber(resolve) => match resolve() {
                    NumberMotionUpdate::Keep => {}
                    NumberMotionUpdate::Cancel => {
                        self.with_animation(id, Binding::cancel);
                    }
                    NumberMotionUpdate::Restart {
                        easing,
                        duration,
                        delay,
                    } => {
                        if !duration.is_zero() {
                            self.with_animation(id, |animation| {
                                restart_binding(animation, easing, duration, delay);
                            });
                        }
                    }
                },
                BindingCommand::Cancel => {
                    self.with_animation(id, Binding::cancel);
                }
            }
        }
    }

    fn remove_trigger(&mut self, id: BindingId) {
        let Some(state) = self.triggers.remove(&id) else {
            return;
        };
        state.alive.set(false);
        self.discard_trigger_state_command(&state);
        if self.triggers.is_empty() {
            self.pending_triggers = None;
        }
    }

    fn discard_trigger_command(&mut self, id: BindingId) {
        if let Some(state) = self.triggers.get(&id).cloned() {
            self.discard_trigger_state_command(&state);
        }
    }

    fn discard_trigger_state_command(&self, state: &BindingCommandState) {
        if state.command.borrow_mut().take().is_some() {
            let pending = self
                .pending_triggers
                .as_ref()
                .expect("a registered trigger has a pending counter");
            pending.set(pending.get().saturating_sub(1));
        }
    }

    fn clear_triggers(&mut self) {
        for state in self.triggers.values() {
            state.alive.set(false);
            state.command.borrow_mut().take();
        }
        self.triggers.clear();
        self.pending_triggers = None;
    }

    fn pending_trigger_count(&self) -> usize {
        self.pending_triggers
            .as_ref()
            .map_or(0, |pending| pending.get())
    }

    /// 获取动画数量
    pub fn len(&self) -> usize {
        self.animations.len()
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.animations.is_empty()
    }

    /// 创建动画构建器
    pub fn binding<'a>(&'a mut self, id: ElementId, duration: Duration) -> BindingBuilder<'a> {
        BindingBuilder::new(self, id, duration)
    }
}

fn matching_track_timing<A, B>(brush: &BindingTrack<A>, property: &BindingTrack<B>) -> bool {
    !brush.duration.is_zero()
        && brush.duration == property.duration
        && brush.easing == property.easing
}

impl Default for MotionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// 动画构建器
///
/// 提供流畅的API来创建和配置动画
pub struct BindingBuilder<'a> {
    motion_manager: &'a mut MotionManager,
    animation: Binding,
}

impl<'a> BindingBuilder<'a> {
    /// 创建新的动画构建器
    fn new(motion_manager: &'a mut MotionManager, id: ElementId, duration: Duration) -> Self {
        Self {
            motion_manager,
            animation: Binding::new(id, duration),
        }
    }

    /// 设置延迟
    pub fn delay(mut self, delay: Duration) -> Self {
        self.animation.delay = delay;
        self
    }

    /// 设置缓动函数
    pub fn easing(mut self, easing: Ease) -> Self {
        self.animation.easing = easing;
        self
    }

    /// 设置重复模式
    pub fn repeat(mut self, mode: BindingRepeat, count: Option<u32>) -> Self {
        self.animation.repeat_mode = mode;
        self.animation.repeat_count = count;
        self
    }

    /// 添加属性动画
    pub fn property(
        mut self,
        keyframes: impl IntoIterator<Item = Keyframe>,
        call_back: impl Fn(f32) + 'static,
    ) -> Self {
        let property = NumberTrack::new(keyframes, Box::new(call_back));
        self.animation.property_animation = Some(property);
        self
    }

    /// Adds a brush animation track.
    pub fn brush(
        mut self,
        keyframes: &[BrushKeyframe],
        call_back: impl Fn(Brush) + 'static,
    ) -> Self {
        let brush_animation = BrushTrack::new(keyframes.iter().cloned(), Box::new(call_back));
        self.animation.brush_animation = Some(brush_animation);
        self
    }

    /// 设置完成回调
    pub fn on_complete<F>(mut self, callback: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.animation.on_complete = Some(Box::new(move || {
            callback();
        }));
        self
    }

    /// 构建动画
    pub fn build(self) -> BindingId {
        let animation = self.animation;
        self.motion_manager.insert_animation(animation)
    }

    /// Builds exactly one reusable property track and a callback-safe trigger for retargeting it.
    pub fn build_with_trigger(self) -> (BindingId, NumberMotion) {
        assert!(
            self.animation.property_animation.is_some() && self.animation.brush_animation.is_none(),
            "property trigger requires exactly one property track"
        );
        let animation = self.animation;
        let velocity_frame = animation.number_velocity.clone();
        let id = self.motion_manager.insert_animation(animation);
        let trigger = NumberMotion {
            state: self.motion_manager.trigger_state(id),
            velocity_frame,
        };
        (id, trigger)
    }

    /// Builds a numeric trigger with an opt-in velocity receipt for interruptions.
    pub fn build_with_velocity_trigger(mut self) -> (BindingId, NumberMotion) {
        self.animation.number_velocity = Some(Default::default());
        self.build_with_trigger()
    }

    /// Builds exactly one reusable brush track and a callback-safe trigger for retargeting it.
    pub fn build_with_brush_trigger(self) -> (BindingId, BrushMotion) {
        assert!(
            self.animation.brush_animation.is_some() && self.animation.property_animation.is_none(),
            "brush trigger requires exactly one brush track"
        );
        let animation = self.animation;
        let id = self.motion_manager.insert_animation(animation);
        let trigger = BrushMotion {
            state: self.motion_manager.trigger_state(id),
        };
        (id, trigger)
    }
}

impl Drop for MotionManager {
    fn drop(&mut self) {
        self.clear_triggers();
    }
}

#[cfg(test)]
mod tests;
