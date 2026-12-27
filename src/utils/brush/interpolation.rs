//! Checked brush transition sampling; topology matching and interpolation share one dispatch.
use super::{Brush, GradientStops};
use crate::Color;
use crate::utils::color::BlendFactor;
use crate::utils::gradient::ColorStop as GradientColorStop;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BrushInterpolationError {
    #[error("brush interpolation progress must be finite")]
    InvalidProgress,
    #[error("brush interpolation start value is malformed")]
    InvalidStart,
    #[error("brush interpolation end value is malformed")]
    InvalidEnd,
    #[error("brush variants or gradient stop topology are incompatible")]
    IncompatibleTopology,
    #[error("brush interpolation produced degenerate or unrepresentable geometry")]
    InvalidSample,
}

#[derive(Clone, Copy)]
enum BrushMix {
    Paint(BlendFactor),
    Motion(f64),
}
impl BrushMix {
    fn progress(self) -> f64 {
        match self {
            Self::Paint(p) => f64::from(p.get()),
            Self::Motion(p) => p,
        }
    }
    fn color(self, from: Color, to: Color) -> Result<Color, BrushInterpolationError> {
        let p = match self {
            Self::Paint(p) => return Ok(from.interpolate_with(to, p)),
            Self::Motion(p) => p,
        };
        let native = |v: Color| gfx_motion::interpolate::Color {
            red: f64::from(v.r),
            green: f64::from(v.g),
            blue: f64::from(v.b),
            alpha: f64::from(v.a) / 255.0,
        };
        let result = native(from)
            .mix(native(to), p)
            .map_err(|_| BrushInterpolationError::InvalidSample)?;
        // Motion sanitizes serialized colors; byte conversion is the native commit boundary.
        let byte = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        Ok(Color {
            r: byte(result.red),
            g: byte(result.green),
            b: byte(result.blue),
            a: byte(result.alpha.clamp(0.0, 1.0) * 255.0),
        })
    }
}

impl Brush {
    /// Returns whether two brushes have the same interpolatable topology.
    ///
    /// Gradients additionally require the same stop count and stop positions because there is no
    /// unambiguous pointwise correspondence otherwise.
    pub fn can_interpolate(&self, end: &Self) -> bool {
        match (self, end) {
            (Self::Solid(_), Self::Solid(_))
            | (Self::FourCorner { .. }, Self::FourCorner { .. }) => true,
            (Self::Image(start), Self::Image(end)) => start == end,
            (
                Self::Linear {
                    stops: start_stops, ..
                },
                Self::Linear {
                    stops: end_stops, ..
                },
            )
            | (
                Self::Radial {
                    stops: start_stops, ..
                },
                Self::Radial {
                    stops: end_stops, ..
                },
            )
            | (
                Self::Sweep {
                    stops: start_stops, ..
                },
                Self::Sweep {
                    stops: end_stops, ..
                },
            ) => compatible_stops(start_stops, end_stops),
            _ => false,
        }
    }

    /// Interpolates two brushes with the same topology.
    ///
    /// # Errors
    /// Non-finite progress, malformed endpoints, incompatible topology or a degenerate sample
    /// returns an error. Finite progress is clamped to the transition interval.
    pub fn interpolate(&self, end: &Self, progress: f32) -> Result<Self, BrushInterpolationError> {
        let blend =
            BlendFactor::new(progress).map_err(|_| BrushInterpolationError::InvalidProgress)?;
        self.sample_with(end, BrushMix::Paint(blend))
    }

    /// Motion animation sampling keeps f64 segment progress and the upstream color algorithm.
    /// Geometry is checked after native conversion; easing overshoot is not time-clamped.
    pub(crate) fn motion_sample(
        &self,
        end: &Self,
        progress: f64,
    ) -> Result<Self, BrushInterpolationError> {
        if !progress.is_finite() {
            return Err(BrushInterpolationError::InvalidProgress);
        }
        match self.sample_with(end, BrushMix::Motion(progress)) {
            Err(BrushInterpolationError::IncompatibleTopology) => Ok(if progress >= 1.0 {
                end.clone()
            } else {
                self.clone()
            }),
            result => result,
        }
    }

