//! Shared corners/angles use the same live projection progress as geometry and alpha.
use super::State;
use gfx_motion::layout::{Radius, mix_angle};
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::motion) struct Values {
    pub radius: Option<[f64; 4]>,
    pub rotate: f64,
}
impl Values {
    fn mix(self, to: Self, p: f64) -> Result<Self, gfx_motion::Error> {
        let radius = if self.radius.is_some() || to.radius.is_some() {
            let from = self.radius.unwrap_or([0.0; 4]);
            let to = to.radius.unwrap_or([0.0; 4]);
            let mut mixed = [0.0; 4];
            for index in 0..4 {
                let Radius::Pixels(value) =
                    Radius::Pixels(from[index]).mix(Radius::Pixels(to[index]), p)?
                else {
                    unreachable!()
                };
                if !(value as f32).is_finite() {
                    return Err(gfx_motion::Error::NonFinite);
                }
                mixed[index] = value;
            }
            Some(mixed)
        } else {
            None
        };
        Ok(Self {
            radius,
            rotate: mix_angle(self.rotate, to.rotate, p)?,
        })
    }
}
impl State {
    pub(in crate::motion) fn set_values(&self, values: Values) -> bool {
        self.values.replace(values) != values && self.is_lead() && self.followers.get()
    }
    pub(in crate::motion) fn sample_values(
        &self,
        own: Values,
    ) -> Result<Values, gfx_motion::Error> {
        let Some(lead) = self.lead.borrow().upgrade() else {
            return Ok(own);
        };
        let Some(source) = lead.source.get() else {
            return Ok(own);
        };
        source.values.mix(
            if lead.id == self.id {
                own
            } else {
                lead.values.get()
            },
            lead.progress.get_val(),
        )
    }
    pub(in crate::motion) fn validate_progress(
        &self,
        progress: f64,
    ) -> Result<(), gfx_motion::Error> {
        if let Some(source) = self.source.get() {
            source.values.mix(self.values.get(), progress)?;
        }
        Ok(())
    }
    pub(super) fn snapshot_values(&self) -> Option<Values> {
        self.sample_values(self.values.get()).ok()
    }
}
