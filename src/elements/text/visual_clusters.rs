//! Logical grapheme ranges and their occupied visual intervals from already-shaped glyphs.
use cosmic_text::{LayoutGlyph, LayoutRun};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub(super) struct Cluster {
    pub start: usize,
    pub end: usize,
    pub left: f32,
    pub right: f32,
}
pub(super) fn clusters(run: &LayoutRun<'_>) -> Vec<Cluster> {
    let mut boundaries: Vec<_> = run.text.grapheme_indices(true).map(|(i, _)| i).collect();
    boundaries.push(run.text.len());
    let mut clusters: Vec<_> = run
        .glyphs
        .iter()
        .map(|glyph| {
            let start = boundaries[boundaries
                .partition_point(|b| *b <= glyph.start)
                .saturating_sub(1)];
            let end = boundaries[boundaries
                .partition_point(|b| *b < glyph.end)
                .min(boundaries.len() - 1)];
            Cluster {
                start,
                end,
                left: glyph.x.min(glyph.x + glyph.w),
                right: glyph.x.max(glyph.x + glyph.w),
            }
        })
        .collect();
    clusters.sort_unstable_by_key(|c| (c.start, c.end));
    let mut result: Vec<Cluster> = Vec::new();
    for c in clusters {
        if let Some(previous) = result.last_mut()
            && c.start < previous.end
        {
            previous.end = previous.end.max(c.end);
            previous.left = previous.left.min(c.left);
            previous.right = previous.right.max(c.right);
        } else {
            result.push(c);
        }
    }
    result
}

pub(super) fn ranges(clusters: Vec<Cluster>) -> Vec<Range<usize>> {
    let mut kept: Vec<Range<usize>> = Vec::new();
    for cluster in clusters {
        if let Some(previous) = kept.last_mut()
            && previous.end == cluster.start
        {
            previous.end = cluster.end;
        } else {
            kept.push(cluster.start..cluster.end);
        }
    }
    kept
}

pub(super) fn includes(kept: &[Range<usize>], glyph: &LayoutGlyph) -> bool {
    let index = kept.partition_point(|range| range.end <= glyph.start);
    kept.get(index)
        .is_some_and(|range| range.start <= glyph.start && range.end >= glyph.end)
}
