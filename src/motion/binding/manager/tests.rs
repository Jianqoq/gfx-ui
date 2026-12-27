use super::*;
use crate::motion::Ease;

#[test]
fn mutable_animation_edits_keep_scheduling_counts_in_sync() {
    let mut manager = MotionManager::new();
    let id = manager.insert_animation(Binding::new(ElementId::new(1), Duration::from_millis(10)));
    manager.get_mut(id).unwrap().start();
    assert!(manager.has_running_animations());
    manager.get_mut(id).unwrap().cancel();
    assert!(!manager.has_running_animations());
}

#[test]
fn mutable_animation_owner_changes_update_the_component_index() {
    let mut manager = MotionManager::new();
    let old = ElementId::new(1);
    let new = ElementId::new(2);
    let id = manager.insert_animation(Binding::new(old, Duration::from_millis(10)));
    manager.get_mut(id).unwrap().node_id = new;
    assert!(!manager.has_component_animation(&old));
    assert!(manager.has_component_animation(&new));
    manager.remove_component_animations(&new);
    assert!(manager.get(id).is_none());
}
use crate::ids::ElementId;

#[test]
fn removing_one_dynamic_animation_clears_its_owner_index() {
    let owner = ElementId::new(99);
    let mut manager = MotionManager::new();
    let id = manager.insert_animation(Binding::new(owner, Duration::from_millis(120)));

    assert!(manager.remove_animation_id(id));
    assert!(manager.get(id).is_none());
    assert!(!manager.has_component_animation(&owner));
    assert!(!manager.remove_animation_id(id));
}

#[test]
fn manager_without_running_work_has_no_idle_schedule() {
    let mut manager = MotionManager::new();
    manager.insert_animation(Binding::new(ElementId::new(1), Duration::from_millis(120)));

    assert_eq!(manager.schedule(Instant::now()), MotionSchedule::default());
}

#[test]
fn delayed_animation_sleeps_until_its_visual_transition_starts() {
    let mut manager = MotionManager::new();
    let delay = Duration::from_millis(250);
    let id = manager.insert_animation(
        Binding::new(ElementId::new(1), Duration::from_millis(120)).with_delay(delay),
    );
    manager.start_animation(id);
    let started = manager.schedule(Instant::now()).next_wake.unwrap() - delay;

    assert_eq!(
        manager.schedule(started + Duration::from_millis(40)),
        MotionSchedule {
            continuous: false,
            next_wake: Some(started + delay),
        }
    );
    assert_eq!(
        manager.schedule(started + delay),
        MotionSchedule {
            continuous: true,
            next_wake: None,
        }
    );
}

#[test]
fn cancelling_during_delay_removes_both_idle_work_and_its_wake_deadline() {
    let mut manager = MotionManager::new();
    let id = manager.insert_animation(
        Binding::new(ElementId::new(1), Duration::from_millis(1))
            .with_delay(Duration::from_secs(1)),
    );
    manager.start_animation(id);
    assert!(manager.has_running_animations());

    manager.cancel_animation(id);

    assert!(!manager.has_running_animations());
    assert_eq!(manager.schedule(Instant::now()), MotionSchedule::default());
}

// Regression: VirtualList can hide an animated overflow pool row when a projected reorder
// ends. Visibility filtering froze that animation forever, keeping refresh scheduling and
// automation non-idle even though the row could not paint. Timelines are wall-clock state and
// must reach their final value independently of current scene visibility.
#[test]
fn running_animation_completes_without_a_visibility_gate() {
    let mut manager = MotionManager::new();
    let id = manager.insert_animation(Binding::new(ElementId::new(1), Duration::from_millis(1)));
    manager.start_animation(id);
    manager.get_mut(id).unwrap().seek(Duration::from_millis(10));

    manager.update_animations().unwrap();

    assert!(!manager.has_running_animations());
}

