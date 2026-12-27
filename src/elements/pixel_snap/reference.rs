//! Fit a resting coordinate frame, then project it continuously into the current frame.
use super::{PixelSnapPlan, plan};
use crate::{
    errors::Result,
    utils::transform::{is_collapsed, try_inverse},
};
use peniko::kurbo::Affine;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PixelSnapReference {
    resting: Affine,
    current: Affine,
    presentation: Affine,
    inverse: Option<Affine>,
}

impl PixelSnapReference {
    pub(crate) fn between(resting: Affine, current: Affine) -> Result<Self> {
        let inverse_current = inverse_or_collapsed(current)?;
        let inverse_resting = inverse_or_collapsed(resting)?;
        let presentation = if resting == current {
            Affine::IDENTITY
        } else {
            inverse_resting.map_or(Affine::IDENTITY, |inverse| current * inverse)
        };
        if !presentation
            .as_coeffs()
            .iter()
            .all(|value| value.is_finite())
        {
            return Err(
                anyhow::anyhow!("pixel snap reference projection is not representable").into(),
            );
        }
        Ok(Self {
            resting,
            current,
            presentation,
            inverse: inverse_current.filter(|_| inverse_resting.is_some()),
        })
    }

    pub(super) fn plan(
        &self,
        transform: Affine,
        inherited: Affine,
        dpi: f32,
        enabled: bool,
        local: impl FnOnce(Affine) -> Affine,
    ) -> PixelSnapPlan {
        let Some(inverse) = self.inverse.filter(|_| enabled) else {
            return plan(transform, dpi, false);
        };
        // Root cause: rounding the moving origin steps; disabling fitting blurs resting ink.
        // Cancel the current inherited frame before composing layout/content origins. Retaining
        // both frames also avoids reconstructing a half-pixel resting tie from a conjugated map.
        let resting = local(self.resting * self.remove_current(inherited, inverse));
        let mut fitted = plan(resting, dpi, true);
        if fitted.grid.is_none() {
            return plan(transform, dpi, false);
        }
        let projected = self.presentation * fitted.transform;
        if !projected.as_coeffs().iter().all(|value| value.is_finite()) {
            return plan(transform, dpi, false);
        }
        fitted.transform = projected;
        fitted
    }

    fn remove_current(&self, transform: Affine, inverse: Affine) -> Affine {
        if transform == self.current {
            return Affine::IDENTITY;
        }
        let [a, b, c, d, e, f] = self.current.as_coeffs();
        let [x, y, z, w, u, v] = transform.as_coeffs();
        if b == 0.0 && c == 0.0 {
            // Direct division cancels equal animated axes without reciprocal-multiplication
            // noise, keeping local PixelGrid/cache keys stable through presentation scale.
            Affine::new([x / a, y / d, z / a, w / d, (u - e) / a, (v - f) / d])
        } else {
            inverse * transform
        }
    }
}

fn inverse_or_collapsed(transform: Affine) -> Result<Option<Affine>> {
    let inverse = try_inverse(transform);
    if inverse.is_none() && !is_collapsed(transform) {
        return Err(anyhow::anyhow!(
            "pixel snap reference bases must be finite with a representable inverse"
        )
        .into());
    }
    Ok(inverse)
}
