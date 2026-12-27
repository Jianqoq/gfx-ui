//! Compiled SVG morphs, normalized stroke drawing, and native visual movement share one clock.
use super::*;
use crate::{
    elements::{CanvasScene, CanvasView, Svg},
    motion::{MotionValue, SvgPathData},
    rendering::backend::{
        FillRule, PaintColor, RENDER_TOLERANCE,
        kurbo::{Affine, BezPath, Cap, Stroke},
    },
    var::State,
};
use std::{cell::RefCell, rc::Rc};

#[component(hierarchy:root {path})]
struct SvgFixture {
    #[child]
    root: Rect,
    #[child]
    path: Motion<CanvasView>,
}
struct Draw {
    path: BezPath,
    length: f64,
    stroke: [f64; 3],
}
pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    verify_leaf_origin(gpu, window);
    verify_thin_svg_coverage(gpu, window);
    with_build_context(|build| {
        let mut view = SvgFixture::build(build).unwrap();
        view.root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        view.path
            .position(absolute())
            .width(px(140.0))
            .height(px(60.0));
        let from = SvgPathData::parse("M10 10 L110 10").unwrap();
        let to = SvgPathData::parse("M10 30 L110 30").unwrap();
        let draw = Rc::new(RefCell::new(Draw {
            path: from.path().clone(),
            length: from.length(),
            stroke: [0.0, 1.0, 0.0],
        }));
        let input = draw.clone();
        let painter = CanvasScene::new(move |canvas, _| {
            let input = input.borrow();
            let [length, spacing, offset] = input.stroke;
            let dash = gfx_motion::svg::PathStroke::normalized(length, spacing, offset)
                .and_then(|stroke| stroke.resolve(input.length))
                .map_err(anyhow::Error::from)?;
            // SVG defaults to butt caps. Kurbo now correctly paints a dot for a
            // zero-length dash with its default round caps, including at time zero.
            let mut stroke = Stroke::new(4.0).with_caps(Cap::Butt);
            if !dash.is_solid() {
                stroke = stroke.with_dashes(dash.offset, dash.pattern);
            }
            canvas.push_stroke(
                input.path.clone(),
                stroke,
                PaintColor::from_rgba8(255, 0, 0, 255),
                Affine::IDENTITY,
                FillRule::NonZero,
                RENDER_TOLERANCE,
            );
            Ok(())
        });
        let scene = State::new(painter.clone());
        view.path.view.scene(&scene);
        let output = draw.clone();
        let changed = scene.clone();
        let publish = painter.clone();
        let transition = tween(100.0).easing(Ease::Linear);
        let handle = build
            .motion(view.path.id())
            .unwrap()
            .animate_svg_path(
                from,
                to,
                transition,
                move |sample| {
                    let mut draw = output.borrow_mut();
                    draw.path = sample.path().clone();
                    draw.length = sample.length();
                    drop(draw);
                    changed.set(publish.clone());
                    Ok(())
                },
                None,
            )
            .unwrap();
        let length = MotionValue::new(0.0).unwrap();
        let spacing = MotionValue::new(1.0).unwrap();
        let offset = MotionValue::new(0.0).unwrap();
        let inputs = [length.clone(), spacing, offset];
        build
            .motion(view.path.id())
            .unwrap()
            .bind_values(&inputs, move |values| {
                draw.borrow_mut().stroke = values.try_into().unwrap();
                scene.set(painter.clone());
                Ok(())
            })
            .unwrap();
        // Retain the constant input values as well as the animated path length.
        let length_handle = build
            .motion(view.path.id())
            .unwrap()
            .animate(&length, 1.0, transition)
            .unwrap();
        view.path
            .configure_motion(
                build,
                MotionProps::new()
                    .initial(visual().x(0.0))
                    .animate(visual().x(20.0))
                    .transition(transition),
            )
            .unwrap();
        build.motion_manager.pause_all();
        let nodes = crate::testing::layout_node_count(build);
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for elapsed in [0, 25, 50, 75, 100] {
                build
                    .motion_manager
                    .seek_component_animations(&view.path.id(), Duration::from_millis(elapsed))
                    .unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
                assert_eq!(crate::testing::layout_node_count(build), nodes);
                let p = elapsed as f64 / 100.0;
                let y = 10.0 + 20.0 * p;
                let left = 10.0 + 20.0 * p;
                assert!(
                    view.path
                        .contains_point(((20.0 * p + 70.0) as f32, 40.0))
                        .unwrap()
                );
                assert!(
                    !view
                        .path
                        .contains_point(((-1.0 + 20.0 * p) as f32, 40.0))
                        .unwrap()
                );
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(view.as_mut())
                });
                let pixel = |x: f64| {
                    let index = (((y * f64::from(dpi)) as u32 * frames.size.0
                        + (x * f64::from(dpi)) as u32)
                        * 4) as usize;
                    &image.rgba8()[index..index + 4]
                };
                assert_eq!(
                    pixel(left + 50.0 * p),
                    if elapsed == 0 {
                        &[0, 0, 0, 255]
                    } else {
                        &[255, 0, 0, 255]
                    },
                    "SVG at {elapsed}ms dpi {dpi}"
                );
                assert_eq!(pixel(left + 100.0 * p + 5.0), &[0, 0, 0, 255]);
            }
        }
        view.drop_widget(build).unwrap();
        assert!(!handle.is_alive());
        assert!(!length_handle.is_alive());
        assert!(!build.motion_manager.has_running_animations());
    });
}

