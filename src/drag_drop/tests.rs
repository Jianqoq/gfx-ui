use super::*;
use crate::{
    command::CommandRegistry,
    elements::Rect,
    layout::LayoutTree,
    motion::binding::manager::MotionManager,
    scene::{event_hooks::EventHooks, scene::Scene},
    text_sys::family::Family,
};

fn target(priority: i32, allow_self: bool, accepts: bool) -> RegisteredTarget<&'static str> {
    RegisteredTarget {
        accepts: Rc::new(move |_, _| accepts),
        callback: None,
        active: None,
        priority,
        allow_self,
        auto_scroll: None,
    }
}

fn with_build_context(test: impl FnOnce(&mut BuildContext<'_>)) {
    let mut tree = LayoutTree::new();
    let mut font_system = cosmic_text::FontSystem::new();
    let redraw_signal = Rc::new(std::cell::Cell::new(false));
    let mut event_hooks = EventHooks::default();
    let mut command_registry = CommandRegistry::default();
    let mut motion_manager = MotionManager::default();
    let mut scene = Scene::default();
    let mut caret_blink_timer = None;
    let mut build = BuildContext {
        tree: &mut tree,
        font_system: &mut font_system,
        default_font: Family::SansSerif,
        redraw_signal: &redraw_signal,
        event_hooks: &mut event_hooks,
        command_registry: &mut command_registry,
        motion_manager: &mut motion_manager,
        scene: &mut scene,
        caret_blink_timer: &mut caret_blink_timer,
        scale_factor: 1.0,
    };
    test(&mut build);
}

#[test]
fn nested_targets_prefer_deepest_at_equal_priority() {
    let leaf = ElementId::new(2);
    let parent = ElementId::new(1);
    let targets = FxHashMap::from_iter([
        (leaf, target(0, false, true)),
        (parent, target(0, false, true)),
    ]);

    assert_eq!(
        resolve_target_from_path(
            &[leaf, parent],
            &targets,
            &"payload",
            ElementId::new(9),
            |_| true,
        ),
        Some(leaf)
    );
}

#[test]
fn priority_acceptance_and_self_rejection_are_resolved_together() {
    let leaf = ElementId::new(2);
    let parent = ElementId::new(1);
    let source = ElementId::new(9);
    let mut targets = FxHashMap::from_iter([
        (leaf, target(0, false, false)),
        (parent, target(3, false, true)),
        (source, target(10, false, true)),
    ]);
    assert_eq!(
        resolve_target_from_path(
            &[source, leaf, parent],
            &targets,
            &"payload",
            source,
            |_| true,
        ),
        Some(parent)
    );

    targets.insert(source, target(10, true, true));
    assert_eq!(
        resolve_target_from_path(
            &[source, leaf, parent],
            &targets,
            &"payload",
            source,
            |_| true,
        ),
        Some(source)
    );
}

// Regression: pointer hit paths include disabled geometry for cursor and ancestry resolution, but
// a disabled drop target must not win target selection over an enabled target beneath it.
#[test]
fn disabled_targets_do_not_accept_a_drop() {
    let front = ElementId::new(2);
    let behind = ElementId::new(1);
    let targets = FxHashMap::from_iter([
        (front, target(10, false, true)),
        (behind, target(0, false, true)),
    ]);

    assert_eq!(
        resolve_target_from_path(
            &[front, behind],
            &targets,
            &"payload",
            ElementId::new(9),
            |id| id != front,
        ),
        Some(behind)
    );
}

#[test]
fn retiring_a_target_clears_ownership_before_leave_callbacks() {
    let context = DragDropContext::new();
    let source = ElementId::new(1);
    let target = ElementId::new(2);
    context.inner.borrow_mut().session = Some(DragSession {
        payload: Rc::new("payload"),
        source,
        source_callback: None,
        active_target: Some(target),
        preview: DragPreview::default(),
        position: (0.0, 0.0),
        grab_offset: None,
    });

    assert_eq!(context.replace_session_target(None), Some(target));
    assert_eq!(context.active_target(), None);
}

#[test]
fn replacing_the_live_target_transfers_active_feedback() {
    let context = DragDropContext::new();
    let source = ElementId::new(1);
    let target_id = ElementId::new(2);
    let previous_active = StateCell::new(true);
    let next_active = StateCell::new(false);
    context.inner.borrow_mut().session = Some(DragSession {
        payload: Rc::new("payload"),
        source,
        source_callback: None,
        active_target: Some(target_id),
        preview: DragPreview::default(),
        position: (0.0, 0.0),
        grab_offset: None,
    });
    context.inner.borrow_mut().targets.insert(
        target_id,
        RegisteredTarget {
            active: Some(previous_active.clone()),
            ..target(0, false, true)
        },
    );

    replace_registered_target(
        &mut context.inner.borrow_mut(),
        target_id,
        RegisteredTarget {
            active: Some(next_active.clone()),
            ..target(0, false, true)
        },
    );

    assert!(!previous_active.get_val());
    assert!(next_active.get_val());
    assert_eq!(context.active_target(), Some(target_id));
}

// Regression: dynamic reconciliation drops event handlers before the layout node. Without a
// real unmount hook, deleting the captured source stranded the drag session and target state.
#[test]
fn removing_the_captured_source_cancels_the_transaction_after_events_drop() {
    with_build_context(|build| {
        let mut source = Rect::build(build).unwrap();
        let source_id = source.id();
        let target_id = ElementId::new(91);
        let active = StateCell::new(true);
        let source_phases = Rc::new(RefCell::new(Vec::new()));
        let target_phases = Rc::new(RefCell::new(Vec::new()));
        let context = DragDropContext::new();
        context
            .attach_source(build, source.as_mut(), DragSource::new(|| "payload"))
            .unwrap();
        context.inner.borrow_mut().targets.insert(
            target_id,
            RegisteredTarget {
                callback: Some({
                    let phases = Rc::clone(&target_phases);
                    Rc::new(move |event| {
                        phases.borrow_mut().push(event.phase);
                        Ok(())
                    })
                }),
                active: Some(active.clone()),
                ..target(0, false, true)
            },
        );
        context.inner.borrow_mut().session = Some(DragSession {
            payload: Rc::new("payload"),
            source: source_id,
            source_callback: Some({
                let phases = Rc::clone(&source_phases);
                Rc::new(move |event| {
                    phases.borrow_mut().push(event.phase);
                    Ok(())
                })
            }),
            active_target: Some(target_id),
            preview: DragPreview::default(),
            position: (20.0, 30.0),
            grab_offset: None,
        });

        source.drop_events(build).unwrap();
        assert!(context.is_dragging());
        source.drop_widget(build).unwrap();

        assert!(!context.is_dragging());
        assert!(!active.get_val());
        assert_eq!(*target_phases.borrow(), [DragDropPhase::Left]);
        assert_eq!(*source_phases.borrow(), [DragDropPhase::Cancelled]);
    });
}

// Regression: target registrations previously survived ordinary widget removal. Removing the
// active target now retires its feedback and sends one `Left` while preserving the source session.
#[test]
fn removing_an_active_target_unregisters_it_after_events_drop() {
    with_build_context(|build| {
        let mut target_widget = Rect::build(build).unwrap();
        let target_id = target_widget.id();
        let source_id = ElementId::new(73);
        let active = StateCell::new(true);
        let phases = Rc::new(RefCell::new(Vec::new()));
        let context = DragDropContext::new();
        context.attach_target(
            build,
            target_widget.as_ref(),
            DropTarget::new().active(&active).on_event({
                let phases = Rc::clone(&phases);
                move |event| {
                    phases.borrow_mut().push(event.phase);
                    Ok(())
                }
            }),
        );
        context.attach_target(
            build,
            target_widget.as_ref(),
            DropTarget::new().active(&active).on_event({
                let phases = Rc::clone(&phases);
                move |event| {
                    phases.borrow_mut().push(event.phase);
                    Ok(())
                }
            }),
        );
        assert_eq!(
            build.event_hooks.on_unmount.get(&target_id).map(Vec::len),
            Some(1),
            "replacing a target must not accumulate unmount handlers"
        );
        context.inner.borrow_mut().session = Some(DragSession {
            payload: Rc::new("payload"),
            source: source_id,
            source_callback: None,
            active_target: Some(target_id),
            preview: DragPreview::default(),
            position: (14.0, 28.0),
            grab_offset: None,
        });
        active.set(true);

        target_widget.drop_events(build).unwrap();
        assert!(context.inner.borrow().targets.contains_key(&target_id));
        target_widget.drop_widget(build).unwrap();

        assert!(!context.inner.borrow().targets.contains_key(&target_id));
        assert_eq!(context.active_target(), None);
        assert!(context.is_dragging());
        assert!(!active.get_val());
        assert_eq!(*phases.borrow(), [DragDropPhase::Left]);
    });
}

#[test]
fn invalid_auto_scroll_configuration_keeps_the_previous_target_registration() {
    with_build_context(|build| {
        let widget = Rect::build(build).unwrap();
        let context: DragDropContext<()> = DragDropContext::new();
        context.attach_target(build, widget.as_ref(), DropTarget::new().priority(9));
        let invalid = crate::drag_drop::DragAutoScroll::new(|_, _| Ok(())).edge_extent(f32::NAN);
        assert!(invalid.is_err());
        assert_eq!(
            context
                .inner
                .borrow()
                .targets
                .get(&widget.id())
                .unwrap()
                .priority,
            9
        );
        assert_eq!(
            build.event_hooks.on_unmount.get(&widget.id()).map(Vec::len),
            Some(1)
        );
    });
}

#[test]
fn cancellation_notifies_source_even_when_target_leave_fails() {
    let source_called = Rc::new(std::cell::Cell::new(false));
    let source_called_by_callback = source_called.clone();
    let target_callback: DragCallback<&str> =
        Rc::new(|_| Err(anyhow::anyhow!("target leave failed")));
    let source_callback: DragCallback<&str> = Rc::new(move |_| {
        source_called_by_callback.set(true);
        Ok(())
    });
    let source_event = drag_event(
        DragDropPhase::Cancelled,
        DragEventSource {
            payload: Rc::new("payload"),
            source: ElementId::new(1),
            grab_offset: None,
        },
        None,
        (0.0, 0.0),
        None,
        None,
    );
    let left_event = DragDropEvent {
        phase: DragDropPhase::Left,
        target: Some(ElementId::new(2)),
        ..source_event.clone()
    };

    assert!(
        notify_cancellation_callbacks(
            Some(&target_callback),
            Some(&left_event),
            Some(&source_callback),
            &source_event,
        )
        .is_err()
    );
    assert!(source_called.get());
}