#[test]
fn active_animation_supersedes_separate_delay_wakes() {
    let mut manager = MotionManager::new();
    let active =
        manager.insert_animation(Binding::new(ElementId::new(1), Duration::from_millis(120)));
    let delayed = manager.insert_animation(
        Binding::new(ElementId::new(2), Duration::from_millis(120))
            .with_delay(Duration::from_millis(250)),
    );
    manager.start_animation(active);
    manager.start_animation(delayed);

    assert_eq!(
        manager.schedule(Instant::now()),
        MotionSchedule {
            continuous: true,
            next_wake: None,
        }
    );
}

#[test]
fn an_unrepresentable_delay_does_not_overflow_the_idle_scheduler() {
    let mut manager = MotionManager::new();
    let delayed = manager.insert_animation(
        Binding::new(ElementId::new(1), Duration::from_millis(1)).with_delay(Duration::MAX),
    );
    manager.start_animation(delayed);
    let started = Instant::now();

    assert_eq!(manager.schedule(started), MotionSchedule::default());
    assert!(manager.has_running_animations());
}

fn triggered_property_animation(manager: &mut MotionManager) -> (BindingId, NumberMotion) {
    manager
        .binding(ElementId::new(1), Duration::from_millis(1))
        .property(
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
            |_| {},
        )
        .build_with_trigger()
}

fn triggered_brush_animation(manager: &mut MotionManager) -> (BindingId, BrushMotion) {
    manager
        .binding(ElementId::new(1), Duration::from_millis(1))
        .brush(
            &[
                BrushKeyframe {
                    time: 0.0,
                    brush: Brush::Solid(crate::Color::BLACK).into(),
                },
                BrushKeyframe {
                    time: 1.0,
                    brush: Brush::Solid(crate::Color::WHITE).into(),
                },
            ],
            |_| {},
        )
        .build_with_brush_trigger()
}

#[test]
fn property_trigger_wakes_idle_manager_and_starts_on_update() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);

    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(120),
        Duration::from_millis(20),
        [
            Keyframe {
                time: 0.0,
                value: 2.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 8.0.into(),
            },
        ],
    ));
    assert!(manager.has_running_animations());
    assert!(manager.schedule(Instant::now()).continuous);

    manager.update_animations().unwrap();

    let animation = manager.get(id).unwrap();
    assert!(animation.is_running());
    assert_eq!(animation.duration, Duration::from_millis(120));
    assert_eq!(animation.delay, Duration::from_millis(20));
}

#[test]
fn property_trigger_coalesces_to_the_latest_command() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    let keyframes = || {
        [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 1.0.into(),
            },
        ]
    };

    trigger.animate(
        Ease::Linear,
        Duration::from_millis(100),
        Duration::ZERO,
        keyframes(),
    );
    trigger.animate(
        Ease::EaseOut,
        Duration::from_millis(240),
        Duration::from_millis(30),
        keyframes(),
    );
    manager.update_animations().unwrap();

    let animation = manager.get(id).unwrap();
    assert_eq!(animation.duration, Duration::from_millis(240));
    assert_eq!(animation.delay, Duration::from_millis(30));
    assert!(!manager.schedule(Instant::now()).continuous || animation.is_running());
}

#[test]
fn numeric_velocity_comes_from_the_last_committed_segment() {
    let mut manager = MotionManager::new();
    let end: crate::var::VariableCell<f32> = 40.0.into();
    let (id, motion) = manager
        .binding(ElementId::new(1), Duration::from_millis(200))
        .property(
            [
                Keyframe {
                    time: 0.0,
                    value: 0.0.into(),
                },
                Keyframe {
                    time: 1.0,
                    value: end.clone(),
                },
            ],
            |_| {},
        )
        .build_with_velocity_trigger();
    assert_eq!(motion.velocity(), None);
    manager.start_animation(id);
    manager
        .get_mut(id)
        .unwrap()
        .seek(Duration::from_millis(100));
    manager.update_animations().unwrap();
    let velocity = motion.velocity().unwrap();
    assert!((velocity - 200.0 * 50.0 / 29.0).abs() < 0.05);
    end.replace_local(90.0);
    assert_eq!(motion.velocity(), Some(velocity));
    assert!(manager.pause_animation(id));
    assert_eq!(motion.velocity(), None);
    assert!(manager.resume_animation(id));
    manager.update_animations().unwrap();
    assert!(motion.velocity().unwrap() > velocity);
    assert!(manager.remove_animation_id(id));
    assert_eq!(motion.velocity(), None);
}

