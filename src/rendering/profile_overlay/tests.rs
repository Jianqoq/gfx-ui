use super::*;
use std::time::Duration;
use tileink::{Bounds, FullRedrawReason, IncrementalOutputMode};

fn frame(stats: IncrementalRenderStats) -> FrameProfile {
    FrameProfile {
        materialization: Duration::from_micros(11),
        preparation: Duration::from_micros(22),
        encoding: Duration::from_micros(33),
        submission: Duration::from_micros(44),
        stats,
    }
}

#[test]
fn timings_and_scroll_copy_follow_only_the_current_submission() {
    let mut overlay = ProfileOverlayState::new(true, "native/DX12", "GPU");
    let mut sample = frame(IncrementalRenderStats::default());
    sample.stats.scroll_reuse = Some(tileink::ScrollReuse {
        source: [4, 0],
        destination: [0, 0],
        extent: [124, 72],
    });
    overlay.update_frame(&sample);
    let lines = overlay.snapshot().unwrap().header_lines();
    assert!(
        lines
            .iter()
            .any(|s| s == "Tileink CPU 110 us: scene 11, prepare 22, encode 33, submit 44")
    );
    assert!(lines.iter().any(|s| s == "scroll copy: 124x72 px"));
    sample.stats.scroll_reuse = None;
    overlay.update_frame(&sample);
    assert!(
        !overlay
            .snapshot()
            .unwrap()
            .header_lines()
            .iter()
            .any(|s| s.contains("scroll copy"))
    );
}

#[test]
fn disabled_native_diagnostics_have_no_snapshot_even_after_a_statistics_update() {
    let mut overlay = ProfileOverlayState::new(false, "native/Metal", "GPU");
    assert!(overlay.snapshot().is_none());
    overlay.update_frame(&frame(IncrementalRenderStats::default()));
    assert!(overlay.snapshot().is_none());
}

#[test]
fn native_diagnostics_report_only_available_backend_information() {
    let overlay = ProfileOverlayState::new(true, "native/Vulkan", "GPU");
    assert_eq!(
        overlay.snapshot().unwrap().header_lines(),
        ["backend: native/Vulkan (GPU)", "offscreen blit: yes"]
    );
}

#[test]
fn incremental_diagnostics_preserve_native_info_and_include_actual_tiles_output_and_work() {
    let stats = IncrementalRenderStats {
        full_redraw: true,
        full_redraw_reason: Some(FullRedrawReason::SurfaceChanged),
        dirty_tiles: 2,
        total_tiles: 48,
        tiles_width: 8,
        tiles_height: 6,
        dirty_ratio: 2.0 / 48.0,
        changed_tiles: 2,
        changed_ratio: 2.0 / 48.0,
        output_mode: IncrementalOutputMode::ExternalHistory,
        active_tiles: vec![0, 47],
        active_tile_bounds: vec![Bounds::new(0, 0, 16, 16), Bounds::new(112, 80, 128, 96)],
        rerendered_offscreen_surfaces: 1,
        rerendered_offscreen_tiles: 8,
        draw_batches: 3,
        root_draw_batches: 2,
        queue_submissions: 2,
        chunks_rebuilt: 7,
        plan_fragments_rebuilt: 4,
        cpu_copied_bytes: 128,
        gpu_uploaded_bytes: 64,
        ..Default::default()
    };
    let mut overlay = ProfileOverlayState::new(true, "native/Metal", "GPU");
    let info = overlay.snapshot().unwrap().header_lines().to_vec();
    let sample = frame(stats);
    overlay.update_frame(&sample);
    let lines = overlay.snapshot().unwrap().header_lines();
    assert_eq!(&lines[..NATIVE_INFO_LINES], info);
    assert!(lines.iter().any(|line| line.contains("ExternalHistory")));
    assert!(lines.iter().any(|line| line.contains("SurfaceChanged")));
    assert!(lines.iter().any(|line| line.contains("active ids: 0,47")));
    assert!(lines.iter().any(|line| line.contains("112,80")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("chunks 7, plan fragments 4"))
    );
    assert!(lines.iter().any(|line| line.contains("batches 2/3 root")));
    assert!(lines.iter().any(|line| line.contains("submissions 2")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("CPU 128 B, GPU 64 B"))
    );
    let count = lines.len();
    overlay.update_frame(&sample);
    assert_eq!(
        overlay.snapshot().unwrap().header_lines().len(),
        count,
        "each frame must replace its metrics rather than accumulate them"
    );
}
