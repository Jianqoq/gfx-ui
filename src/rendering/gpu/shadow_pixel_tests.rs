//! Gaussian and hard outer-shadow acceptance through the actual native render/capture path.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    elements::rect::{BackgroundClip, RectProps, render_rect_at, shadow::draw_rect_shadow},
    props::{BorderRadius, BorderWidths, RectShadow},
    rendering::{
        backend::{Canvas, PaintColor, Radius, kurbo::Rect},
        screenshot::ScreenshotRegion,
    },
};

pub(super) fn verify(gpu: &mut Gpu) {
    verify_layer_stack(gpu);
    verify_shadow_beneath_padding_border(gpu);
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    for dpi in [1.0_f32, 1.25, 2.0] {
        let size = ((160.0 * dpi) as u32, (100.0 * dpi) as u32);
        let mut renderer = gpu.create_renderer(size).unwrap();
        for sigma in [0.0, 1.0] {
            let mut canvas = Canvas::new(160, 100, dpi);
            canvas.push_rect(
                Rect::new(0.0, 0.0, 160.0, 100.0),
                Radius::ZERO,
                PaintColor::from_rgb8(128, 128, 128),
            );
            let props = RectProps {
                border_radius: BorderRadius::all(6.0).into(),
                shadows: Some(Box::new(
                    crate::elements::rect::shadow::stack::Shadows::single(
                        RectShadow::new(0.0, 1.0, sigma).outer(),
                        Brush::Solid(Color::BLACK),
                    ),
                )),
                ..RectProps::default()
            };
            draw_rect_shadow(&props, 20.0, 20.0, 80.0, 36.0, &mut canvas).unwrap();
            let target = gpu.capture_target(size).unwrap();
            let submission = renderer
                .render(
                    Scene::Immediate(&canvas),
                    &mut fonts,
                    &mut text,
                    target.target(),
                )
                .unwrap();
            let image = gpu
                .read_capture(
                    target,
                    ScreenshotRegion::new(0, 0, size.0, size.1),
                    submission,
                )
                .unwrap()
                .finish()
                .unwrap();
            let pixel = |x: f32, y: f32| {
                let x = (x * dpi).floor() as usize;
                let y = (y * dpi).floor() as usize;
                image.rgba8()[(y * size.0 as usize + x) * 4]
            };
            // A transparent surface must not acquire the shadow's black interior. Both a
            // displaced hard shadow and a Gaussian halo survive outside the original box.
            assert_eq!(
                pixel(60.0, 40.0),
                128,
                "dpi {dpi}, sigma {sigma}: missing knockout"
            );
            assert_eq!(pixel(5.0, 5.0), 128);
            if sigma == 0.0 {
                assert_eq!(pixel(60.0, 56.0), 0, "hard shadow lost at dpi {dpi}");
                assert_eq!(pixel(60.0, 58.0), 128);
            } else {
                assert!(pixel(60.0, 57.0) < 128, "Gaussian halo lost at dpi {dpi}");
                if dpi == 1.0 {
                    // Integral of a unit Gaussian beyond half a pixel is ~0.309. An exponential
                    // SDF decay gives ~0.607 and fails this actual composited-color assertion.
                    assert!((i16::from(pixel(60.0, 57.0)) - 89).abs() <= 2);
                }
            }
        }
    }
}