#[test]
fn deferred_number_trigger_resolves_only_the_latest_request_and_keeps_a_paused_track() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    let duration = Duration::from_millis(150);
    let update = Rc::new(Cell::new(NumberMotionUpdate::Restart {
        easing: Ease::Linear,
        duration,
        delay: Duration::ZERO,
    }));
    let selected = update.clone();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let resolve: Rc<dyn Fn() -> NumberMotionUpdate> = Rc::new(move || {
        count.set(count.get() + 1);
        selected.get()
    });
    assert!(trigger.retarget_with(resolve.clone()));
    assert_eq!(calls.get(), 0);
    manager.update_animations().unwrap();
    assert_eq!(calls.get(), 1);
    assert!(manager.get(id).unwrap().is_running());
    manager.pause_animation(id);
    manager.get_mut(id).unwrap().seek(duration / 4);
    manager.update_animations().unwrap();

    assert!(trigger.retarget_with(Rc::new(|| panic!("replaced request was resolved"))));
    assert!(trigger.retarget_with(resolve.clone()));
    update.set(NumberMotionUpdate::Keep);
    manager.update_animations().unwrap();
    assert_eq!(calls.get(), 2);
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Paused);
    assert_eq!(manager.get(id).unwrap().duration, duration);
    assert!(!manager.has_running_animations());

    update.set(NumberMotionUpdate::Cancel);
    assert!(trigger.retarget_with(resolve.clone()));
    manager.update_animations().unwrap();
    assert_eq!(calls.get(), 3);
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Pending);
    assert!(trigger.retarget_with(resolve.clone()));
    assert!(manager.remove_animation_id(id));
    manager.update_animations().unwrap();
    assert_eq!(calls.get(), 3);
    assert!(!trigger.retarget_with(resolve));
}

#[test]
fn brush_trigger_retargets_the_prebuilt_brush_track() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_brush_animation(&mut manager);

    assert!(trigger.animate(
        Ease::EaseOut,
        Duration::from_millis(180),
        Duration::from_millis(12),
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::RED).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::BLUE).into(),
            },
        ],
    ));
    assert!(manager.has_running_animations());

    manager.update_animations().unwrap();

    let animation = manager.get(id).unwrap();
    assert!(animation.is_running());
    assert_eq!(animation.duration, Duration::from_millis(180));
    assert_eq!(animation.delay, Duration::from_millis(12));
    let keyframes = &animation.brush_animation.as_ref().unwrap().keyframes;
    assert_eq!(*keyframes[0].brush.get(), Brush::Solid(crate::Color::RED));
    assert_eq!(*keyframes[1].brush.get(), Brush::Solid(crate::Color::BLUE));
}

// Regression: a reactive keyframe could become invalid after trigger validation but before
// manager dispatch. Dispatch cancelled the running timeline before detecting the change.
#[test]
fn invalidated_queued_trigger_does_not_cancel_the_running_animation() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_brush_animation(&mut manager);
    manager.get_mut(id).unwrap().duration = Duration::from_secs(10);
    assert!(manager.start_animation(id));
    let end = crate::var::State::new(Brush::Solid(crate::Color::WHITE));
    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(100),
        Duration::ZERO,
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::BLACK).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: (&end).into(),
            },
        ],
    ));
    end.set(Brush::FourCorner {
        top_left: crate::Color::WHITE,
        top_right: crate::Color::WHITE,
        bottom_right: crate::Color::WHITE,
        bottom_left: crate::Color::WHITE,
    });

    manager.update_animations().unwrap();

    assert!(manager.get(id).unwrap().is_running());
    let keyframes = &manager
        .get(id)
        .unwrap()
        .brush_animation
        .as_ref()
        .unwrap()
        .keyframes;
    assert!(matches!(&*keyframes[0].brush.get(), Brush::Solid(_)));
    assert!(matches!(&*keyframes[1].brush.get(), Brush::Solid(_)));
}

