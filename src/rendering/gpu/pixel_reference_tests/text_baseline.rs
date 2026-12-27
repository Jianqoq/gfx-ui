//! Compare fitted text with directly positioned native glyph masks, not filtered images.
use super::*;
use crate::{rendering::backend::PaintColor, text::TextBaselineFit};
use peniko::kurbo::Point;

#[component(hierarchy: root { label })]
struct BaselineFixture {
    #[child]
    root: Rect,
    #[child]
    label: Text,
}

pub(super) fn verify(gpu: &mut Gpu, window: &PlatformWindow) {
    with_build_context(|build| {
        build.set_pixel_align(true);
        let mut view = BaselineFixture::build(build).unwrap();
        view.root
            .width(px(240.))
            .height(px(120.))
            .color(Color::TRANSPARENT);
        view.label
            .position(absolute())
            .inset_left(px(20.))
            .inset_top(px(54.5))
            .width(px(96.))
            .font_size(14.)
            .line_height(19.625)
            .color(Color::WHITE)
            .text("AL\nZX".to_owned());
        let mut reproduced_legacy_difference = false;
        for dpi in [1., 1.25, 1.5, 2.] {
            view.label.baseline_fit(TextBaselineFit::ContentOrigin);
            semantic_snapshot(view.as_mut(), build, (240., 120.)).unwrap();
            let geometry = view
                .label
                .with_prepared_layout(|text| (text.revision(), text.content_to_window()))
                .unwrap();
            let mut frames = Frames::new(gpu, dpi);
            let expected = frames.record_with(window, build, None, |ctx| {
                view.label
                    .with_prepared_layout(|prepared| {
                        let origin = prepared.content_to_window().as_coeffs();
                        let baselines: Vec<_> = prepared.runs().map(|run| run.line_y).collect();
                        assert_eq!(baselines.len(), 2);
                        let runs = ctx.text_context.layout_runs_filtered(
                            ctx.font_system,
                            prepared.runs(),
                            |_, _| true,
                        );
                        let dpr = f64::from(dpi);
                        for run in runs {
                            let y = f64::from(baselines[run.line]);
                            let baseline = (((origin[5] + y + 0.5).floor() * dpr) + 0.5).floor();
                            // The native layout format packs the source glyph position at
                            // quarter units. Position its prepared mask directly in device space.
                            let prepared_y = (y * 4.0).round() / 4.0;
                            ctx.target_canvas.push_text_layout(
                                &run.layout,
                                Point::new(origin[4], baseline / dpr - prepared_y),
                                tileink::Brush::Solid(PaintColor::WHITE),
                            );
                        }
                    })
                    .unwrap();
                Recording::Continue(())
            });
            let expected = frames.capture(gpu, Scene::Immediate(&expected));
            assert!(
                expected
                    .rgba8()
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .any(|&alpha| alpha != 0)
            );
            let legacy = frames.record_with(window, build, None, |ctx| {
                ctx.render_widget_tree(view.as_mut())
            });
            let legacy = frames.capture(gpu, Scene::Immediate(&legacy));
            reproduced_legacy_difference |= legacy.rgba8() != expected.rgba8();

            view.label.baseline_fit(TextBaselineFit::LayoutThenDevice);
            semantic_snapshot(view.as_mut(), build, (240., 120.)).unwrap();
            assert_eq!(
                view.label
                    .with_prepared_layout(|text| (text.revision(), text.content_to_window())),
                Some(geometry)
            );
            let immediate = frames.record_with(window, build, None, |ctx| {
                ctx.render_widget_tree(view.as_mut())
            });
            let immediate = frames.capture(gpu, Scene::Immediate(&immediate));
            assert!(
                immediate.rgba8() == expected.rgba8(),
                "{dpi} immediate mask"
            );

            let mut recorder = RetainedFrameRecorder::new((240, 120), dpi);
            let retained = frames.record_with(window, build, Some(&mut recorder), |ctx| {
                ctx.render_widget_tree(view.as_mut())
            });
            let mut scene = RetainedUiScene::new(retained.surface()).unwrap();
            scene.apply(recorder.finish(retained).unwrap()).unwrap();
            let retained = frames.capture(gpu, Scene::Retained(scene.scene()));
            assert!(retained.rgba8() == expected.rgba8(), "{dpi} retained mask");
        }
        assert!(
            reproduced_legacy_difference,
            "the fixture must reproduce the origin-fit error"
        );
    });
}
