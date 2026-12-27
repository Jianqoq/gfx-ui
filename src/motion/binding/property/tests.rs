use super::*;
use crate::{
    Color,
    utils::gradient::{ColorStop, GradientStops},
};

#[test]
fn custom_brush_interpolation_cannot_hide_malformed_reactive_endpoints() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn mixer(
        _: &Brush,
        _: &Brush,
        _: f64,
    ) -> Result<Brush, crate::utils::brush::BrushInterpolationError> {
        CALLS.fetch_add(1, Ordering::Relaxed);
        Ok(Brush::Solid(Color::RED))
    }
    let end = crate::var::State::new(Brush::Solid(Color::WHITE));
    let mut track = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: (&end).into(),
            },
        ],
        Box::new(|_| {}),
    )
    .with_interpolator(mixer);
    end.set(Brush::Linear {
        p0: [f32::NAN, 0.0],
        p1: [1.0, 0.0],
        stops: GradientStops { stops: vec![] },
    });
    assert!(track.update(0.5).is_err());
    assert_eq!(*track.current_brush().get(), Brush::Solid(Color::BLACK));
    assert_eq!(
        CALLS.load(Ordering::Relaxed),
        0,
        "invalid input must be rejected before user interpolation"
    );
}

#[test]
fn explicitly_selected_component_color_mixer_survives_retargeting() {
    fn specified_color_space(
        _: &Brush,
        _: &Brush,
        p: f64,
    ) -> Result<Brush, crate::utils::brush::BrushInterpolationError> {
        Ok(Brush::Solid(Color::rgb((p * 255.0).round() as u8, 0, 255)))
    }
    let frames = || {
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(Color::WHITE).into(),
            },
        ]
    };
    let mut track =
        BrushTrack::new(frames(), Box::new(|_| {})).with_interpolator(specified_color_space);
    track.update(0.5).unwrap();
    assert_eq!(
        *track.current_brush().get(),
        Brush::Solid(Color::rgb(128, 0, 255))
    );
    assert!(track.replace_keyframes(frames()));
    track.update(0.25).unwrap();
    assert_eq!(
        *track.current_brush().get(),
        Brush::Solid(Color::rgb(64, 0, 255))
    );
}

#[test]
fn invalid_custom_brush_output_is_not_published() {
    fn invalid(
        _: &Brush,
        _: &Brush,
        _: f64,
    ) -> Result<Brush, crate::utils::brush::BrushInterpolationError> {
        Ok(Brush::Linear {
            p0: [f32::NAN, 0.0],
            p1: [1.0, 0.0],
            stops: GradientStops { stops: vec![] },
        })
    }
    let mut track = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(Color::WHITE).into(),
            },
        ],
        Box::new(|_| {}),
    )
    .with_interpolator(invalid);
    assert!(track.update(0.5).is_err());
    assert_eq!(*track.current_brush().get(), Brush::Solid(Color::BLACK));
}

#[test]
fn brush_animation_interpolates_gradients_without_losing_topology() {
    let gradient = |start, end| Brush::Linear {
        stops: GradientStops {
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: start,
                },
                ColorStop {
                    position: 1.0,
                    color: end,
                },
            ],
        },
        p0: [0.0, 0.0],
        p1: [1.0, 0.0],
    };
    let mut animation = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: gradient(Color::BLACK, Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: gradient(Color::WHITE, Color::WHITE).into(),
            },
        ],
        Box::new(|_| {}),
    );

    animation.update(0.5).unwrap();

    let current = animation.current_brush();
    let Brush::Linear { stops, .. } = &*current.get() else {
        panic!("the animated brush must preserve its gradient variant");
    };
    assert_eq!(stops.stops[0].color, Color::rgb(180, 180, 180));
}

// Regression: sampled property values used to replace `current` with a fresh cell every
// frame, leaving any handle already returned to an element permanently stale.
#[test]
fn property_animation_keeps_one_live_current_variable() {
    let mut animation = NumberTrack::new(
        [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 10.0.into(),
            },
        ],
        Box::new(|_| {}),
    );
    let current = animation.current_value();

    animation.update(0.5).unwrap();

    assert_eq!(current.get(), 5.0);
}

// Regression: invalid property retargets replaced the live track and later indexed an empty
// vector or interpolated NaN on the animation frame.
#[test]
fn invalid_property_retarget_preserves_the_live_track() {
    let original = [
        Keyframe {
            time: 0.0,
            value: 1.0.into(),
        },
        Keyframe {
            time: 1.0,
            value: 3.0.into(),
        },
    ];
    let mut animation = NumberTrack::new(original, Box::new(|_| {}));

    assert!(!animation.replace_keyframes([Keyframe {
        time: f64::NAN,
        value: 9.0.into(),
    }]));
    assert!(!animation.replace_keyframes([
        Keyframe {
            time: 1.0,
            value: 3.0.into(),
        },
        Keyframe {
            time: 0.0,
            value: 1.0.into(),
        },
    ]));
    animation.update(0.5).unwrap();

    assert_eq!(animation.current_value().get(), 2.0);
    assert_eq!(animation.keyframes.len(), 2);
}

