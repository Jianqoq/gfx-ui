//! Deterministic, market-like data used only by the FinancialChart demos.

use std::ops::Range;

use indexed_market_simulation::{IndexedLogWalk, deterministic_unit_sample};

const PRICE_SEED: u64 = 0xD1B5_4A32_D192_ED03;
const BAR_VOLATILITY: f64 = 0.000_35;
const ANCHOR_SCALE: f64 = 0.0075;
const REFERENCE_PRICE: f64 = 5_120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarketBar {
    pub logical_index: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub moving_average: f64,
}

pub fn generate_window(range: Range<i64>, average_period: usize) -> Vec<MarketBar> {
    assert!(
        average_period > 0,
        "the moving-average period must be positive"
    );
    if range.is_empty() {
        return Vec::new();
    }

    let period = i64::try_from(average_period).expect("the moving-average period fits i64");
    let lookback = (period - 1).max(1);
    let history_start = range
        .start
        .checked_sub(lookback)
        .expect("the mock range and moving-average lookback fit i64");
    // Root cause: evaluating the indexed random walk once per moving-average sample repeated its
    // expensive bridge calculation for every Bar. Reuse each Close within this request while
    // retaining the same ascending sum order, so overlapping requests stay byte-identical.
    let closes = (history_start..range.end).map(close).collect::<Vec<_>>();
    let first_current =
        usize::try_from(range.start - history_start).expect("the fixture lookback fits usize");

    range
        .enumerate()
        .map(|(offset, index)| {
            let current = first_current + offset;
            let average_start = current + 1 - average_period;
            let moving_average =
                closes[average_start..=current].iter().sum::<f64>() / average_period as f64;
            let (open, high, low, close) =
                candle_from_prices(index, closes[current - 1], closes[current]);
            MarketBar {
                logical_index: index,
                open,
                high,
                low,
                close,
                moving_average,
            }
        })
        .collect()
}

#[cfg(test)]
fn candle(index: i64) -> (f64, f64, f64, f64) {
    candle_from_prices(index, close(index - 1), close(index))
}

fn candle_from_prices(index: i64, open: f64, close: f64) -> (f64, f64, f64, f64) {
    let body = (close - open).abs();
    let regime = walk().volatility_regime(index);
    let upper_sample = deterministic_unit_sample(index, 0xA076_1D64_78BD_642F);
    let lower_sample = deterministic_unit_sample(index, 0xE703_7ED1_A0B4_28DB);
    let upper_wick = (0.10 + 0.38 * upper_sample) * regime
        + body * (0.04 + 0.12 * upper_sample)
        + tail_wick(index, 0x8EBC_6AF0_9C88_C6E3, 0.9);
    let lower_wick = (0.10 + 0.34 * lower_sample) * regime
        + body * (0.04 + 0.12 * lower_sample)
        + tail_wick(index, 0x5899_65CC_7537_4CC3, 1.1);
    (
        open,
        open.max(close) + upper_wick,
        open.min(close) - lower_wick,
        close,
    )
}

#[cfg(test)]
fn moving_average(index: i64, period: i64) -> f64 {
    (index - period + 1..=index).map(close).sum::<f64>() / period as f64
}

fn close(index: i64) -> f64 {
    REFERENCE_PRICE * walk().log_offset(index).exp()
}

fn walk() -> IndexedLogWalk {
    IndexedLogWalk::new(PRICE_SEED, BAR_VOLATILITY, ANCHOR_SCALE)
}

fn tail_wick(index: i64, salt: u64, scale: f64) -> f64 {
    let sample = deterministic_unit_sample(index, salt);
    if sample > 0.985 {
        scale * (0.65 + (sample - 0.985) / 0.015 * 0.7)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_matches_the_indexed_reference_exactly() {
        let range = 42_000..42_128;
        let values = generate_window(range.clone(), 20);

        for (index, value) in range.zip(values) {
            assert_eq!(value.logical_index, index);
            assert_eq!(
                (value.open, value.high, value.low, value.close),
                candle(index)
            );
            assert_eq!(value.moving_average, moving_average(index, 20));
        }
    }

    #[test]
    fn overlapping_windows_are_byte_identical() {
        let left = generate_window(42_000..43_000, 20);
        let right = generate_window(42_500..43_500, 20);

        assert_eq!(&left[500..], &right[..500]);
    }

    #[test]
    fn empty_and_single_period_ranges_are_supported() {
        assert!(generate_window(7..7, 20).is_empty());
        let value = generate_window(7..8, 1)[0];
        assert_eq!((value.open, value.high, value.low, value.close), candle(7));
        assert_eq!(value.moving_average, value.close);
    }
}