    fn sample_with(&self, end: &Self, mix: BrushMix) -> Result<Self, BrushInterpolationError> {
        if !self.is_well_formed() {
            return Err(BrushInterpolationError::InvalidStart);
        }
        if !end.is_well_formed() {
            return Err(BrushInterpolationError::InvalidEnd);
        }
        let progress = mix.progress();
        let sampled = match (self, end) {
            (Self::Solid(start), Self::Solid(end)) => Self::Solid(mix.color(*start, *end)?),
            (Self::Image(start), Self::Image(end)) if start == end => Self::Image(start.clone()),
            (
                Self::Linear {
                    stops: start_stops,
                    p0: start_p0,
                    p1: start_p1,
                },
                Self::Linear {
                    stops: end_stops,
                    p0: end_p0,
                    p1: end_p1,
                },
            ) if compatible_stops(start_stops, end_stops) => Self::Linear {
                stops: interpolate_stops(start_stops, end_stops, mix)?,
                p0: interpolate_pair(*start_p0, *end_p0, progress),
                p1: interpolate_pair(*start_p1, *end_p1, progress),
            },
            (
                Self::Radial {
                    stops: start_stops,
                    center: start_center,
                    start_radius: start_inner,
                    end_radius: start_outer,
                },
                Self::Radial {
                    stops: end_stops,
                    center: end_center,
                    start_radius: end_inner,
                    end_radius: end_outer,
                },
            ) if compatible_stops(start_stops, end_stops) => Self::Radial {
                stops: interpolate_stops(start_stops, end_stops, mix)?,
                center: interpolate_pair(*start_center, *end_center, progress),
                start_radius: lerp(*start_inner, *end_inner, progress),
                end_radius: lerp(*start_outer, *end_outer, progress),
            },
            (
                Self::Sweep {
                    stops: start_stops,
                    center: start_center,
                    start_angle: start_angle0,
                    end_angle: start_angle1,
                },
                Self::Sweep {
                    stops: end_stops,
                    center: end_center,
                    start_angle: end_angle0,
                    end_angle: end_angle1,
                },
            ) if compatible_stops(start_stops, end_stops) => Self::Sweep {
                stops: interpolate_stops(start_stops, end_stops, mix)?,
                center: interpolate_pair(*start_center, *end_center, progress),
                start_angle: lerp(*start_angle0, *end_angle0, progress),
                end_angle: lerp(*start_angle1, *end_angle1, progress),
            },
            (
                Self::FourCorner {
                    top_left: start_top_left,
                    top_right: start_top_right,
                    bottom_right: start_bottom_right,
                    bottom_left: start_bottom_left,
                },
                Self::FourCorner {
                    top_left: end_top_left,
                    top_right: end_top_right,
                    bottom_right: end_bottom_right,
                    bottom_left: end_bottom_left,
                },
            ) => Self::FourCorner {
                top_left: mix.color(*start_top_left, *end_top_left)?,
                top_right: mix.color(*start_top_right, *end_top_right)?,
                bottom_right: mix.color(*start_bottom_right, *end_bottom_right)?,
                bottom_left: mix.color(*start_bottom_left, *end_bottom_left)?,
            },
            _ => return Err(BrushInterpolationError::IncompatibleTopology),
        };
        if !sampled.is_well_formed() {
            return Err(BrushInterpolationError::InvalidSample);
        }
        Ok(sampled)
    }

    /// Samples a UI transition, switching valid incompatible values only at its end.
    /// Invalid data is an error; it never substitutes another endpoint or an earlier frame.
    ///
    /// # Errors
    /// Rejects non-finite progress, malformed endpoints and degenerate intermediate geometry.
    pub fn transition_to(
        &self,
        end: &Self,
        progress: f32,
    ) -> Result<Self, BrushInterpolationError> {
        match self.interpolate(end, progress) {
            Err(BrushInterpolationError::IncompatibleTopology) => Ok(if progress >= 1.0 {
                end.clone()
            } else {
                self.clone()
            }),
            result => result,
        }
    }
}

fn compatible_stops(start: &GradientStops, end: &GradientStops) -> bool {
    start.stops.len() == end.stops.len()
        && start
            .stops
            .iter()
            .zip(&end.stops)
            .all(|(start, end)| start.position == end.position)
}

fn interpolate_stops(
    start: &GradientStops,
    end: &GradientStops,
    mix: BrushMix,
) -> Result<GradientStops, BrushInterpolationError> {
    Ok(GradientStops {
        stops: start
            .stops
            .iter()
            .zip(&end.stops)
            .map(|(start, end)| {
                Ok(GradientColorStop {
                    position: start.position,
                    color: mix.color(start.color, end.color)?,
                })
            })
            .collect::<Result<_, BrushInterpolationError>>()?,
    })
}

fn interpolate_pair(start: [f32; 2], end: [f32; 2], progress: f64) -> [f32; 2] {
    [
        lerp(start[0], end[0], progress),
        lerp(start[1], end[1], progress),
    ]
}

fn lerp(start: f32, end: f32, progress: f64) -> f32 {
    gfx_motion::interpolate::mix_number(f64::from(start), f64::from(end), progress) as f32
}