#[component(hierarchy:root {arc})]
struct ThinSvg {
    #[child]
    root: Rect,
    #[child]
    arc: Svg,
}

fn verify_thin_svg_coverage(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut view = ThinSvg::build(build).unwrap();
        view.root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        view.arc
            .position(absolute())
            .inset_left(px(48.0))
            .inset_top(px(16.0))
            .pixel_snap(true);
        view.arc.data(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="M21 12a9 9 0 1 1-6.219-8.56" fill="none" stroke="white" stroke-width="2" stroke-linecap="round"/></svg>"#).unwrap();

        for dpi in [1.0_f32, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for width in [10.0_f32, 16.0, 32.0] {
                let height = width.max(16.0);
                view.arc.width(px(width)).height(px(height));
                let center = (f64::from(width) / 2.0, f64::from(height) / 2.0);
                for degrees in [0.0_f64, 45.0, 90.0] {
                    view.arc.translate(
                        Affine::translate(center)
                            * Affine::rotate(degrees.to_radians())
                            * Affine::translate((-center.0, -center.1)),
                    );
                    settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
                    let image = frames.capture(gpu, window, build, None, |ctx| {
                        ctx.render_widget_tree(view.as_mut())
                    });
                    let ink: u32 = image
                        .rgba8()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|pixel| u32::from(pixel[0]))
                        .sum();
                    let area = f64::from(ink) / (255.0 * f64::from(dpi).powi(2));
                    // Arc length × stroke width plus the two semicircular caps, in CSS px².
                    // A 0.25px flattening tolerance drops about 7% of this outline at 10px.
                    let expected = (288.0_f64.to_radians() * 9.0 * 2.0 + std::f64::consts::PI)
                        * (f64::from(width) / 24.0).powi(2);
                    assert!(
                        (area - expected).abs() <= expected * 0.02,
                        "SVG at {width}px, DPI {dpi}, {degrees}° covers {area:.3}px², expected {expected:.3}px²"
                    );
                }
            }
        }
    });
}

fn verify_leaf_origin(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        let mut view = SvgFixture::build(build).unwrap();
        view.root
            .width(px(160.0))
            .height(px(80.0))
            .color(Color::BLACK);
        view.path
            .position(absolute())
            .width(px(160.0))
            .height(px(80.0));
        let path = SvgPathData::parse("M50 20 L70 20 L70 30 L50 30 Z").unwrap();
        let matrix = Rc::new(RefCell::new(Affine::IDENTITY));
        let displayed = matrix.clone();
        let geometry = path.clone();
        let painter = CanvasScene::new(move |canvas, _| {
            canvas.push_path(
                geometry.path().clone(),
                PaintColor::from_rgba8(255, 0, 0, 255),
                *displayed.borrow(),
                FillRule::NonZero,
                RENDER_TOLERANCE,
            );
            Ok(())
        });
        let scene = State::new(painter.clone());
        view.path.view.scene(&scene);
        let angle = MotionValue::new(0.0).unwrap();
        build
            .motion(view.path.id())
            .unwrap()
            .bind_values(std::slice::from_ref(&angle), move |values| {
                let candidate = path
                    .transform(crate::motion::SvgTransform {
                        rotate: values[0],
                        ..Default::default()
                    })
                    .map_err(|_| gfx_motion::Error::OutputRejected)?;
                *matrix.borrow_mut() = candidate;
                scene.set(painter.clone());
                Ok(())
            })
            .unwrap();
        let handle = build
            .motion(view.path.id())
            .unwrap()
            .animate(&angle, 90.0, tween(100.0).easing(Ease::Linear))
            .unwrap();
        handle.pause().unwrap();
        for dpi in [1.0, 1.25, 2.0] {
            let mut frames = Frames::new(gpu, dpi);
            for time in [0, 50, 100] {
                handle.seek(f64::from(time)).unwrap();
                build.motion_manager.update_animations().unwrap();
                settled_semantic_snapshot(view.as_mut(), build, (160.0, 80.0)).unwrap();
                let image = frames.capture(gpu, window, build, None, |ctx| {
                    ctx.render_widget_tree(view.as_mut())
                });
                let pixel = |x: f32, y: f32| {
                    let index =
                        (((y * dpi) as u32 * frames.size.0 + (x * dpi) as u32) * 4) as usize;
                    &image.rgba8()[index..index + 4]
                };
                assert_eq!(
                    pixel(60.0, 25.0),
                    &[255, 0, 0, 255],
                    "leaf center stays fixed"
                );
                if time == 100 {
                    assert_eq!(pixel(60.0, 17.0), &[255, 0, 0, 255]);
                    assert_eq!(
                        pixel(92.0, 20.0),
                        &[0, 0, 0, 255],
                        "viewport origin must not leak into a leaf"
                    );
                }
            }
        }
        view.drop_widget(build).unwrap();
        assert!(!handle.is_alive());
    });
}
