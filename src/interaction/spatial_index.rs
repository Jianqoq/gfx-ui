//! Local clip and hit-region geometry projected through the same affine contract as paint.

use crate::interaction::hit_test::shape::Shape;
use peniko::kurbo::{Affine, Point};
use std::rc::Rc;

#[derive(Clone)]
pub struct ClipRegion {
    pub region: Region,
}

#[derive(Clone)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub transform: Affine,
    pub shape: Rc<dyn Shape>,
}

impl Region {
    pub fn contains_point(&self, x: f32, y: f32) -> bool {
        let Some(inverse) = crate::utils::transform::try_inverse(self.transform) else {
            return false;
        };
        let local = inverse * Point::new(f64::from(x), f64::from(y));
        let (left, top) = (f64::from(self.x), f64::from(self.y));
        // Keep the half-open bounds in f64. Narrowing a negative fraction first can turn it
        // into -0.0 and incorrectly move a point outside the region onto its included edge.
        if !(left..left + f64::from(self.width)).contains(&local.x)
            || !(top..top + f64::from(self.height)).contains(&local.y)
        {
            return false;
        }
        let (x, y) = (local.x as f32, local.y as f32);
        x.is_finite() && y.is_finite() && self.shape.contains_point(x, y)
    }
}

#[cfg(test)]
mod tests;
