use std::fmt::Debug;

pub trait Shape: Debug {
    fn contains_point(&self, x: f32, y: f32) -> bool;
}

/// An actual zero-area projection can acquire an invertible rounded matrix after composition.
/// Retain the authored clip geometry and explicitly reject its empty projected interior.
#[derive(Debug)]
pub(crate) struct Empty;
impl Shape for Empty {
    fn contains_point(&self, _: f32, _: f32) -> bool {
        false
    }
}
