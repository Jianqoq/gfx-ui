use super::*;
use gfx_ui::{elements::Rect, testing::with_build_context};
use std::{cell::Cell, rc::Rc};

#[test]
fn disabled_items_suppress_transient_feedback_but_preserve_selection() {
    let visual = compose_visual(
        ItemState {
            highlighted: true,
            selected: true,
            enabled: false,
        },
        1.0,
        1.0,
    );
    assert!(!visual.enabled);
    assert!(visual.selected);
    assert_eq!(visual.highlight_progress, 0.0);
    assert_eq!(visual.press_progress, 0.0);
}

#[test]
fn visual_progress_is_clamped_at_the_public_boundary() {
    let visual = compose_visual(ItemState::default(), 1.5, -0.5);
    assert_eq!(visual.highlight_progress, 1.0);
    assert_eq!(visual.press_progress, 0.0);
}

#[test]
fn reentrant_rebinding_keeps_the_latest_item_and_interaction_coherent() {
    for transition in [
        None,
        Some(MotionPolicy::Instant),
        Some(MotionPolicy::Animated(Duration::from_millis(100))),
    ] {
        with_build_context(|ctx| {
            let mut owner = Rect::build(ctx).unwrap();
            let feedback = Rc::new(ItemFeedback::install(
                ctx,
                owner.as_mut(),
                ItemState::default(),
                ItemFeedbackTransitions {
                    highlight: transition,
                    press: transition,
                },
            ));
            let weak = Rc::downgrade(&feedback);
            let switched = Rc::new(Cell::new(false));
            let switched_in = switched.clone();
            let replacement = ItemState {
                highlighted: false,
                selected: false,
                enabled: false,
            };
            let _watch = feedback.visual().watch(move |visual| {
                if visual.selected && !switched_in.replace(true) {
                    weak.upgrade().unwrap().rebind(replacement);
                }
            });
            feedback.rebind(ItemState {
                highlighted: true,
                selected: true,
                enabled: true,
            });
            assert!(switched.get());
            assert_eq!(feedback.state(), replacement);
            assert!(!owner.interaction_handle().is_enabled());
            assert_eq!(
                feedback.visual().get_val(),
                ItemVisualState {
                    enabled: false,
                    selected: false,
                    highlight_progress: 0.0,
                    press_progress: 0.0
                }
            );
        });
    }
}
