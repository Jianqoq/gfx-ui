use super::{MotionContext, MotionValue, sources::Source};
use smallvec::SmallVec;
use std::rc::{Rc, Weak};

#[derive(Clone)]
pub struct ValueBinding(Weak<Source>);
impl ValueBinding {
    pub fn is_alive(&self) -> bool {
        self.0.upgrade().is_some_and(|source| source.is_alive())
    }
    pub fn stop(&self) {
        if let Some(source) = self.0.upgrade() {
            source.retire();
        }
    }
}
#[cfg(test)]
mod tests;
struct InputLease(Weak<Source>);
impl Drop for InputLease {
    fn drop(&mut self) {
        if let Some(source) = self.0.upgrade() {
            source.retire();
        }
    }
}
impl MotionContext<'_> {
    /// Bind one numeric value to a native output. Owner removal or input destruction unsubscribes
    /// immediately; handles are weak and ordinary handle Drop keeps the owner binding alive.
    pub fn bind(
        &mut self,
        value: &MotionValue,
        output: impl Fn(f64) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<ValueBinding> {
        self.bind_values(std::slice::from_ref(value), move |values| output(values[0]))
    }

    /// Coalesce related numeric values into one checked native write after the value graph
    /// settles. Destroying any input or removing the real owner retires the complete binding.
    /// The callback sees every slot, including aliases; one source change schedules one write.
    pub fn bind_values(
        &mut self,
        values: &[MotionValue],
        output: impl Fn(&[f64]) -> anyhow::Result<()> + 'static,
    ) -> anyhow::Result<ValueBinding> {
        anyhow::ensure!(!values.is_empty(), "a native value binding needs an input");
        anyhow::ensure!(
            values.iter().all(MotionValue::is_alive),
            "native binding input was retired"
        );
        let inputs: SmallVec<[_; 4]> = values.iter().map(MotionValue::downgrade).collect();
        let mut candidate = SmallVec::<[f64; 4]>::from_elem(0.0, values.len());
        let mut accepted = candidate.clone();
        let mut initialized = false;
        let source = self.sources.register_output(self.owner, move |_| {
            for (slot, input) in candidate.iter_mut().zip(&inputs) {
                let Some(input) = input.upgrade().filter(MotionValue::is_alive) else {
                    return Ok(false);
                };
                *slot = input.get();
            }
            if initialized && candidate == accepted {
                return Ok(false);
            }
            output(&candidate)?;
            accepted.copy_from_slice(&candidate);
            initialized = true;
            Ok(true)
        });
        for (index, value) in values.iter().enumerate() {
            if values[..index]
                .iter()
                .any(|previous| previous.ptr_eq(value))
            {
                continue;
            }
            let observed = Rc::downgrade(&source);
            let lease = InputLease(observed.clone());
            source.retain(value.subscribe(move |_| {
                std::hint::black_box(&lease);
                if let Some(source) = observed.upgrade() {
                    source.dirty();
                }
            })?);
        }
        self.sources.own(&source);
        Ok(ValueBinding(Rc::downgrade(&source)))
    }
}
