//! Diagnostics use the submitted frame's CPU measurements without a GPU wait.
use super::backend::{FrameProfile, IncrementalRenderStats};

const NATIVE_INFO_LINES: usize = 2;

pub(crate) struct ProfileOverlayState {
    snapshot: Option<ProfileOverlaySnapshot>,
}

impl ProfileOverlayState {
    pub(crate) fn new(enabled: bool, backend: &str, adapter: &str) -> Self {
        Self {
            snapshot: enabled.then(|| ProfileOverlaySnapshot {
                header_lines: vec![
                    format!("backend: {backend} ({adapter})"),
                    String::from("offscreen blit: yes"),
                ],
            }),
        }
    }

    pub(crate) fn snapshot(&self) -> Option<&ProfileOverlaySnapshot> {
        self.snapshot.as_ref()
    }

    pub(crate) fn update_frame(&mut self, frame: &FrameProfile) {
        if let Some(snapshot) = &mut self.snapshot {
            // Native information is immutable. Reuse it and the line-vector allocation while
            // replacing current metrics, rather than cloning the adapter header every frame.
            snapshot.header_lines.truncate(NATIVE_INFO_LINES);
            snapshot.header_lines.push(format!(
                "Tileink CPU {} us: scene {}, prepare {}, encode {}, submit {}",
                frame.cpu_time().as_micros(),
                frame.materialization.as_micros(),
                frame.preparation.as_micros(),
                frame.encoding.as_micros(),
                frame.submission.as_micros(),
            ));
            let stats = &frame.stats;
            if let Some(copy) = stats.scroll_reuse {
                let [width, height] = copy.extent;
                snapshot
                    .header_lines
                    .push(format!("scroll copy: {width}x{height} px"));
            }
            snapshot
                .header_lines
                .extend(incremental_diagnostic_lines(stats));
        }
    }
}

pub(crate) struct ProfileOverlaySnapshot {
    header_lines: Vec<String>,
}

impl ProfileOverlaySnapshot {
    pub(crate) fn header_lines(&self) -> &[String] {
        &self.header_lines
    }
}

fn incremental_diagnostic_lines(stats: &IncrementalRenderStats) -> Vec<String> {
    let reason = stats
        .full_redraw_reason
        .map_or_else(|| String::from("none"), |reason| format!("{reason:?}"));
    vec![
        format!(
            "output: {:?}, full: {reason}, history_copy: {}",
            stats.output_mode,
            yes_no(stats.history_copied_to_output)
        ),
        format!(
            "tiles: {}/{} ({:.1}%), changed: {} ({:.1}%), grid: {}x{}",
            stats.dirty_tiles,
            stats.total_tiles,
            stats.dirty_ratio * 100.0,
            stats.changed_tiles,
            stats.changed_ratio * 100.0,
            stats.tiles_width,
            stats.tiles_height
        ),
        format!("active ids: {}", active_tile_ids(stats)),
        format!("active regions px: {}", active_tile_regions(stats)),
        format!(
            "offscreen: reuse {}, redraw {} surfaces / {} tiles",
            stats.reused_offscreen_surfaces,
            stats.rerendered_offscreen_surfaces,
            stats.rerendered_offscreen_tiles
        ),
        format!(
            "work: batches {}/{} root, submissions {}, chunks {}, plan fragments {}",
            stats.root_draw_batches,
            stats.draw_batches,
            stats.queue_submissions,
            stats.chunks_rebuilt,
            stats.plan_fragments_rebuilt
        ),
        format!(
            "scene: {} retained nodes, materialized reuse: {}, full sync: {}",
            stats.retained_nodes,
            yes_no(stats.materialized_scene_reused),
            yes_no(stats.full_scene_sync)
        ),
        format!(
            "transfer: CPU {} B, GPU {} B",
            stats.cpu_copied_bytes, stats.gpu_uploaded_bytes
        ),
    ]
}

fn active_tile_ids(stats: &IncrementalRenderStats) -> String {
    const LIMIT: usize = 12;
    if stats.active_tiles.is_empty() {
        return String::from("none");
    }
    let mut text = stats
        .active_tiles
        .iter()
        .take(LIMIT)
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    if stats.active_tiles.len() > LIMIT {
        text.push_str(&format!(" +{}", stats.active_tiles.len() - LIMIT));
    }
    text
}

fn active_tile_regions(stats: &IncrementalRenderStats) -> String {
    const LIMIT: usize = 3;
    if stats.active_tile_bounds.is_empty() {
        return String::from("none");
    }
    let mut text = stats
        .active_tile_bounds
        .iter()
        .take(LIMIT)
        .map(|bounds| {
            format!(
                "({},{})-({},{})",
                bounds.x0, bounds.y0, bounds.x1, bounds.y1
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    if stats.active_tile_bounds.len() > LIMIT {
        text.push_str(&format!(" +{}", stats.active_tile_bounds.len() - LIMIT));
    }
    text
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[cfg(test)]
mod tests;