#[test]
fn non_finite_queued_property_trigger_preserves_the_running_animation() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    manager.get_mut(id).unwrap().duration = Duration::from_secs(10);
    assert!(manager.start_animation(id));
    let end = crate::var::StateCell::new(1.0);
    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(100),
        Duration::ZERO,
        [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: (&end).into(),
            },
        ],
    ));
    end.set(f32::NAN);

    manager.update_animations().unwrap();

    assert!(manager.get(id).unwrap().is_running());
    assert!(
        manager
            .get(id)
            .unwrap()
            .property_animation
            .as_ref()
            .unwrap()
            .keyframes
            .iter()
            .all(|keyframe| keyframe.value.get().is_finite())
    );
}

// Regression: direct EventCtx/manager retargeting used to publish malformed Brush keyframes
// without the trigger's validation, leaving the next animation frame to index an empty track
// or panic on incompatible topology.
#[test]
fn direct_brush_retarget_rejects_invalid_tracks_without_mutating_the_animation() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_brush_animation(&mut manager);
    let incompatible = [
        BrushKeyframe {
            time: 0.0,
            brush: Brush::Solid(crate::Color::BLACK).into(),
        },
        BrushKeyframe {
            time: 1.0,
            brush: Brush::FourCorner {
                top_left: crate::Color::WHITE,
                top_right: crate::Color::WHITE,
                bottom_right: crate::Color::WHITE,
                bottom_left: crate::Color::WHITE,
            }
            .into(),
        },
    ];

    assert!(!manager.forward_brush_animation_with(
        id,
        Ease::Linear,
        Duration::from_millis(100),
        incompatible,
    ));
    assert!(!manager.forward_with_brush_keyframes(id, []));

    let keyframes = &manager
        .get(id)
        .unwrap()
        .brush_animation
        .as_ref()
        .unwrap()
        .keyframes;
    assert_eq!(keyframes.len(), 2);
    assert!(matches!(&*keyframes[0].brush.get(), Brush::Solid(_)));
    assert!(matches!(&*keyframes[1].brush.get(), Brush::Solid(_)));
}

// Regression: direct number retargeting bypassed trigger validation, published an empty or
// non-finite track, and left the next animation frame to panic or emit NaN.
#[test]
fn direct_property_retarget_rejects_invalid_tracks_without_mutation() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_property_animation(&mut manager);

    assert!(!manager.forward_with_property_keyframes(id, Vec::new()));
    assert!(!manager.forward_property_animation_with(
        id,
        Ease::Linear,
        Duration::from_millis(100),
        [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: f32::NAN.into(),
            },
        ],
    ));

    let keyframes = &manager
        .get(id)
        .unwrap()
        .property_animation
        .as_ref()
        .unwrap()
        .keyframes;
    assert_eq!(keyframes.len(), 2);
    assert!(
        keyframes
            .iter()
            .all(|keyframe| { keyframe.time.is_finite() && keyframe.value.get().is_finite() })
    );
}

// Regression: direct manager retargeting replaced the track but retained a completed
// timeline, so the accepted request never ran. Trigger and direct paths are both retarget
// operations and must restart from the caller-supplied time-zero keyframe.
#[test]
fn direct_property_retarget_restarts_a_completed_timeline() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_property_animation(&mut manager);
    {
        let mut animation = manager.get_mut(id).unwrap();
        animation.forward();
        let duration = animation.duration;
        animation.seek(duration);
        animation.update().unwrap();
    }

    assert!(manager.forward_property_animation_with(
        id,
        Ease::Linear,
        Duration::from_millis(100),
        [
            Keyframe {
                time: 0.0,
                value: 3.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 9.0.into(),
            },
        ],
    ));
    assert!(manager.get(id).unwrap().is_running());
    assert!(manager.get(id).unwrap().progress() < 0.01);
}

