use super::*;
use std::cell::RefCell;

#[test]
fn svg_native_coordinate_overflow_rejects_before_publishing_geometry() {
    assert!(SvgPathData::parse("M0 0 L1e100 1").is_err());
    let plan = SvgPathMorph::new(
        SvgPathData::parse("M0 0 L10 10").unwrap(),
        SvgPathData::parse("M10 10 L20 20").unwrap(),
    );
    let mut buffer = plan.buffer();
    plan.sample_into(0.5, &mut buffer).unwrap();
    let accepted = buffer.path().clone();
    let length = buffer.length();
    assert!(plan.sample_into(f64::from(f32::MAX), &mut buffer).is_err());
    assert_eq!(buffer.path(), &accepted);
    assert_eq!(buffer.length(), length);
}
include!("fixtures.rs");
#[test]
fn normalized_native_svg_morphs_match_pinned_complex_mixer() {
    for &(from, to, p, expected) in MORPHS {
        let plan = SvgPathMorph::new(
            SvgPathData::parse(from).unwrap(),
            SvgPathData::parse(to).unwrap(),
        );
        let mut buffer = plan.buffer();
        plan.sample_into(p, &mut buffer).unwrap();
        let expected = BezPath::from_svg(expected).unwrap();
        assert_eq!(
            buffer.path().elements().len(),
            expected.elements().len(),
            "{from} -> {to} at {p}"
        );
        // Motion serializes complex lanes to five decimals. Production keeps f64 geometry;
        // parsing the reference string here must not introduce that rounding into the sampler.
        let actual = SvgPathData::from_path(buffer.path().clone()).unwrap();
        let expected = SvgPathData::from_path(expected).unwrap();
        for (&a, &b) in actual.0.numbers.iter().zip(&expected.0.numbers) {
            assert!((a - b).abs() < 5.1e-6, "{from} -> {to} at {p}: {a} != {b}");
        }
    }
}
#[test]
fn tween_mirror_reverses_the_compiled_command_template() {
    use crate::{build::Widget, elements::Rect, testing::with_build_context};
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let from = SvgPathData::parse("M0 0 L10 10 L20 20").unwrap();
        let to = SvgPathData::parse("M10 10 L20 20").unwrap();
        let accepted = Rc::new(RefCell::new(BezPath::new()));
        let output = accepted.clone();
        let mut transition = gfx_motion::tween(100.0).easing(gfx_motion::Ease::Linear);
        transition.playback.repeat = Some(1);
        transition.playback.repeat_type = gfx_motion::Repeat::Mirror;
        let handle = ctx
            .motion(owner.id())
            .unwrap()
            .animate_svg_path(
                from.clone(),
                to.clone(),
                transition,
                move |path| {
                    *output.borrow_mut() = path.path().clone();
                    Ok(())
                },
                None,
            )
            .unwrap();
        handle.pause().unwrap();
        handle.seek(100.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(*accepted.borrow(), *to.path());
        handle.seek(125.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        // Root cause: a mirrored tween swaps string endpoints as well as progress.
        // The reversed numeric-count mismatch must switch to the original source template.
        assert_eq!(*accepted.borrow(), *from.path());
    });
}
#[test]
fn svg_commands_and_exponents_are_normalized_once_without_changing_geometry() {
    for source in [
        "",
        "M1e-6 2E+2 l3 -4 h5 v6 q1 2 3 4 t5 6 c1 2 3 4 5 6 s7 8 9 10z",
        "M0 0 A10 20 30 0 1 40 50 A20 10 -30 1 0 0 0Z",
    ] {
        let native = BezPath::from_svg(source).unwrap();
        let data = SvgPathData::parse(source).unwrap();
        assert_eq!(data.path(), &native);
    }
    assert!(SvgPathData::parse("M0 0 broken").is_err());
    assert!(
        SvgPathData::from_path(BezPath::from_vec(vec![
            crate::rendering::backend::kurbo::PathEl::LineTo(Point::ZERO)
        ]))
        .is_err()
    );
}
#[test]
fn svg_morphs_use_target_syntax_overshoot_and_motion_discrete_count_rules() {
    let from = SvgPathData::parse("M0 0 L10 10 L20 20").unwrap();
    let to = SvgPathData::parse("M10 10 L20 20").unwrap();
    let morph = SvgPathMorph::new(from.clone(), to.clone());
    let mut buffer = morph.buffer();
    morph.sample_into(1.5, &mut buffer).unwrap();
    assert_eq!(buffer.path(), &BezPath::from_svg("M15 15 L25 25").unwrap());
    let discrete = SvgPathMorph::new(to, from.clone());
    let mut buffer = discrete.buffer();
    discrete.sample_into(0.0, &mut buffer).unwrap();
    assert_ne!(buffer.path(), from.path());
    discrete.sample_into(f64::EPSILON, &mut buffer).unwrap();
    assert_eq!(buffer.path(), from.path());
}
#[test]
fn invalid_samples_keep_the_last_path_and_measured_length() {
    let morph = SvgPathMorph::new(
        SvgPathData::parse("M0 0L1 1").unwrap(),
        SvgPathData::parse("M10 10L20 20").unwrap(),
    );
    let mut buffer = morph.buffer();
    morph.sample_into(0.5, &mut buffer).unwrap();
    let accepted = buffer.path().clone();
    let length = buffer.length();
    for progress in [f64::NAN, 1e308] {
        assert!(morph.sample_into(progress, &mut buffer).is_err());
        assert_eq!(buffer.path(), &accepted);
        assert_eq!(buffer.length(), length);
    }
    morph.sample_into(1.0, &mut buffer).unwrap();
    assert_eq!(buffer.path(), &BezPath::from_svg("M10 10L20 20").unwrap());
}
#[test]
fn empty_svg_paths_are_valid_nonpainting_endpoints() {
    let morph = SvgPathMorph::new(
        SvgPathData::parse("M0 0L10 10").unwrap(),
        SvgPathData::parse("").unwrap(),
    );
    let mut buffer = morph.buffer();
    morph.sample_into(0.0, &mut buffer).unwrap();
    assert!(buffer.path().elements().is_empty());
    assert_eq!(buffer.length(), 0.0);
}

