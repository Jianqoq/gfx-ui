use gfx_motion::{Ease, interpolate::InterpolationRange};
use smallvec::SmallVec;

use crate::{
    Brush,
    var::{Variable, VariableCell},
};

#[derive(Clone)]
pub struct Keyframe {
    /// Relative position within the complete animation, in `0.0..=1.0`.
    pub time: f64,
    pub value: VariableCell<f32>,
}

#[derive(Clone)]
pub struct BrushKeyframe {
    /// Relative position within the complete animation, in `0.0..=1.0`.
    pub time: f64,
    pub brush: Variable<Brush>,
}

pub struct NumberTrack {
    pub(crate) keyframes: SmallVec<[Keyframe; 32]>,
    range: InterpolationRange,
    pub(crate) current: VariableCell<f32>,
    pub(crate) call_back: Box<dyn Fn(f32)>,
}

pub(super) struct NumberFrame {
    pub value: f32,
    pub velocity: Option<NumberVelocity>,
}

#[derive(Clone, Copy)]
pub(crate) struct NumberVelocity {
    ease: Ease,
    progress: f64,
    scale: f64,
}

impl NumberVelocity {
    pub(super) fn units_per_second(self) -> Option<f64> {
        let slope = self.ease.cubic_bezier_slope(self.progress).ok()??;
        let velocity = self.scale * slope;
        velocity.is_finite().then_some(velocity)
    }
}

impl NumberTrack {
    pub fn new(keyframes: impl IntoIterator<Item = Keyframe>, call_back: Box<dyn Fn(f32)>) -> Self {
        let keyframes = normalized_property_keyframes(keyframes)
            .expect("property animation needs a complete finite track");
        let current = keyframes[0].value.get().into();
        let range = InterpolationRange::new(keyframes.iter().map(|frame| frame.time))
            .expect("validated native keyframe domain");
        Self {
            keyframes,
            range,
            current,
            call_back,
        }
    }

    pub(crate) fn sample(&self, progress: f64, ease: Ease) -> anyhow::Result<f32> {
        Ok(self.sample_frame(progress, ease, None)?.value)
    }

    pub(super) fn sample_frame(
        &self,
        progress: f64,
        ease: Ease,
        progress_per_second: Option<f64>,
    ) -> anyhow::Result<NumberFrame> {
        let span = self.range.sample(progress)?;
        let start = self.keyframes[span.from].value.get();
        let end = self.keyframes[span.to].value.get();
        anyhow::ensure!(
            start.is_finite() && end.is_finite(),
            "property animation keyframe values must be finite"
        );
        // Ease each segment before mixing, and narrow only the final native value.
        // Global easing retimes intermediate keyframes and clamping after easing erases overshoot.
        let output = gfx_motion::interpolate::mix_number(
            f64::from(start),
            f64::from(end),
            ease.sample(span.progress)?,
        ) as f32;
        anyhow::ensure!(
            output.is_finite(),
            "property animation output exceeds native f32 range"
        );
        let velocity = progress_per_second.map(|rate| {
            let width = self.keyframes[span.to].time - self.keyframes[span.from].time;
            NumberVelocity {
                ease,
                progress: span.progress,
                scale: (f64::from(end) - f64::from(start)) * rate / width,
            }
        });
        Ok(NumberFrame {
            value: output,
            velocity,
        })
    }

    pub fn update(&mut self, progress: f64) -> anyhow::Result<()> {
        self.current
            .replace_local(self.sample(progress, Ease::Linear)?);
        Ok(())
    }

    pub fn current_value(&self) -> VariableCell<f32> {
        self.current.clone()
    }

    pub fn replace_keyframes(&mut self, keyframes: impl IntoIterator<Item = Keyframe>) -> bool {
        let Some(keyframes) = normalized_property_keyframes(keyframes) else {
            return false;
        };
        self.range = InterpolationRange::new(keyframes.iter().map(|frame| frame.time))
            .expect("validated native keyframe domain");
        self.keyframes = keyframes;
        true
    }
}

/// A component's explicitly selected color space or property interpolation.
pub type BrushInterpolator =
    fn(&Brush, &Brush, f64) -> Result<Brush, crate::utils::brush::BrushInterpolationError>;

/// Binding track for compatible [`Brush`] values.
pub struct BrushTrack {
    pub(crate) keyframes: SmallVec<[BrushKeyframe; 32]>,
    range: InterpolationRange,
    interpolate: BrushInterpolator,
    pub(crate) current: Variable<Brush>,
    pub(crate) call_back: Box<dyn Fn(Brush)>,
}