#[test]
fn direct_brush_retarget_restarts_a_completed_timeline() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_brush_animation(&mut manager);
    {
        let mut animation = manager.get_mut(id).unwrap();
        animation.forward();
        let duration = animation.duration;
        animation.seek(duration);
        animation.update().unwrap();
    }

    assert!(manager.forward_brush_animation_with(
        id,
        Ease::Linear,
        Duration::from_millis(100),
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::RED).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::BLUE).into(),
            },
        ],
    ));
    assert!(manager.get(id).unwrap().is_running());
    assert!(manager.get(id).unwrap().progress() < 0.01);
}

// Regression: a track that had already finished backwards retained `is_forward = false`.
// Accepting another direct backward retarget then called `backward`, which treated the
// animation as already at the requested endpoint and left it completed.
#[test]
fn direct_property_backward_retarget_restarts_a_reverse_timeline() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_property_animation(&mut manager);
    let mut animation = manager.get_mut(id).unwrap();
    animation.forward();
    let duration = animation.duration;
    animation.seek(duration);
    animation.update().unwrap();
    animation.backward();
    animation.seek(Duration::ZERO);
    animation.update().unwrap();

    assert!(animation.backward_property_with(
        Ease::Linear,
        Duration::from_millis(100),
        [
            Keyframe {
                time: 0.0,
                value: 3.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 9.0.into(),
            },
        ],
    ));
    assert!(animation.is_rolling_back());
    assert!(animation.progress() > 0.99);
}

#[test]
fn direct_brush_backward_retarget_restarts_a_reverse_timeline() {
    let mut manager = MotionManager::new();
    let (id, _) = triggered_brush_animation(&mut manager);
    let mut animation = manager.get_mut(id).unwrap();
    animation.forward();
    let duration = animation.duration;
    animation.seek(duration);
    animation.update().unwrap();
    animation.backward();
    animation.seek(Duration::ZERO);
    animation.update().unwrap();

    assert!(animation.backward_brush_with(
        Ease::Linear,
        Duration::from_millis(100),
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::RED).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::BLUE).into(),
            },
        ],
    ));
    assert!(animation.is_rolling_back());
    assert!(animation.progress() > 0.99);
}

#[test]
fn combined_retarget_restarts_a_completed_timeline_atomically() {
    let mut manager = MotionManager::new();
    let id = manager
        .binding(ElementId::new(1), Duration::from_millis(100))
        .brush(
            &[
                BrushKeyframe {
                    time: 0.0,
                    brush: Brush::Solid(crate::Color::BLACK).into(),
                },
                BrushKeyframe {
                    time: 1.0,
                    brush: Brush::Solid(crate::Color::WHITE).into(),
                },
            ],
            |_| {},
        )
        .property(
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
            |_| {},
        )
        .build();
    {
        let mut animation = manager.get_mut(id).unwrap();
        animation.forward();
        let duration = animation.duration;
        animation.seek(duration);
        animation.update().unwrap();
    }

    assert!(manager.forward_animation_with(
        id,
        BindingTrack::new(
            Ease::Linear,
            Duration::from_millis(80),
            [
                BrushKeyframe {
                    time: 0.0,
                    brush: Brush::Solid(crate::Color::RED).into(),
                },
                BrushKeyframe {
                    time: 1.0,
                    brush: Brush::Solid(crate::Color::BLUE).into(),
                },
            ],
        ),
        BindingTrack::new(
            Ease::Linear,
            Duration::from_millis(80),
            [
                Keyframe {
                    time: 0.0,
                    value: 2.0.into(),
                },
                Keyframe {
                    time: 1.0,
                    value: 3.0.into(),
                },
            ],
        ),
    ));
    assert!(manager.get(id).unwrap().is_running());
    assert!(manager.get(id).unwrap().progress() < 0.01);
}