#[test]
fn native_svg_spring_uses_nonnumeric_domain_and_cancel_rewinds() {
    use crate::{build::Widget, elements::Rect, testing::with_build_context};
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let path = Rc::new(RefCell::new(BezPath::new()));
        let output = path.clone();
        let transition = gfx_motion::spring();
        let handle = ctx
            .motion(owner.id())
            .unwrap()
            .animate_svg_path(
                SvgPathData::parse("M0 0 L10 10").unwrap(),
                SvgPathData::parse("M20 20 L30 30").unwrap(),
                transition,
                move |value| {
                    *output.borrow_mut() = value.path().clone();
                    Ok(())
                },
                None,
            )
            .unwrap();
        handle.pause().unwrap();
        handle.seek(100.0).unwrap();
        ctx.motion_manager.update_animations().unwrap();
        let p = transition
            .generator(0.0, 100.0, 0.0)
            .unwrap()
            .sample(100.0)
            .unwrap()
            .value
            / 100.0;
        let second = mix_number(10.0, 30.0, p);
        let expected =
            BezPath::from_svg(&format!("M{} {} L{second} {second}", 20.0 * p, 20.0 * p)).unwrap();
        assert_eq!(*path.borrow(), expected);
        handle.cancel().unwrap();
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(*path.borrow(), BezPath::from_svg("M0 0 L10 10").unwrap());
        owner.drop_widget(ctx).unwrap();
        assert!(!handle.is_alive());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}

#[test]
fn rejected_svg_output_defers_completion_and_owner_retirement_drops_captures() {
    use crate::{build::Widget, elements::Rect, testing::with_build_context};
    use std::cell::Cell;
    with_build_context(|ctx| {
        let mut owner = Rect::build(ctx).unwrap();
        let failure = Rc::new(Cell::new(true));
        let reject = failure.clone();
        let done = Rc::new(Cell::new(0));
        let complete = done.clone();
        let resource = Rc::new(());
        let captured = resource.clone();
        let handle = ctx
            .motion(owner.id())
            .unwrap()
            .animate_svg_path(
                SvgPathData::parse("M0 0 L10 10").unwrap(),
                SvgPathData::parse("M20 20 L30 30").unwrap(),
                gfx_motion::tween(100.0),
                move |_| {
                    std::hint::black_box(&captured);
                    if reject.get() {
                        Err(gfx_motion::Error::OutputRejected)
                    } else {
                        Ok(())
                    }
                },
                Some(Box::new(move || complete.set(complete.get() + 1))),
            )
            .unwrap();
        handle.complete().unwrap();
        assert!(ctx.motion_manager.update_animations().is_err());
        assert_eq!(done.get(), 0);
        failure.set(false);
        ctx.motion_manager.update_animations().unwrap();
        assert_eq!(done.get(), 1);
        owner.drop_widget(ctx).unwrap();
        assert_eq!(Rc::strong_count(&resource), 1);
        assert!(!handle.is_alive());
        assert!(!ctx.motion_manager.has_running_animations());
    });
}
