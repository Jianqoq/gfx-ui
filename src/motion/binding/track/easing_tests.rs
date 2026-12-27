use super::*;

#[test]
fn native_motion_track_keeps_gradient_geometry_in_f64_until_commit() {
    let gradient = |x| crate::Brush::Linear {
        stops: crate::utils::gradient::GradientStops {
            stops: vec![
                crate::utils::gradient::ColorStop {
                    position: 0.0,
                    color: crate::Color::BLACK,
                },
                crate::utils::gradient::ColorStop {
                    position: 1.0,
                    color: crate::Color::WHITE,
                },
            ],
        },
        p0: [x, 0.0],
        p1: [10.0, 0.0],
    };
    for (ease, time) in [
        (Ease::Linear, Duration::from_micros(500_001)),
        (Ease::BackOut, Duration::from_millis(500)),
    ] {
        let mut track = Binding::new(ElementId::new(1), Duration::from_secs(1))
            .with_easing(ease)
            .with_brush(BrushTrack::new(
                [
                    BrushKeyframe {
                        time: 0.0,
                        brush: gradient(-1.0).into(),
                    },
                    BrushKeyframe {
                        time: 1.0,
                        brush: gradient(1.0).into(),
                    },
                ],
                Box::new(|_| {}),
            ));
        track.configure(track.epoch);
        track.playback.as_mut().unwrap().play(0.0).unwrap();
        let instant = track.epoch + time;
        track.update_at(instant).unwrap();
        let brush = track.brush_animation.as_ref().unwrap().current_brush();
        let crate::Brush::Linear { p0, .. } = &*brush.get() else {
            panic!("gradient topology");
        };
        let progress = ease.sample((instant - track.epoch).as_secs_f64()).unwrap();
        assert_eq!(
            p0[0],
            gfx_motion::interpolate::mix_number(-1.0, 1.0, progress) as f32
        );
    }
}

// Brush animation must use the same squared-channel color mixer as Motion, independently
// of the renderer's explicit premultiplied paint interpolation API.
#[test]
fn native_motion_track_uses_motion_color_mixing() {
    let mut track = Binding::new(ElementId::new(1), Duration::from_secs(1))
        .with_easing(Ease::Linear)
        .with_brush(BrushTrack::new(
            [
                BrushKeyframe {
                    time: 0.0,
                    brush: crate::Brush::Solid(crate::Color::BLACK).into(),
                },
                BrushKeyframe {
                    time: 1.0,
                    brush: crate::Brush::Solid(crate::Color::WHITE).into(),
                },
            ],
            Box::new(|_| {}),
        ));
    let start = Instant::now();
    track.epoch = start;
    track.configure(start);
    track.playback.as_mut().unwrap().play(0.0).unwrap();
    track.update_at(start + Duration::from_millis(500)).unwrap();
    assert_eq!(
        *track
            .brush_animation
            .as_ref()
            .unwrap()
            .current_brush()
            .get(),
        crate::Brush::Solid(crate::Color::rgb(180, 180, 180))
    );
}
fn motion_track(ease: Ease, frames: &[(f64, f32)]) -> Binding {
    let mut track = Binding::new(ElementId::new(1), Duration::from_secs(1))
        .with_easing(ease)
        .with_property(NumberTrack::new(
            frames.iter().map(|&(time, value)| Keyframe {
                time,
                value: value.into(),
            }),
            Box::new(|_| {}),
        ));
    let start = Instant::now();
    track.epoch = start;
    track.configure(start);
    track.playback.as_mut().unwrap().play(0.0).unwrap();
    track
}
#[test]
fn native_motion_track_retains_f64_progress_until_the_property_commit() {
    let mut track = motion_track(Ease::Linear, &[(0.0, -1.0), (1.0, 1.0)]);
    let time = track.epoch + Duration::from_micros(500_001);
    let expected =
        gfx_motion::interpolate::mix_number(-1.0, 1.0, (time - track.epoch).as_secs_f64()) as f32;
    track.update_at(time).unwrap();
    let actual = track
        .property_animation
        .as_ref()
        .unwrap()
        .current_value()
        .get();
    assert!(
        (actual - expected).abs() < expected.abs() * 1e-5,
        "{actual} != {expected}"
    );
}
#[test]
fn native_motion_track_eases_each_keyframe_segment_without_retiming_the_offsets() {
    let mut track = motion_track(Ease::EaseIn, &[(0.0, 0.0), (0.5, 10.0), (1.0, 0.0)]);
    track
        .update_at(track.epoch + Duration::from_millis(500))
        .unwrap();
    assert_eq!(
        track
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        10.0
    );
}
#[test]
fn native_motion_track_preserves_upstream_easing_overshoot_inside_a_segment() {
    let mut track = motion_track(Ease::BackOut, &[(0.0, 0.0), (1.0, 10.0)]);
    track
        .update_at(track.epoch + Duration::from_millis(500))
        .unwrap();
    let actual = track
        .property_animation
        .as_ref()
        .unwrap()
        .current_value()
        .get();
    let expected = (10.0 * Ease::BackOut.sample(0.5).unwrap()) as f32;
    assert_eq!(actual, expected);
    assert!(actual > 10.0);
}
#[test]
fn native_motion_track_rejects_unrepresentable_native_output_before_committing_time() {
    let mut track = motion_track(Ease::Custom(|_| 1e100), &[(0.0, 0.0), (1.0, 10.0)]);
    assert!(
        track
            .update_at(track.epoch + Duration::from_millis(500))
            .is_err()
    );
    assert_eq!(
        track
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        0.0
    );
    assert_eq!(track.playback.as_ref().unwrap().current().value, 0.0);
}
fn binding(ease: Ease) -> Binding {
    let mut binding = Binding::new(ElementId::new(1), Duration::from_secs(1))
        .with_easing(ease)
        .with_property(NumberTrack::new(
            [
                Keyframe {
                    time: 0.0,
                    value: 0.0.into(),
                },
                Keyframe {
                    time: 1.0,
                    value: 1.0.into(),
                },
            ],
            Box::new(|_| {}),
        ));
    let start = Instant::now();
    binding.epoch = start;
    binding.configure(start);
    binding.playback.as_mut().unwrap().play(0.0).unwrap();
    binding
}
#[test]
fn native_bindings_sample_pinned_motion_ease_definitions_without_a_separate_function_path() {
    for ease in [Ease::EaseIn, Ease::EaseOut, Ease::EaseInOut] {
        let mut binding = binding(ease);
        let start = binding.epoch;
        binding
            .update_at(start + Duration::from_millis(250))
            .unwrap();
        let expected = ease.sample(0.25).unwrap() as f32;
        assert_eq!(
            binding
                .property_animation
                .as_ref()
                .unwrap()
                .current_value()
                .get(),
            expected
        );
    }
    assert_eq!(
        Binding::new(ElementId::new(1), Duration::from_secs(1)).easing,
        Ease::EaseInOut
    );
}
#[test]
fn invalid_motion_easing_keeps_both_output_and_playback_uncommitted() {
    let mut binding = binding(Ease::Custom(|_| f64::NAN));
    let start = binding.epoch;
    assert!(
        binding
            .update_at(start + Duration::from_millis(250))
            .is_err()
    );
    assert_eq!(
        binding
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        0.0
    );
    assert_eq!(binding.playback.as_ref().unwrap().current().value, 0.0);
}