// Regression: combined animations accepted independent timing for their Brush and number
// tracks even though Binding owns one timeline. The number timing silently won, so the
// Brush arguments exposed by the public API were ignored.
#[test]
fn combined_retarget_rejects_mismatched_timing_atomically() {
    let mut manager = MotionManager::new();
    let original_brush = [
        BrushKeyframe {
            time: 0.0,
            brush: Brush::Solid(crate::Color::BLACK).into(),
        },
        BrushKeyframe {
            time: 1.0,
            brush: Brush::Solid(crate::Color::WHITE).into(),
        },
    ];
    let id = manager
        .binding(ElementId::new(1), Duration::from_millis(90))
        .brush(&original_brush, |_| {})
        .property(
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
            |_| {},
        )
        .build();
    let replacement_brush = || {
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::RED).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::BLUE).into(),
            },
        ]
    };
    let replacement_property = || {
        [
            Keyframe {
                time: 0.0,
                value: 2.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 3.0.into(),
            },
        ]
    };

    assert!(!manager.forward_animation_with(
        id,
        BindingTrack::new(
            Ease::Linear,
            Duration::from_millis(120),
            replacement_brush(),
        ),
        BindingTrack::new(
            Ease::EaseOut,
            Duration::from_millis(120),
            replacement_property(),
        ),
    ));
    assert!(!manager.backward_animation_with(
        id,
        BindingTrack::new(
            Ease::Linear,
            Duration::from_millis(120),
            replacement_brush(),
        ),
        BindingTrack::new(
            Ease::Linear,
            Duration::from_millis(240),
            replacement_property(),
        ),
    ));

    let animation = manager.get(id).unwrap();
    assert_eq!(animation.state(), BindingState::Pending);
    assert_eq!(animation.duration, Duration::from_millis(90));
    let brush = animation.brush_animation.as_ref().unwrap();
    assert_eq!(
        *brush.keyframes[0].brush.get(),
        Brush::Solid(crate::Color::BLACK)
    );
    assert_eq!(
        *brush.keyframes[1].brush.get(),
        Brush::Solid(crate::Color::WHITE)
    );
    let property = animation.property_animation.as_ref().unwrap();
    assert_eq!(property.keyframes[0].value.get(), 0.0);
    assert_eq!(property.keyframes[1].value.get(), 1.0);
}

#[test]
fn property_trigger_retargets_a_running_animation_from_time_zero() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    let frames = || {
        [
            Keyframe {
                time: 0.0,
                value: 0.0.into(),
            },
            Keyframe {
                time: 1.0,
                value: 1.0.into(),
            },
        ]
    };
    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(120),
        Duration::ZERO,
        frames(),
    ));
    manager.update_animations().unwrap();
    manager
        .get_mut(id)
        .unwrap()
        .seek(Duration::from_millis(500));

    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(120),
        Duration::ZERO,
        frames(),
    ));
    manager.update_animations().unwrap();

    assert!(
        manager.get(id).unwrap().is_running(),
        "retargeting must start a fresh full-duration timeline"
    );
}

#[test]
fn brush_trigger_restarts_after_the_previous_run_completed() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_brush_animation(&mut manager);
    let frames = || {
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::RED).into(),
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::BLUE).into(),
            },
        ]
    };
    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(1),
        Duration::ZERO,
        frames(),
    ));
    manager.update_animations().unwrap();
    manager.get_mut(id).unwrap().seek(Duration::from_millis(10));
    manager.update_animations().unwrap();
    assert!(!manager.get(id).unwrap().is_running());

    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(120),
        Duration::ZERO,
        frames(),
    ));
    manager.update_animations().unwrap();

    assert!(
        manager.get(id).unwrap().is_running(),
        "a completed reusable brush animation must be replayable"
    );
}

