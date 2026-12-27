use super::*;
use crate::{
    Brush, Color,
    build::Widget,
    elements::Rect,
    testing::{semantic_snapshot, with_build_context},
    var::batch,
};

#[test]
fn invalid_colour_samples_fail_the_frame_without_publishing_a_substitute() {
    with_build_context(|ctx| {
        let progress = StateCell::new(0.0_f32);
        let paint = CheckedDerived::new(Brush::Solid(Color::BLACK), ctx.error_reporter());
        let input = progress.clone();
        paint.bind([progress.dependency()], move || {
            Color::BLACK
                .interpolate(Color::WHITE, input.get_val())
                .map(Brush::Solid)
        });
        let mut rect = Rect::build(ctx).unwrap();
        rect.color(paint.as_state());
        semantic_snapshot(rect.as_mut(), ctx, (20.0, 20.0)).unwrap();
        progress.set(f32::NAN);
        assert!(paint.check().is_err());
        assert_eq!(*paint.get(), Brush::Solid(Color::BLACK));
        assert!(semantic_snapshot(rect.as_mut(), ctx, (20.0, 20.0)).is_err());
        progress.set(1.0);
        assert!(paint.check().is_ok());
        assert_eq!(*paint.get(), Brush::Solid(Color::WHITE));
        semantic_snapshot(rect.as_mut(), ctx, (20.0, 20.0)).unwrap();
    });
}

#[test]
fn one_checked_computation_coalesces_all_input_updates_in_a_batch() {
    with_build_context(|ctx| {
        let left = StateCell::new(1);
        let right = StateCell::new(2);
        let output = CheckedDerivedCell::new(0, ctx.error_reporter());
        let calls = Rc::new(Cell::new(0));
        let captured = calls.clone();
        let a = left.clone();
        let b = right.clone();
        output.bind([left.dependency(), right.dependency()], move || {
            captured.set(captured.get() + 1);
            Ok::<_, anyhow::Error>(a.get_val() + b.get_val())
        });
        assert_eq!(calls.get(), 1);
        batch(|| {
            left.set(3);
            right.set(4);
        });
        assert_eq!(output.get_val(), 7);
        assert_eq!(calls.get(), 2);
    });
}

#[test]
fn repeated_dependencies_register_one_computation() {
    with_build_context(|ctx| {
        let input = StateCell::new(1);
        let output = CheckedDerivedCell::new(0, ctx.error_reporter());
        let calls = Rc::new(Cell::new(0));
        let captured = calls.clone();
        let source = input.clone();
        output.bind([input.dependency(), input.dependency()], move || {
            captured.set(captured.get() + 1);
            Ok::<_, anyhow::Error>(source.get_val())
        });
        input.set(2);
        assert_eq!(output.get_val(), 2);
        assert_eq!(calls.get(), 2);
    });
}

#[test]
fn a_retired_dispatch_snapshot_cannot_overwrite_a_replacement() {
    with_build_context(|ctx| {
        let input = StateCell::new(0);
        let output = CheckedDerivedCell::new(0, ctx.error_reporter());
        let replacement = output.clone();
        let _replace = input.watch(move |_| replacement.set(42));
        let source = input.clone();
        output.bind([input.dependency()], move || {
            anyhow::ensure!(source.get_val() == 0, "retired computation ran");
            Ok(12)
        });
        input.set(1);
        assert_eq!(output.get_val(), 42);
        assert!(output.check().is_ok());
    });
}

#[test]
fn a_constant_failure_remains_active_until_its_computation_is_replaced() {
    with_build_context(|ctx| {
        let errors = ctx.error_reporter();
        let output = CheckedDerivedCell::new(12, errors.clone());
        output.bind([], || anyhow::bail!("constant configuration is invalid"));
        assert!(errors.check().is_err());
        assert_eq!(output.get_val(), 12);
        output.bind([], || Ok::<_, anyhow::Error>(27));
        assert!(errors.check().is_ok());
        assert_eq!(output.get_val(), 27);
    });
}

#[test]
fn clearing_and_dropping_a_failed_computation_retires_only_its_error() {
    with_build_context(|ctx| {
        let first_errors = ctx.error_reporter();
        let second_errors = ctx.error_reporter();
        let first = CheckedDerivedCell::new(1, first_errors.clone());
        let second = CheckedDerivedCell::new(2, second_errors.clone());
        first.bind([], || anyhow::bail!("first"));
        second.bind([], || anyhow::bail!("second"));
        first.clear_bindings();
        assert!(first_errors.check().is_ok());
        assert!(second_errors.check().is_err());
        drop(second);
        assert!(second_errors.check().is_ok());
    });
}

#[test]
fn a_replaced_input_cannot_publish_or_report_its_old_error() {
    with_build_context(|ctx| {
        let old = StateCell::new(0);
        let current = StateCell::new(1);
        let output = CheckedDerivedCell::new(0, ctx.error_reporter());
        let previous = old.clone();
        output.bind([old.dependency()], move || {
            anyhow::ensure!(previous.get_val() == 0, "old source failed");
            Ok(12)
        });
        let next = current.clone();
        output.bind([current.dependency()], move || {
            Ok::<_, anyhow::Error>(next.get_val())
        });
        old.set(5);
        assert!(output.check().is_ok());
        assert_eq!(output.get_val(), 1);
        current.set(7);
        assert_eq!(output.get_val(), 7);
    });
}

#[test]
fn rejected_dependency_cycles_preserve_the_previous_computation() {
    with_build_context(|ctx| {
        let input = StateCell::new(4);
        let output = CheckedDerivedCell::new(0, ctx.error_reporter());
        let source = input.clone();
        output.bind([input.dependency()], move || {
            Ok::<_, anyhow::Error>(source.get_val())
        });
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            output.bind([output.dependency()], || Ok::<_, anyhow::Error>(99));
        }));
        assert!(attempt.is_err());
        input.set(8);
        assert_eq!(output.get_val(), 8);
    });
}