#[test]
fn reactive_property_keyframe_cannot_publish_non_finite_output() {
    let end = crate::var::StateCell::new(10.0);
    let mut animation = NumberTrack::new(
        [
            Keyframe {
                time: 0.0,
                value: 2.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: (&end).into(),
            },
        ],
        Box::new(|_| {}),
    );
    end.set(f32::NAN);

    assert!(animation.update(1.0).is_err());

    assert_eq!(animation.current_value().get(), 2.0);
}

#[test]
fn non_finite_easing_sample_reports_failure_without_publishing_a_substitute() {
    let mut animation = NumberTrack::new(
        [
            Keyframe {
                time: 0.0,
                value: 4.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 8.0.into(),
            },
        ],
        Box::new(|_| {}),
    );

    assert!(animation.update(f64::NAN).is_err());

    assert_eq!(animation.current_value().get(), 4.0);
}

// Convex interpolation must not overflow just because the f32 endpoint difference does.
#[test]
fn finite_property_extremes_keep_a_finite_convex_sample() {
    let mut animation = NumberTrack::new(
        [
            Keyframe {
                time: 0.0,
                value: (-f32::MAX).into(),
            },
            Keyframe {
                time: 1.0,
                value: f32::MAX.into(),
            },
        ],
        Box::new(|_| {}),
    );
    animation.update(0.25).unwrap();
    assert_eq!(animation.current_value().get(), -f32::MAX * 0.5);
}

// Regression: replacing `current` with a new Variable every frame left previously returned
// handles stale and allocated a new shared cell for every animation sample.
#[test]
fn brush_animation_keeps_one_live_current_variable() {
    let mut animation = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(Color::WHITE).into(),
            },
        ],
        Box::new(|_| {}),
    );
    let current = animation.current_brush();

    animation.update(0.5).unwrap();

    assert_eq!(*current.get(), Brush::Solid(Color::rgb(180, 180, 180)));
}

// Reactive keyframe values may change after construction. A topology change is not
// interpolatable, but it must remain a discrete transition rather than panic the UI thread.
#[test]
fn reactive_brush_topology_changes_are_discrete() {
    let end = crate::var::State::new(Brush::Solid(Color::WHITE));
    let mut animation = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: (&end).into(),
            },
        ],
        Box::new(|_| {}),
    );
    let changed = Brush::FourCorner {
        top_left: Color::RED,
        top_right: Color::WHITE,
        bottom_right: Color::BLACK,
        bottom_left: Color::BLUE,
    };
    end.set(changed.clone());

    animation.update(0.5).unwrap();
    assert_eq!(*animation.current_brush().get(), Brush::Solid(Color::BLACK));
    animation.update(1.0).unwrap();
    assert_eq!(*animation.current_brush().get(), changed);
}

#[test]
fn invalid_runtime_brush_geometry_is_rejected_before_sampling() {
    let stops = GradientStops {
        stops: vec![
            ColorStop {
                position: 0.0,
                color: Color::BLACK,
            },
            ColorStop {
                position: 1.0,
                color: Color::WHITE,
            },
        ],
    };
    let invalid = Brush::Linear {
        stops,
        p0: [0.0, 0.0],
        p1: [f32::NAN, 1.0],
    };
    assert!(!valid_brush_keyframes(&[
        BrushKeyframe {
            time: 0.0,
            brush: invalid.clone().into(),
        },
        BrushKeyframe {
            time: 1.0,
            brush: invalid.into(),
        },
    ]));
}

#[test]
#[should_panic(expected = "complete finite track with compatible topologies")]
fn brush_animation_rejects_incompatible_keyframes() {
    BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::FourCorner {
                    top_left: Color::WHITE,
                    top_right: Color::WHITE,
                    bottom_right: Color::WHITE,
                    bottom_left: Color::WHITE,
                }
                .into(),
            },
        ],
        Box::new(|_| {}),
    );
}

#[test]
fn validated_track_boundaries_sample_the_adjacent_segment() {
    let mut animation = NumberTrack::new(
        [(0.0, 0.0), (0.25, 10.0), (0.75, -10.0), (1.0, 20.0)].map(|(time, value)| Keyframe {
            time,
            value: value.into(),
        }),
        Box::new(|_| {}),
    );
    for (progress, value) in [
        (0.0, 0.0),
        (0.125, 5.0),
        (0.25, 10.0),
        (0.5, 0.0),
        (0.75, -10.0),
        (0.875, 5.0),
        (1.0, 20.0),
    ] {
        animation.update(progress).unwrap();
        assert_eq!(animation.current_value().get(), value);
    }
}

#[test]
fn shortest_positive_track_segment_keeps_both_exact_endpoints() {
    let tiny = f64::from_bits(1);
    let mut animation = NumberTrack::new(
        [(0.0, 1.0), (tiny, 2.0), (1.0, 3.0)].map(|(time, value)| Keyframe {
            time,
            value: value.into(),
        }),
        Box::new(|_| {}),
    );
    animation.update(0.0).unwrap();
    assert_eq!(animation.current_value().get(), 1.0);
    animation.update(tiny).unwrap();
    assert_eq!(animation.current_value().get(), 2.0);
}
