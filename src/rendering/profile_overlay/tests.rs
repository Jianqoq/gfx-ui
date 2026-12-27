use super::*;
use tileink::{Bounds, FullRedrawReason, IncrementalOutputMode};

#[test]
fn disabled_native_diagnostics_have_no_snapshot_even_after_a_statistics_update() {
    let mut overlay = ProfileOverlayState::new(false, "native/Metal", "GPU");
    assert!(overlay.snapshot().is_none());
    overlay.update_incremental_stats(&IncrementalRenderStats::default());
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
    overlay.update_incremental_stats(&stats);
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
    overlay.update_incremental_stats(&stats);
    assert_eq!(
        overlay.snapshot().unwrap().header_lines().len(),
        count,
        "each frame must replace its metrics rather than accumulate them"
    );
}
