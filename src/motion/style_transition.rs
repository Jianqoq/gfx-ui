//! CSS-style transitions over live native declarations. Execution uses the window Motion manager.
use super::{Ease, MotionPolicy};
use crate::var::StateCell;

/// Interpolation domain for an authored style color; this never changes paint compositing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StyleColorSpace {
    #[default]
    Srgb,
    Oklab,
}

/// Transition settings for a native surface's interpolable style declarations.
///
/// Configuration does not replace any authored property or its state binding. Numeric layout,
/// opacity, radii, solid background/border color and backdrop values are supported. Discrete
/// values (including auto sizes and image brushes) change immediately. Lengths whose units
/// cannot be represented together remain discrete: official TaffyTree has no calc resolver.
/// Colors retain their declaration's interpolation domain. Legacy RGB uses premultiplied sRGB;
/// modern theme declarations can select OKLab without changing normal renderer compositing.
#[derive(Clone)]
pub struct StyleTransition {
    pub(crate) policy: StateCell<MotionPolicy>,
    pub(crate) easing: Ease,
}
impl StyleTransition {
    pub fn new(policy: MotionPolicy) -> Self {
        Self::controlled(&StateCell::new(policy))
    }
    pub fn controlled(policy: &StateCell<MotionPolicy>) -> Self {
        Self {
            policy: policy.clone(),
            easing: Ease::CubicBezier(0.4, 0.0, 0.2, 1.0),
        }
    }
    pub fn easing(mut self, easing: Ease) -> Self {
        self.easing = easing;
        self
    }
    pub(crate) fn same_source(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.policy.get(), &other.policy.get()) && self.easing == other.easing
    }
}
