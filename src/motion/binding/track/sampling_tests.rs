use super::*;
use crate::Brush;
use crate::{
    Color,
    motion::binding::property::{BrushKeyframe, BrushTrack, Keyframe, NumberTrack},
    var::{State, StateCell},
};
use std::{cell::Cell, rc::Rc};

#[test]
fn an_unstarted_animation_has_no_timeline_or_frame_work() {
    let mut animation = Binding::new(ElementId::new(1), Duration::from_millis(1));
    assert!(!animation.is_running());
    assert!(!animation.update().unwrap());
}

fn property(
    start: impl Into<crate::var::VariableCell<f32>>,
    callback: impl Fn(f32) + 'static,
) -> NumberTrack {
    NumberTrack::new(
        [
            Keyframe {
                time: 0.0,
                value: start.into(),
            },
            Keyframe {
                time: 1.0,
                value: 1.0.into(),
            },
        ],
        Box::new(callback),
    )
}

#[test]
fn repeat_keeps_the_sampled_output_and_callback_coherent_until_the_next_frame() {
    let callback_value = Rc::new(Cell::new(0.0));
    let observed = callback_value.clone();
    let mut animation = Binding::new(ElementId::new(1), Duration::from_millis(1))
        .with_property(property(0.0, move |value| observed.set(value)))
        .with_repeat(BindingRepeat::Repeat, None);
    animation.start();
    animation.seek(Duration::from_secs(1));
    assert!(!animation.update().unwrap());
    assert_eq!(
        animation
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        callback_value.get()
    );
}

#[test]
fn restart_never_publishes_an_unsampled_invalid_reactive_endpoint() {
    let start = StateCell::new(0.0);
    let mut animation = Binding::new(ElementId::new(1), Duration::from_millis(1))
        .with_property(property(&start, |_| {}));
    animation.start();
    animation.seek(Duration::from_secs(1));
    animation.update().unwrap();
    start.set(f32::NAN);
    animation.start_over();
    assert_eq!(
        animation
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        1.0
    );
    animation.start();
    assert!(animation.update().is_err());
    assert_eq!(
        animation
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        1.0
    );
}

#[test]
fn a_failed_brush_sample_does_not_partially_publish_the_number_track() {
    let end = State::new(Brush::Solid(Color::BLACK));
    let called = Rc::new(Cell::new(false));
    let callback = called.clone();
    let mut animation = Binding::new(ElementId::new(1), Duration::from_secs(1))
        .with_property(property(0.0, move |_| callback.set(true)))
        .with_brush(BrushTrack::new(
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
        ));
    end.set(Brush::image_path(""));
    animation.start();
    assert!(animation.update().is_err());
    assert!(!called.get());
    assert_eq!(
        animation
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        0.0
    );
}

#[test]
fn both_typed_outputs_are_committed_before_either_callback() {
    let end = Brush::Solid(Color::WHITE);
    let mut number = property(0.0, |_| {});
    let current_number = number.current_value();
    let brush = BrushTrack::new(
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: end.clone().into(),
            },
        ],
        Box::new(move |_| assert_eq!(current_number.get(), 1.0)),
    );
    let current_brush = brush.current_brush();
    number.call_back = Box::new(move |_| assert_eq!(*current_brush.get(), end));
    let mut animation = Binding::new(ElementId::new(1), Duration::from_secs(1))
        .with_property(number)
        .with_brush(brush);
    animation.seek(Duration::from_secs(1));
    animation.update().unwrap();
}

#[test]
fn reversing_an_infinite_native_binding_uses_its_finite_playhead() {
    let duration = Duration::from_secs(100);
    let mut animation = Binding::new(ElementId::new(1), duration)
        .with_property(property(0.0, |_| {}))
        .with_easing(Ease::Linear)
        .with_repeat(BindingRepeat::Repeat, None);
    animation.start();
    animation.seek(duration / 2);
    animation.backward();
    assert!(animation.is_rolling_back());
    let reverse_start = Instant::now();
    assert!(!animation.update_at(reverse_start + duration / 4).unwrap());
    let track = animation.property_animation.as_ref().unwrap();
    assert!((track.current_value().get() - 0.25).abs() < 0.01);
    assert!(animation.update_at(reverse_start + duration).unwrap());
    assert_eq!(animation.state(), BindingState::Completed);
    assert_eq!(
        animation
            .property_animation
            .as_ref()
            .unwrap()
            .current_value()
            .get(),
        0.0
    );

    let mut retarget = Binding::new(ElementId::new(1), duration)
        .with_property(property(0.0, |_| {}))
        .with_repeat(BindingRepeat::Repeat, None);
    assert!(retarget.backward_with_property_keyframes([
        Keyframe {
            time: 0.0,
            value: 2.0.into()
        },
        Keyframe {
            time: 1.0,
            value: 3.0.into()
        },
    ]));
    assert!(retarget.is_rolling_back());
    assert!((retarget.progress() - 1.0).abs() < 0.01);
}