#[test]
#[should_panic(expected = "property trigger requires exactly one property track")]
fn property_trigger_rejects_a_builder_without_a_property_track() {
    let mut manager = MotionManager::new();
    manager
        .binding(ElementId::new(1), Duration::from_millis(1))
        .build_with_trigger();
}

#[test]
#[should_panic(expected = "brush trigger requires exactly one brush track")]
fn brush_trigger_rejects_a_builder_without_a_brush_track() {
    let mut manager = MotionManager::new();
    manager
        .binding(ElementId::new(1), Duration::from_millis(1))
        .build_with_brush_trigger();
}

#[test]
fn removing_triggered_animation_invalidates_external_trigger() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    trigger.cancel();

    let owner = manager.get(id).unwrap().node_id;
    manager.remove_component_animations(&owner);
    assert!(manager.get(id).is_none());
    assert!(!manager.has_component_animation(&owner));
    assert!(!trigger.cancel());
    assert!(!manager.has_running_animations());
}

#[test]
fn manager_cancellation_discards_a_queued_trigger_command() {
    // Regression: a callback can queue a transition before another subsystem cancels the same
    // animation. Cancellation must discard it or the following frame silently restarts.
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    assert!(trigger.animate(
        Ease::Linear,
        Duration::from_millis(120),
        Duration::ZERO,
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
    ));

    assert!(manager.cancel_animation(id));
    manager.update_animations().unwrap();

    assert!(!manager.get(id).unwrap().is_running());
    assert!(!manager.has_running_animations());
}

#[test]
fn global_pause_and_resume_follow_queued_typed_triggers_in_call_order() {
    let mut manager = MotionManager::new();
    let (id, trigger) = triggered_property_animation(&mut manager);
    let (brush_id, brush_trigger) = triggered_brush_animation(&mut manager);
    let start = || {
        assert!(trigger.animate(
            Ease::Linear,
            Duration::from_secs(10),
            Duration::ZERO,
            [
                Keyframe {
                    time: 0.0,
                    value: 0.0.into()
                },
                Keyframe {
                    time: 1.0,
                    value: 1.0.into()
                }
            ],
        ));
    };
    start();
    assert!(brush_trigger.animate(
        Ease::Linear,
        Duration::from_secs(10),
        Duration::ZERO,
        [
            BrushKeyframe {
                time: 0.0,
                brush: Brush::Solid(crate::Color::BLACK).into()
            },
            BrushKeyframe {
                time: 1.0,
                brush: Brush::Solid(crate::Color::WHITE).into()
            },
        ],
    ));
    manager.pause_all();
    manager.update_animations().unwrap();
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Paused);
    assert_eq!(manager.get(brush_id).unwrap().state(), BindingState::Paused);
    assert!(!manager.has_running_animations());

    assert!(brush_trigger.cancel());
    manager.resume_all();
    manager.update_animations().unwrap();
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Running);
    assert_eq!(
        manager.get(brush_id).unwrap().state(),
        BindingState::Pending
    );

    manager.pause_all();
    start();
    manager.update_animations().unwrap();
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Running);
}

