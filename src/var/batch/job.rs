//! A coalesced computation remains eligible if any triggering input registration is still live.
use super::super::watch::{BindingTarget, Callback};
use smallvec::{SmallVec, smallvec};
use std::rc::Rc;

pub(super) struct BindingJob {
    callback: Callback,
    inputs: SmallVec<[Rc<BindingTarget>; 1]>,
}

impl BindingJob {
    pub(super) fn new(callback: Callback, input: Rc<BindingTarget>) -> Self {
        Self {
            callback,
            inputs: smallvec![input],
        }
    }

    pub(super) fn include(&mut self, input: Rc<BindingTarget>) {
        self.inputs.push(input);
    }

    pub(super) fn run(self) {
        // Keeping just the first input would lose a valid shared recomputation if that input
        // retires after scheduling. Keeping only the callback would replay entirely retired work.
        if self.inputs.iter().any(|input| input.is_live()) {
            (self.callback)();
        }
    }
}
