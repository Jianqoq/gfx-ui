//! Native reactive-track adapter. All time control is owned by gfx_motion::Playback.
use crate::{
    ids::ElementId,
    motion::binding::property::{BrushKeyframe, BrushTrack, Keyframe, NumberTrack, NumberVelocity},
};
use gfx_motion::{Ease, Keyframes, Playback, PlaybackOptions, PlaybackState, Repeat};
use slotmap::new_key_type;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

new_key_type! {pub struct BindingId;}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingState {
    Pending,
    Running,
    Paused,
    Completed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingRepeat {
    None,
    Repeat,
    Reverse,
}

pub struct Binding {
    pub node_id: ElementId,
    pub duration: Duration,
    pub delay: Duration,
    pub repeat_mode: BindingRepeat,
    /// Native count is the total number of iterations, rather than additional repeats.
    pub repeat_count: Option<u32>,
    pub easing: Ease,
    pub property_animation: Option<NumberTrack>,
    pub brush_animation: Option<BrushTrack>,
    pub on_complete: Option<Box<dyn Fn()>>,
    epoch: Instant,
    playback: Option<Playback>,
    configured: Option<(Duration, Duration, BindingRepeat, Option<u32>)>,
    pending_sample: bool,
    pub(crate) number_velocity: Option<Rc<Cell<Option<NumberVelocity>>>>,
}
impl Binding {
    pub fn new(node_id: ElementId, duration: Duration) -> Self {
        Self {
            node_id,
            duration,
            delay: Duration::ZERO,
            repeat_mode: BindingRepeat::None,
            repeat_count: None,
            easing: Ease::EaseInOut,
            property_animation: None,
            brush_animation: None,
            on_complete: None,
            epoch: Instant::now(),
            playback: None,
            configured: None,
            pending_sample: false,
            number_velocity: None,
        }
    }
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
    pub fn with_easing(mut self, easing: Ease) -> Self {
        self.easing = easing;
        self
    }
    pub fn with_repeat(mut self, mode: BindingRepeat, count: Option<u32>) -> Self {
        self.repeat_mode = mode;
        self.repeat_count = count;
        self
    }
    pub fn with_property(mut self, property: NumberTrack) -> Self {
        self.property_animation = Some(property);
        self
    }
    pub fn with_brush(mut self, brush: BrushTrack) -> Self {
        self.brush_animation = Some(brush);
        self
    }
    pub fn on_complete(mut self, callback: impl Fn() + Send + Sync + 'static) -> Self {
        self.on_complete = Some(Box::new(callback));
        self
    }
    fn ms(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.epoch).as_secs_f64() * 1000.0
    }
    fn configure(&mut self, now: Instant) {
        let config = (
            self.duration,
            self.delay,
            self.repeat_mode,
            self.repeat_count,
        );
        if self.configured == Some(config) {
            return;
        }
        let options = PlaybackOptions {
            delay: self.delay.as_secs_f64() * 1000.0,
            repeat: if self.repeat_mode == BindingRepeat::None {
                Some(0)
            } else {
                self.repeat_count.map(|count| count.saturating_sub(1))
            },
            repeat_type: if self.repeat_mode == BindingRepeat::Reverse {
                Repeat::Reverse
            } else {
                Repeat::Loop
            },
            ..Default::default()
        };
        let generator = Keyframes::new([0.0, 1.0], self.duration.as_secs_f64() * 1000.0)
            .expect("native Duration is finite")
            .easing(Ease::Linear)
            .expect("linear easing");
        let mut playback =
            Playback::new(generator, options).expect("valid native animation timing");
        if let Some(previous) = &self.playback {
            let time = self.ms(now);
            playback
                .seek(previous.time(time), time)
                .expect("native monotonic clock");
            playback
                .set_speed(previous.speed(), time)
                .expect("finite native playback speed");
            match previous.state() {
                PlaybackState::Running => {
                    playback.play(time).expect("native clock");
                }
                PlaybackState::Paused => {
                    playback.play(time).expect("native clock");
                    playback.pause(time).expect("native clock");
                }
                _ => {}
            }
        }
        self.playback = Some(playback);
        self.configured = Some(config);
    }
    pub fn start(&mut self) {
        if self.state() != BindingState::Pending {
            return;
        }
        let now = Instant::now();
        self.configure(now);
        let time = self.ms(now);
        self.playback
            .as_mut()
            .unwrap()
            .play(time)
            .expect("native clock");
    }
    pub fn pause(&mut self) {
        if self.is_running() {
            self.clear_number_velocity();
            let time = self.ms(Instant::now());
            self.playback
                .as_mut()
                .unwrap()
                .pause(time)
                .expect("native clock");
        }
    }
    pub fn resume(&mut self) {
        if self.state() == BindingState::Paused {
            let time = self.ms(Instant::now());
            self.playback
                .as_mut()
                .unwrap()
                .play(time)
                .expect("native clock");
        }
    }
    pub fn cancel(&mut self) {
        self.clear_number_velocity();
        self.playback = None;
        self.configured = None;
        self.pending_sample = false;
    }
    pub fn start_over(&mut self) {
        self.cancel();
    }
    pub fn forward(&mut self) {
        if self.is_completed() && self.playback.as_ref().is_some_and(|p| p.speed() > 0.0) {
            return;
        }
        if self.is_completed() {
            self.cancel();
        }
        if self.is_rolling_back() {
            self.clear_number_velocity();
        }
        let now = Instant::now();
        self.configure(now);
        let time = self.ms(now);
        let playback = self.playback.as_mut().unwrap();
        playback.set_speed(1.0, time).expect("native clock");
        playback.play(time).expect("native clock");
    }
    pub fn backward(&mut self) {
        if self.state() == BindingState::Pending {
            return;
        }
        if !self.is_rolling_back() {
            self.clear_number_velocity();
        }
        let now = Instant::now();
        self.configure(now);
        let time = self.ms(now);
        let playback = self.playback.as_mut().unwrap();
        if playback.time(time) <= 0.0 {
            self.cancel();
            return;
        }
        if playback.state() == PlaybackState::Finished && playback.speed() < 0.0 {
            return;
        }
        // Playback already retained the accepted endpoint. It can restart from a finite
        // playhead even if the generator had no finite forward duration.
        playback.set_speed(-1.0, time).expect("native clock");
        playback.play(time).expect("native clock");
    }
    /// Locate native tracks without publishing a partial number/Brush update.
    pub fn seek(&mut self, time: Duration) {
        let now = Instant::now();
        self.configure(now);
        let timestamp = self.ms(now);
        self.playback
            .as_mut()
            .unwrap()
            .seek(time.as_secs_f64() * 1000.0, timestamp)
            .expect("native clock");
        self.pending_sample = true;
    }
    pub fn forward_with_duration(&mut self, duration: Duration) {
        self.duration = duration;
        self.forward();
    }
    pub fn backward_with_duration(&mut self, duration: Duration) {
        self.duration = duration;
        self.backward();
    }
    pub fn forward_with_property_keyframes(
        &mut self,
        frames: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        let Some(track) = self.property_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.cancel();
        self.forward();
        true
    }
    pub fn forward_with_brush_keyframes(
        &mut self,
        frames: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        let Some(track) = self.brush_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.cancel();
        self.forward();
        true
    }
    pub fn forward_property_with(
        &mut self,
        easing: Ease,
        duration: Duration,
        frames: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        if duration.is_zero() {
            return false;
        }
        let Some(track) = self.property_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.cancel();
        self.duration = duration;
        self.easing = easing;
        self.forward();
        true
    }
    pub fn forward_brush_with(
        &mut self,
        easing: Ease,
        duration: Duration,
        frames: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        if duration.is_zero() {
            return false;
        }
        let Some(track) = self.brush_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.cancel();
        self.duration = duration;
        self.easing = easing;
        self.forward();
        true
    }
    fn start_backwards(&mut self) {
        self.cancel();
        self.forward();
        self.seek(self.duration);
        let time = self.ms(Instant::now());
        self.playback
            .as_mut()
            .unwrap()
            .set_speed(-1.0, time)
            .expect("native clock");
    }
    pub fn backward_with_property_keyframes(
        &mut self,
        frames: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        let Some(track) = self.property_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.start_backwards();
        true
    }
    pub fn backward_with_brush_keyframes(
        &mut self,
        frames: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        let Some(track) = self.brush_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.start_backwards();
        true
    }
    pub fn backward_property_with(
        &mut self,
        easing: Ease,
        duration: Duration,
        frames: impl IntoIterator<Item = Keyframe>,
    ) -> bool {
        if duration.is_zero() {
            return false;
        }
        let Some(track) = self.property_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.duration = duration;
        self.easing = easing;
        self.start_backwards();
        true
    }
    pub fn backward_brush_with(
        &mut self,
        easing: Ease,
        duration: Duration,
        frames: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        if duration.is_zero() {
            return false;
        }
        let Some(track) = self.brush_animation.as_mut() else {
            return false;
        };
        if !track.replace_keyframes(frames) {
            return false;
        }
        self.duration = duration;
        self.easing = easing;
        self.start_backwards();
        true
    }
    pub fn update(&mut self) -> anyhow::Result<bool> {
        self.update_at(Instant::now())
    }
    pub(crate) fn update_at(&mut self, now: Instant) -> anyhow::Result<bool> {
        if !self.needs_update() {
            return Ok(false);
        }
        self.configure(now);
        let time = self.ms(now);
        let mut playback = self.playback.as_ref().unwrap().clone();
        let sample = playback.tick(time)?;
        if !self.pending_sample && playback.delay_remaining(time) > 0.0 {
            return Ok(false);
        }
        let progress = sample.value;
        let rate = self.number_rate(&playback);
        // Reactive native values can fail. Commit the playback and both track outputs only
        // after both samples validate, preserving retry and completion semantics at the root.
        let number = self
            .property_animation
            .as_ref()
            .map(|track| track.sample_frame(progress, self.easing, rate))
            .transpose()?;
        let brush = self
            .brush_animation
            .as_ref()
            .map(|track| track.sample(progress, self.easing))
            .transpose()?;
        // Seeking paused/pending/finished playback publishes its value without starting it or
        // replaying completion. A rejected number/brush pair retains this one-frame obligation.
        let completed = sample.done && self.is_running();
        self.playback = Some(playback);
        self.pending_sample = false;
        let number = self.property_animation.as_ref().zip(number);
        let brush = self.brush_animation.as_ref().zip(brush);
        // Both current-value aliases must observe this frame when either callback runs.
        if let Some((track, frame)) = &number {
            track.current.replace_local(frame.value);
            if let Some(velocity) = &self.number_velocity {
                velocity.set(frame.velocity);
            }
        }
        if let Some((track, value)) = &brush {
            track.current.replace_local(value.clone());
        }
        if let Some((track, frame)) = number {
            (track.call_back)(frame.value);
        }
        if let Some((track, value)) = brush {
            (track.call_back)(value);
        }
        if completed && let Some(complete) = &self.on_complete {
            complete();
        }
        Ok(completed)
    }

    fn number_rate(&self, playback: &Playback) -> Option<f64> {
        if self.number_velocity.is_none()
            || playback.state() != PlaybackState::Running
            || self.duration.is_zero()
        {
            return None;
        }
        let phase = playback.current_phase();
        if phase.delayed || phase.done {
            return None;
        }
        let direction = if self.repeat_mode == BindingRepeat::Reverse && phase.iteration % 2 == 1 {
            -1.0
        } else {
            1.0
        };
        Some(direction * playback.speed() / self.duration.as_secs_f64())
    }

    fn clear_number_velocity(&self) {
        if let Some(velocity) = &self.number_velocity {
            velocity.set(None);
        }
    }
    pub(crate) fn needs_update(&self) -> bool {
        self.pending_sample || self.is_running()
    }
    pub(crate) fn has_pending_sample(&self) -> bool {
        self.pending_sample
    }
    pub fn progress(&self) -> f32 {
        let Some(playback) = &self.playback else {
            return 0.0;
        };
        if self.duration.is_zero() {
            return 1.0;
        }
        (playback.time(self.ms(Instant::now())) / (self.duration.as_secs_f64() * 1000.0))
            .clamp(0.0, 1.0) as f32
    }
    pub fn state(&self) -> BindingState {
        match self.playback.as_ref().map(Playback::state) {
            Some(PlaybackState::Running) => BindingState::Running,
            Some(PlaybackState::Paused) => BindingState::Paused,
            Some(PlaybackState::Finished) => BindingState::Completed,
            _ => BindingState::Pending,
        }
    }
    pub fn is_running(&self) -> bool {
        self.state() == BindingState::Running
    }
    pub fn is_completed(&self) -> bool {
        self.state() == BindingState::Completed
    }
    pub fn is_rolling_back(&self) -> bool {
        self.is_running() && self.playback.as_ref().is_some_and(|p| p.speed() < 0.0)
    }
    pub(crate) fn delay_remaining(&self, now: Instant) -> Duration {
        self.playback
            .as_ref()
            .and_then(|p| {
                Duration::try_from_secs_f64(p.delay_remaining(self.ms(now)) / 1000.0).ok()
            })
            .unwrap_or(Duration::MAX)
    }
}

#[cfg(test)]
mod easing_tests;
#[cfg(test)]
mod sampling_tests;