fn verify_shadow_beneath_padding_border(gpu: &mut Gpu) {
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    for (dpi, inner_edge) in [(1.0_f32, 128_u8), (1.25, 96), (2.0, 128)] {
        let size = ((160.0 * dpi) as u32, (100.0 * dpi) as u32);
        let mut renderer = gpu.create_renderer(size).unwrap();
        let mut canvas = Canvas::new(160, 100, dpi);
        canvas.push_rect(
            Rect::new(0.0, 0.0, 160.0, 100.0),
            Radius::ZERO,
            PaintColor::from_rgb8(128, 128, 128),
        );
        let cases = [
            (8.0, Color::WHITE, BackgroundClip::PaddingBox),
            (
                44.0,
                Color::rgba(255, 255, 255, 0.5),
                BackgroundClip::PaddingBox,
            ),
            (80.0, Color::WHITE, BackgroundClip::BorderBox),
            (116.0, Color::TRANSPARENT, BackgroundClip::PaddingBox),
        ];
        for (x, color, clip) in cases {
            let mut props = RectProps {
                color: Brush::Solid(color).into(),
                border_radius: BorderRadius::all(6.0).into(),
                border_widths: BorderWidths::all(2.0),
                background_clip: clip.into(),
                shadows: Some(Box::new(
                    crate::elements::rect::shadow::stack::Shadows::single(
                        RectShadow::new(0.0, 1.0, 0.0).outer(),
                        Brush::Solid(Color::BLACK),
                    ),
                )),
                ..Default::default()
            };
            props.set_size(28.0, 36.0);
            render_rect_at(&mut props, true, &mut canvas, x, 20.0, false).unwrap();
        }

        let target = gpu.capture_target(size).unwrap();
        let receipt = renderer
            .render(
                Scene::Immediate(&canvas),
                &mut fonts,
                &mut text,
                target.target(),
            )
            .unwrap();
        let image = gpu
            .read_capture(target, ScreenshotRegion::new(0, 0, size.0, size.1), receipt)
            .unwrap()
            .finish()
            .unwrap();
        // The pinned Chromium profile covers the inner border pixel, the outer border
        // pixel, and the exterior shadow. At 1.25x the inner sample straddles the clip.
        for (x, expected) in [
            (22.0_f32, [inner_edge, 0, 0, 128]),
            (58.0, [128, 128, 0, 128]),
            (94.0, [255, 255, 0, 128]),
            (130.0, [128, 128, 0, 128]),
        ] {
            let sample = |y: f32| {
                let x = (x * dpi).floor() as usize;
                let y = (y * dpi).floor() as usize;
                image.rgba8()[(y * size.0 as usize + x) * 4]
            };
            let actual = [54.5, 55.5, 56.5, 60.0].map(sample);
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(actual, expected)| actual.abs_diff(expected) <= 2),
                "dpi {dpi} at x={x}: native {actual:?}, Chromium {expected:?}"
            );
        }
    }
}

fn verify_layer_stack(gpu: &mut Gpu) {
    use crate::elements::rect::{RectShadowLayer, shadow::stack::Shadows};
    for dpi in [1.0_f32, 1.25, 2.0] {
        let size = ((160.0 * dpi) as u32, (100.0 * dpi) as u32);
        let mut renderer = gpu.create_renderer(size).unwrap();
        let mut canvas = Canvas::new(160, 100, dpi);
        canvas.push_rect(
            Rect::new(0.0, 0.0, 160.0, 100.0),
            Radius::ZERO,
            PaintColor::from_rgb8(128, 128, 128),
        );
        let props = RectProps {
            shadows: Some(Box::new(Shadows::Layers(
                vec![
                    RectShadowLayer::new(
                        RectShadow::new(0.0, 0.0, 0.0).outer().spread(6.0),
                        Color::rgba(255, 0, 0, 0.5),
                    ),
                    RectShadowLayer::new(
                        RectShadow::new(0.0, 0.0, 0.0).outer().spread(12.0),
                        Color::rgba(0, 0, 255, 0.5),
                    ),
                ]
                .into(),
            ))),
            ..Default::default()
        };
        draw_rect_shadow(&props, 40.0, 20.0, 60.0, 30.0, &mut canvas).unwrap();
        let target = gpu.capture_target(size).unwrap();
        let mut fonts = tileink::TextFontSystem::new();
        let mut text = tileink::TextContext::new();
        let receipt = renderer
            .render(
                Scene::Immediate(&canvas),
                &mut fonts,
                &mut text,
                target.target(),
            )
            .unwrap();
        let image = gpu
            .read_capture(target, ScreenshotRegion::new(0, 0, size.0, size.1), receipt)
            .unwrap()
            .finish()
            .unwrap();
        for (x, y, expected) in [
            (36.0, 35.0, [160_u8, 32, 96]),
            (30.0, 35.0, [64, 64, 192]),
            (60.0, 35.0, [128, 128, 128]),
            (5.0, 5.0, [128, 128, 128]),
        ] {
            let offset =
                (((y * dpi).floor() as usize) * size.0 as usize + (x * dpi).floor() as usize) * 4;
            let pixel = &image.rgba8()[offset..offset + 3];
            assert!(
                pixel
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (i16::from(*a) - i16::from(b)).abs() <= 2),
                "dpi={dpi} point={x}/{y} actual={pixel:?} expected={expected:?}"
            );
        }
    }
}