impl BrushTrack {
    pub fn new(
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
        call_back: Box<dyn Fn(Brush)>,
    ) -> Self {
        let keyframes = normalized_brush_keyframes(keyframes)
            .expect("brush animation needs a complete finite track with compatible topologies");

        let current = keyframes[0].brush.get().clone().into();
        let range = InterpolationRange::new(keyframes.iter().map(|frame| frame.time))
            .expect("validated native keyframe domain");
        Self {
            keyframes,
            range,
            interpolate: Brush::motion_sample,
            current,
            call_back,
        }
    }

    /// Select an explicit component contract, such as a CSS color space. The default
    /// follows Motion; changing time control does not require changing the color space.
    pub fn with_interpolator(mut self, interpolate: BrushInterpolator) -> Self {
        self.interpolate = interpolate;
        self
    }

    pub(crate) fn sample(&self, progress: f64, ease: Ease) -> anyhow::Result<Brush> {
        let span = self.range.sample(progress)?;
        let progress = ease.sample(span.progress)?;
        let start = self.keyframes[span.from].brush.get();
        let end = self.keyframes[span.to].brush.get();
        // A custom color space changes interpolation, not the live endpoint validity contract.
        // Validate before invoking it so an ignored malformed endpoint cannot appear successful.
        anyhow::ensure!(
            start.is_well_formed() && end.is_well_formed(),
            "brush animation endpoints are malformed"
        );
        let output = (self.interpolate)(&start, &end, progress)?;
        anyhow::ensure!(
            output.is_well_formed(),
            "brush animation output is malformed"
        );
        Ok(output)
    }

    pub fn update(&mut self, progress: f64) -> anyhow::Result<()> {
        self.current
            .replace_local(self.sample(progress, Ease::Linear)?);
        Ok(())
    }

    pub fn current_brush(&self) -> Variable<Brush> {
        self.current.clone()
    }

    /// Atomically replace the track after validating it. Invalid retargets leave the live
    /// animation untouched, so direct EventCtx/manager callers have the same safety as triggers.
    pub fn replace_keyframes(
        &mut self,
        keyframes: impl IntoIterator<Item = BrushKeyframe>,
    ) -> bool {
        let Some(keyframes) = normalized_brush_keyframes(keyframes) else {
            return false;
        };
        self.range = InterpolationRange::new(keyframes.iter().map(|frame| frame.time))
            .expect("validated native keyframe domain");
        self.keyframes = keyframes;
        true
    }
}

fn normalized_brush_keyframes(
    keyframes: impl IntoIterator<Item = BrushKeyframe>,
) -> Option<SmallVec<[BrushKeyframe; 32]>> {
    let keyframes: SmallVec<[BrushKeyframe; 32]> = SmallVec::from_iter(keyframes);
    valid_brush_keyframes(&keyframes).then_some(keyframes)
}

pub(crate) fn valid_brush_keyframes(keyframes: &[BrushKeyframe]) -> bool {
    keyframes.len() >= 2
        && keyframes[0].time == 0.0
        && keyframes[keyframes.len() - 1].time == 1.0
        && keyframes
            .iter()
            .all(|keyframe| keyframe.brush.get().is_well_formed())
        && keyframes.windows(2).all(|frames| {
            frames[0].time.is_finite()
                && frames[1].time.is_finite()
                && frames[0].time < frames[1].time
        })
        && keyframes.windows(2).all(|frames| {
            frames[0]
                .brush
                .get()
                .can_interpolate(&frames[1].brush.get())
        })
}

fn normalized_property_keyframes(
    keyframes: impl IntoIterator<Item = Keyframe>,
) -> Option<SmallVec<[Keyframe; 32]>> {
    let keyframes: SmallVec<[Keyframe; 32]> = SmallVec::from_iter(keyframes);
    valid_property_keyframes(&keyframes).then_some(keyframes)
}

pub(crate) fn valid_property_keyframes(keyframes: &[Keyframe]) -> bool {
    keyframes.len() >= 2
        && keyframes[0].time == 0.0
        && keyframes[keyframes.len() - 1].time == 1.0
        && keyframes
            .iter()
            .all(|keyframe| keyframe.value.get().is_finite())
        && keyframes.windows(2).all(|frames| {
            frames[0].time.is_finite()
                && frames[1].time.is_finite()
                && frames[0].time < frames[1].time
        })
}

#[cfg(test)]
mod tests;
