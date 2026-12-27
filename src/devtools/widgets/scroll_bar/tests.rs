use super::*;

#[test]
fn color_fade_preserves_rgb_and_multiplies_existing_alpha() {
    let color = Color::rgba(112, 121, 137, 0.65);
    let faded = color_with_progress(color, 0.5).unwrap();

    assert_eq!((faded.r, faded.g, faded.b), (color.r, color.g, color.b));
    assert_eq!(faded.a, (color.a as f32 * 0.5).round() as u8);
}

#[test]
fn visible_color_tracks_palette_and_progress_independently() {
    gfx_ui::testing::with_build_context(|ctx| {
        let base = DerivedCell::new(Color::rgb(20, 40, 60));
        let progress = StateCell::new(0.0);
        let output = CheckedDerivedCell::new(Color::TRANSPARENT, ctx.error_reporter());
        bind_visible_color(&output, &base, &progress);

        progress.set(0.5);
        assert_eq!(output.get_val().a, 128);
        let themed = Color::rgba(80, 100, 120, 0.5);
        base.set(themed);
        assert_eq!(output.get_val(), color_with_progress(themed, 0.5).unwrap());
    });
}

#[test]
fn track_uses_the_same_visibility_progress_as_the_thumb_and_endpoints() {
    gfx_ui::testing::with_build_context(|ctx| {
        let mut visual = ScrollBarVisual::new(ctx);
        let track = Color::rgba(30, 40, 50, 0.8);
        visual.set_track_color(track);
        visual.apply_visibility(ScrollBarVisibility::OnHover {
            transition: MotionPolicy::Instant,
            show_delay: None,
            hide_delay: None,
        });
        assert_eq!(visual.track_color.get_val().a, 0);

        visual.progress.set(0.5);
        assert_eq!(
            visual.track_color.get_val(),
            color_with_progress(track, 0.5).unwrap()
        );
    });
}

#[test]
fn invalid_scrollbar_geometry_is_rejected_without_repair() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        for style in [
            ScrollBarStyle {
                resting_thickness: invalid,
                ..ScrollBarStyle::default()
            },
            ScrollBarStyle {
                hover_thickness: invalid,
                ..ScrollBarStyle::default()
            },
            ScrollBarStyle {
                hit_thickness: invalid,
                ..ScrollBarStyle::default()
            },
            ScrollBarStyle {
                min_thumb: invalid,
                ..ScrollBarStyle::default()
            },
            ScrollBarStyle {
                border_radius: invalid,
                ..ScrollBarStyle::default()
            },
        ] {
            assert!(style.validate().is_err());
        }
    }
    assert!(
        ScrollBarStyle {
            resting_thickness: 8.0,
            ..ScrollBarStyle::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        ScrollBarStyle {
            hit_thickness: 2.0,
            ..ScrollBarStyle::default()
        }
        .validate()
        .is_err()
    );
    assert_eq!(
        ScrollBarStyle::default().validate().unwrap(),
        ScrollBarStyle::default()
    );
}

#[test]
fn failed_visibility_and_thickness_samples_recover_without_substitute_values() {
    gfx_ui::testing::with_build_context(|ctx| {
        let mut visual = ScrollBarVisual::new(ctx);
        visual.apply_thickness(ScrollBarStyle::default().validate().unwrap());
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            visual.progress.set(invalid);
            assert!(visual.color.check().is_err());
            assert!(visual.track_color.check().is_err());
            visual.progress.set(1.0);
            assert!(visual.color.check().is_ok());
            assert!(visual.track_color.check().is_ok());
            visual.expansion_progress.set(invalid);
            assert!(visual.paint_thickness.check().is_err());
            visual.expansion_progress.set(0.0);
            assert!(visual.paint_thickness.check().is_ok());
        }
    });
}

#[test]
fn scrollbar_keeps_pixel_fitting_during_thickness_and_opacity_motion() {
    gfx_ui::testing::with_build_context(|ctx| {
        let mut visual = ScrollBarVisual::new(ctx);
        let mut bar = gfx_ui::elements::ScrollBarY::build(ctx).unwrap();
        visual.apply_style(
            bar.as_mut(),
            ScrollBarStyle {
                hover_thickness: 10.0,
                hit_thickness: 10.0,
                ..Default::default()
            },
        );
        for progress in [0.0, 0.25, 1.0, 0.75, 0.0] {
            visual.expansion_progress.set(progress);
            assert!(bar.thumb.get_base().pixel_snap_scope_enabled());
            assert!(bar.background.get_base().pixel_snap_scope_enabled());
        }
        visual.progress.set(0.5);
        assert!(bar.thumb.get_base().pixel_snap_scope_enabled());
        assert!(bar.background.get_base().pixel_snap_scope_enabled());
    });
}

#[test]
fn paint_thickness_interpolates_without_overshooting_its_endpoints() {
    assert_eq!(thickness_at_progress(3.0, 8.0, 0.0).unwrap(), 3.0);
    assert_eq!(thickness_at_progress(3.0, 8.0, 0.5).unwrap(), 5.5);
    assert_eq!(thickness_at_progress(3.0, 8.0, 1.0).unwrap(), 8.0);
    assert_eq!(thickness_at_progress(3.0, 8.0, -1.0).unwrap(), 3.0);
    assert_eq!(thickness_at_progress(3.0, 8.0, 2.0).unwrap(), 8.0);
    assert_eq!(thickness_at_progress(0.0, f32::MAX, 1.0).unwrap(), f32::MAX);
}

#[test]
fn visibility_policy_sets_the_correct_resting_paint_endpoint() {
    gfx_ui::testing::with_build_context(|ctx| {
        let mut visual = ScrollBarVisual::new(ctx);
        visual.apply_visibility(ScrollBarVisibility::OnHover {
            transition: MotionPolicy::Instant,
            show_delay: None,
            hide_delay: None,
        });
        assert_eq!(visual.progress.get_val(), 0.0);

        visual.apply_visibility(ScrollBarVisibility::Always);
        assert_eq!(visual.progress.get_val(), 1.0);
    });
}

#[test]
fn wheel_motion_is_not_started_for_a_hidden_non_overflowing_thumb() {
    assert!(!has_scroll_activity(0.0, 1.0).unwrap());
    assert!(!has_scroll_activity(1.0, 0.0).unwrap());
    assert!(has_scroll_activity(1.0, -1.0).unwrap());
    assert!(has_scroll_activity(f32::MAX, f32::MAX).unwrap());
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(has_scroll_activity(1.0, invalid).is_err());
        assert!(has_scroll_activity(0.0, invalid).is_err());
    }
}