#[test]
fn clearing_manager_retires_core_handles_sources_and_typed_triggers() {
    use crate::{
        build::Widget,
        elements::Rect,
        motion::{MotionValue, tween},
        testing::with_build_context,
    };
    with_build_context(|ctx| {
        ctx.motion_manager.motion_epoch = Instant::now() - Duration::from_secs(2);
        let rect = Rect::build(ctx).unwrap();
        let value = MotionValue::new(0.0).unwrap();
        let (_, trigger) = triggered_property_animation(ctx.motion_manager);
        let mut motion = ctx.motion(rect.id()).unwrap();
        let handle = motion.animate(&value, 1.0, tween(1000.0)).unwrap();
        let source = motion.sources.register(rect.id(), |_| Ok(false));
        handle.seek(500.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        let accepted = value.get();
        assert!(accepted > 0.0);
        assert!(ctx.motion_manager.has_running_animations());

        ctx.motion_manager.clear();
        assert!(!handle.is_alive());
        assert!(!source.is_alive());
        assert!(!trigger.is_alive());
        assert!(!ctx.motion_manager.has_running_animations());
        assert_eq!(value.get(), accepted);

        let next = ctx
            .motion(rect.id())
            .unwrap()
            .animate(&value, 2.0, tween(1000.0))
            .unwrap();
        next.complete().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(value.get(), 2.0);
    });
}

// Root regression: seeking a paused native binding changed Playback but scheduled no output.
// The next ordinary frame must publish once without starting a clock or completing a paused run.
#[test]
fn paused_binding_seeks_publish_once_without_playing_or_repeating_completion() {
    use std::{cell::Cell, rc::Rc};
    let mut manager = MotionManager::new();
    let value = Rc::new(Cell::new(-1.0));
    let output = value.clone();
    let completions = Rc::new(Cell::new(0));
    let done = completions.clone();
    let id = manager
        .binding(ElementId::new(42), Duration::from_millis(100))
        .easing(Ease::Linear)
        .property(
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
            move |v| output.set(v),
        )
        .on_complete(move || done.set(done.get() + 1))
        .build();
    manager.start_animation(id);
    manager.pause_animation(id);
    manager.get_mut(id).unwrap().seek(Duration::from_millis(50));
    assert!(manager.has_running_animations());
    assert!(manager.schedule(Instant::now()).continuous);
    manager.update_animations().unwrap();
    assert_eq!(value.get(), 5.0);
    assert_eq!(manager.get(id).unwrap().state(), BindingState::Paused);
    assert!(!manager.has_running_animations());
    manager
        .get_mut(id)
        .unwrap()
        .seek(Duration::from_millis(100));
    manager.update_animations().unwrap();
    assert_eq!(value.get(), 10.0);
    assert_eq!(completions.get(), 0);
    assert!(!manager.has_running_animations());
    manager.resume_animation(id);
    manager.update_animations().unwrap();
    assert_eq!(completions.get(), 1);
    manager.update_animations().unwrap();
    assert_eq!(completions.get(), 1);
    manager
        .get_mut(id)
        .unwrap()
        .seek(Duration::from_millis(100));
    manager.update_animations().unwrap();
    assert_eq!(completions.get(), 1);
    assert!(!manager.has_running_animations());
}

#[test]
fn rejected_paused_seek_retries_and_cancellation_discards_its_scheduling_obligation() {
    use crate::var::StateCell;
    use std::{cell::Cell, rc::Rc};
    let mut manager = MotionManager::new();
    let value = Rc::new(Cell::new(-1.0));
    let output = value.clone();
    let end = StateCell::new(10.0);
    let id = manager
        .binding(ElementId::new(43), Duration::from_millis(100))
        .easing(Ease::Linear)
        .property(
            [
                Keyframe {
                    time: 0.0,
                    value: 0.0.into(),
                },
                Keyframe {
                    time: 1.0,
                    value: (&end).into(),
                },
            ],
            move |v| output.set(v),
        )
        .build();
    manager.start_animation(id);
    manager.pause_animation(id);
    manager.get_mut(id).unwrap().seek(Duration::from_millis(50));
    end.set(f32::NAN);
    assert!(manager.update_animations().is_err());
    assert_eq!(value.get(), -1.0);
    assert!(manager.has_running_animations());
    end.set(10.0);
    manager.update_animations().unwrap();
    assert_eq!(value.get(), 5.0);
    assert!(!manager.has_running_animations());
    manager.get_mut(id).unwrap().seek(Duration::from_millis(80));
    manager.cancel_animation(id);
    manager.update_animations().unwrap();
    assert_eq!(value.get(), 5.0);
    assert!(!manager.has_running_animations());
    assert_eq!(manager.schedule(Instant::now()), MotionSchedule::default());
    manager.get_mut(id).unwrap().seek(Duration::from_millis(80));
    assert!(manager.has_running_animations());
    manager.remove_component_animations(&ElementId::new(43));
    assert!(!manager.has_running_animations());
}
