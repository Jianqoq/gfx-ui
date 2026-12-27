//! Deterministic, index-addressable market motion for pageable simulations.

use std::f64::consts::TAU;

const WALK_BLOCK_BARS: i64 = 128;

/// A deterministic log-price walk that can regenerate any logical index independently.
///
/// Conditional Gaussian bridges make separately requested windows overlap exactly, while smooth
/// anchors and volatility regimes retain market-like trends and clustered motion.
#[derive(Clone, Copy, Debug)]
pub struct IndexedLogWalk {
    seed: u64,
    bar_volatility: f64,
    anchor_scale: f64,
}

impl IndexedLogWalk {
    pub fn new(seed: u64, bar_volatility: f64, anchor_scale: f64) -> Self {
        assert!(
            bar_volatility.is_finite() && bar_volatility >= 0.0,
            "bar volatility must be finite and non-negative"
        );
        assert!(
            anchor_scale.is_finite() && anchor_scale >= 0.0,
            "anchor scale must be finite and non-negative"
        );
        Self {
            seed,
            bar_volatility,
            anchor_scale,
        }
    }

    pub fn log_offset(self, index: i64) -> f64 {
        let block = index.div_euclid(WALK_BLOCK_BARS);
        let offset = index.rem_euclid(WALK_BLOCK_BARS);
        let progress = offset as f64 / WALK_BLOCK_BARS as f64;
        let anchor = self.macro_anchor(block);
        let next_anchor = self.macro_anchor(block + 1);
        let bridge = bridge_prefix(offset, 0, WALK_BLOCK_BARS, 0.0, block, self.seed);
        anchor
            + (next_anchor - anchor) * progress
            + bridge * self.bar_volatility * self.volatility_regime(index)
    }

    pub fn volatility_regime(self, index: i64) -> f64 {
        let block = index.div_euclid(WALK_BLOCK_BARS);
        0.55 + 1.1 * deterministic_unit_sample(block, self.seed ^ 0xA409_3822_299F_31D0)
    }

    fn macro_anchor(self, block: i64) -> f64 {
        self.anchor_scale
            * (0.4 * smooth_random(block, 6, self.seed ^ 0x243F_6A88_85A3_08D3)
                + 0.6 * smooth_random(block, 48, self.seed ^ 0x1319_8A2E_0370_7344))
    }
}

fn smooth_random(position: i64, span: i64, salt: u64) -> f64 {
    let knot = position.div_euclid(span);
    let progress = position.rem_euclid(span) as f64 / span as f64;
    let progress = progress * progress * (3.0 - 2.0 * progress);
    let start = deterministic_unit_sample(knot, salt) * 2.0 - 1.0;
    let end = deterministic_unit_sample(knot + 1, salt) * 2.0 - 1.0;
    start + (end - start) * progress
}

fn bridge_prefix(count: i64, start: i64, len: i64, total: f64, block: i64, seed: u64) -> f64 {
    if count <= 0 {
        return 0.0;
    }
    if count >= len {
        return total;
    }
    let left_len = len / 2;
    let right_len = len - left_len;
    let left_weight = left_len as f64 / len as f64;
    let conditional_deviation = ((left_len * right_len) as f64 / len as f64).sqrt();
    let node = block.wrapping_mul(WALK_BLOCK_BARS).wrapping_add(start);
    let left_total = total * left_weight
        + normal_sample(
            node,
            seed ^ (len as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        ) * conditional_deviation;
    if count <= left_len {
        bridge_prefix(count, start, left_len, left_total, block, seed)
    } else {
        left_total
            + bridge_prefix(
                count - left_len,
                start + left_len,
                right_len,
                total - left_total,
                block,
                seed,
            )
    }
}

fn normal_sample(index: i64, salt: u64) -> f64 {
    let radial = deterministic_unit_sample(index, salt).max(f64::MIN_POSITIVE);
    let angle = deterministic_unit_sample(index, salt ^ 0x082E_FA98_EC4E_6C89);
    ((-2.0 * radial.ln()).sqrt() * (TAU * angle).cos()).clamp(-3.5, 3.5)
}

pub fn deterministic_unit_sample(index: i64, salt: u64) -> f64 {
    let mut value = (index as u64).wrapping_add(salt);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value >> 11) as f64 / (1_u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_stable_for_arbitrary_access_order() {
        let walk = IndexedLogWalk::new(7, 0.000_5, 0.008);
        let ascending = (-257..258)
            .map(|index| walk.log_offset(index))
            .collect::<Vec<_>>();
        let mut descending = (-257..258)
            .rev()
            .map(|index| walk.log_offset(index))
            .collect::<Vec<_>>();
        descending.reverse();
        assert_eq!(ascending, descending);
    }

    #[test]
    fn block_boundaries_join_without_a_bridge_discontinuity() {
        let walk = IndexedLogWalk::new(11, 0.000_5, 0.008);
        for block in -3..=3 {
            assert_eq!(
                walk.log_offset(block * WALK_BLOCK_BARS),
                walk.macro_anchor(block)
            );
        }
    }
}
