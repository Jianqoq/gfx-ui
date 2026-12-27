//! One representable affine inverse contract for painting, pointers and clip regions.

use peniko::kurbo::Affine;

/// Finite, exactly collapsed linear geometry. Normalize before testing rank so an
/// underflowed determinant of a small invertible transform is not treated as zero area.
pub(crate) fn is_collapsed(transform: Affine) -> bool {
    let [a, b, c, d, e, f] = transform.as_coeffs();
    if ![a, b, c, d, e, f].iter().all(|value| value.is_finite()) {
        return false;
    }
    let (ad, bc) = (a * d, b * c);
    if ad.is_finite() && bc.is_finite() && (ad != bc || a.mul_add(d, -ad) != b.mul_add(c, -bc)) {
        return false;
    }
    let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs());
    if scale == 0.0 {
        return true;
    }
    let [a, b, c, d] = [a, b, c, d].map(|value| value / scale);
    let (ad, bc) = (a * d, b * c);
    ad == bc && a.mul_add(d, -ad) == b.mul_add(c, -bc)
}

#[inline]
pub(crate) fn try_inverse(transform: Affine) -> Option<Affine> {
    let coefficients = transform.as_coeffs();
    if !coefficients.iter().all(|value| value.is_finite()) {
        return None;
    }
    let [a, b, c, d, e, f] = coefficients;
    let determinant = a * d - b * c;
    // Root cause: an epsilon is not a singularity test. Small invertible scales are valid;
    // a zero/non-finite determinant or unrepresentable inverse is not usable by the pipeline.
    if determinant == 0.0 || !determinant.is_finite() {
        return None;
    }
    let reciprocal = determinant.recip();
    let inverse = [
        reciprocal * d,
        -reciprocal * b,
        -reciprocal * c,
        reciprocal * a,
        reciprocal * (c * f - d * e),
        reciprocal * (b * e - a * f),
    ];
    inverse
        .iter()
        .all(|value| value.is_finite())
        .then_some(Affine::new(inverse))
}

#[cfg(test)]
mod tests;
