//! Real Gaussian backdrop sampling, clipping, sharp foreground and opacity acceptance.
use super::{Gpu, renderer::Scene};
use crate::{
    Brush, Color,
    elements::rect::{RectProps, render_rect_at},
    props::{BorderRadius, BorderWidths},
    rendering::{
        backend::{
            Canvas, Filter, PaintColor, Radius, Region,
            kurbo::{Affine, Rect, Shape},
        },
        screenshot::ScreenshotRegion,
    },
};

pub(super) fn verify(gpu: &mut Gpu) {
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    for dpi in [1.0_f32, 1.25, 2.0] {
        let size = ((160.0 * dpi) as u32, (100.0 * dpi) as u32);
        let mut renderer = gpu.create_renderer(size).unwrap();
        for sigma in [0.0_f32, 4.0] {
            for opacity in [1.0_f32, 0.5] {
                for shade in [0.0_f32, 0.25] {
                    let mut canvas = Canvas::new(160, 100, dpi);
                    canvas.push_rect(
                        Rect::new(0.0, 0.0, 160.0, 100.0),
                        Radius::ZERO,
                        PaintColor::BLACK,
                    );
                    canvas.push_rect(
                        Rect::new(80.0, 0.0, 160.0, 100.0),
                        Radius::ZERO,
                        PaintColor::WHITE,
                    );
                    let region = Rect::new(80.0, 20.0, 140.0, 80.0);
                    let combined = opacity < 1.0 && sigma > 0.0;
                    if combined {
                        canvas.push_backdrop_layer_with_opacity(
                            Filter::Blur {
                                std_dev_x: sigma,
                                std_dev_y: sigma,
                                sampling: Default::default(),
                            },
                            Region::rect(
                                region,
                                Radius {
                                    top_left: 12.0,
                                    top_right: 12.0,
                                    bottom_left: 12.0,
                                    bottom_right: 12.0,
                                },
                            ),
                            opacity,
                        );
                    } else if opacity < 1.0 {
                        canvas.push_opacity_layer(
                            region.to_path(0.1),
                            Affine::IDENTITY,
                            0.1,
                            opacity,
                        );
                    }
                    let mut props = RectProps {
                        border_radius: BorderRadius::all(12.0).into(),
                        border_widths: BorderWidths::all(1.0),
                        border_color: Brush::Solid(Color::rgb(255, 0, 0)).into(),
                        backdrop_blur: (!combined).then(|| sigma.into()),
                        ..Default::default()
                    };
                    props.base.set_size(60.0, 60.0);
                    props
                        .color
                        .set_value(Brush::Solid(Color::rgba(0, 0, 0, shade)));
                    render_rect_at(&mut props, true, &mut canvas, 80.0, 20.0, false).unwrap();
                    if opacity < 1.0 {
                        canvas.pop_layer();
                    }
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
                        &image.rgba8()[(y * size.0 as usize + x) * 4..][..4]
                    };
                    let tag = format!("dpi {dpi}, sigma {sigma}, opacity {opacity}, shade {shade}");
                    assert_eq!(pixel(79.0, 50.0), [0, 0, 0, 255], "outside clip: {tag}");
                    assert_eq!(pixel(80.0, 10.0), [255; 4], "outside clip: {tag}");
                    assert_eq!(pixel(80.0, 20.0), [255; 4], "rounded knockout: {tag}");
                    // Sample away from the border. The kernel must read the black source just
                    // outside the rounded output clip, rather than blurring a pre-clipped crop.
                    let source = if sigma == 0.0 {
                        255.0
                    } else {
                        let ratio = ((2.0 * dpi).floor() / dpi + 0.5 / dpi) / sigma;
                        let step = ratio / 64.0;
                        let integral: f32 = (0..64)
                            .map(|i| {
                                let x = (i as f32 + 0.5) * step;
                                (-0.5 * x * x).exp() * step
                            })
                            .sum();
                        255.0 * (0.5 + integral / (2.0 * std::f32::consts::PI).sqrt())
                    };
                    let alpha = f32::from(Color::rgba(0, 0, 0, shade).a) / 255.0;
                    let expected = 255.0 * (1.0 - opacity) + source * (1.0 - alpha) * opacity;
                    let actual = pixel(82.0, 50.0);
                    assert!(
                        (f32::from(actual[0]) - expected).abs() <= 5.0,
                        "Gaussian backdrop {actual:?}, expected {expected}: {tag}"
                    );
                    assert_eq!(actual[0], actual[1], "border bled into background: {tag}");
                    assert_eq!(actual[1], actual[2], "border bled into background: {tag}");
                    if dpi == 1.0 {
                        let edge = pixel(139.0, 50.0);
                        let expected = 255.0 * (1.0 - opacity);
                        assert_eq!(
                            (edge[0], edge[3]),
                            (255, 255),
                            "foreground border blurred: {tag}"
                        );
                        assert!(
                            (f32::from(edge[1]) - expected).abs() <= 1.0,
                            "foreground border blurred: {tag}"
                        );
                        assert_eq!(edge[1], edge[2], "foreground border blurred: {tag}");
                    }
                }
            }
        }
    }
}

pub(super) fn verify_saturation_preserves_gaussian_halo(gpu: &mut Gpu) {
    let size = (432, 402);
    let mut canvas = Canvas::new(size.0, size.1, 1.0);
    canvas.push_rect(
        Rect::new(0.0, 0.0, 432.0, 402.0),
        Radius::ZERO,
        PaintColor::BLACK,
    );
    canvas.push_rect(
        Rect::new(210.0, 0.0, 432.0, 402.0),
        Radius::ZERO,
        PaintColor::WHITE,
    );
    let mut props = RectProps {
        backdrop_blur: Some(40.0.into()),
        backdrop_saturation: Some(1.5.into()),
        ..Default::default()
    };
    props.base.set_size(144.0, 92.0);
    props.color.set_value(Brush::Solid(Color::TRANSPARENT));
    render_rect_at(&mut props, true, &mut canvas, 144.0, 140.0, false).unwrap();
    let mut renderer = gpu.create_renderer(size).unwrap();
    let target = gpu.capture_target(size).unwrap();
    let submission = renderer
        .render(
            Scene::Immediate(&canvas),
            &mut tileink::TextFontSystem::new(),
            &mut tileink::TextContext::new(),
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
    let gray = |x: usize, y: usize| image.rgba8()[(y * size.0 as usize + x) * 4];
    // The blur has to sample through both sides of the output clip. A cropped
    // intermediate becomes translucent and exposes the original step on top.
    assert_eq!((gray(209, 139), gray(210, 139)), (0, 255));
    for y in [141, 155, 186, 230] {
        let (left, right) = (gray(209, y), gray(210, y));
        assert!(
            (120..=135).contains(&left) && (120..=135).contains(&right),
            "background step survived chained blur at y={y}: {left}, {right}"
        );
    }
}

pub(super) fn verify_shadow_exclusion(gpu: &mut Gpu) {
    let mut canvas = Canvas::new(160, 100, 1.0);
    canvas.push_rect(
        Rect::new(0.0, 0.0, 160.0, 100.0),
        Radius::ZERO,
        PaintColor::from_rgb8(128, 128, 128),
    );
    let mut props = RectProps {
        shadows: Some(Box::new(
            crate::elements::rect::shadow::stack::Shadows::single(
                crate::props::RectShadow::new(0.0, 1.0, 1.0).outer(),
                Brush::Solid(Color::BLACK),
            ),
        )),
        backdrop_blur: Some(4.0.into()),
        ..Default::default()
    };
    props.base.set_size(80.0, 36.0);
    render_rect_at(&mut props, true, &mut canvas, 20.0, 20.0, false).unwrap();
    let mut renderer = gpu.create_renderer((160, 100)).unwrap();
    let mut fonts = tileink::TextFontSystem::new();
    let mut text = tileink::TextContext::new();
    let target = gpu.capture_target((160, 100)).unwrap();
    let submission = renderer
        .render(
            Scene::Immediate(&canvas),
            &mut fonts,
            &mut text,
            target.target(),
        )
        .unwrap();
    let image = gpu
        .read_capture(target, ScreenshotRegion::new(0, 0, 160, 100), submission)
        .unwrap()
        .finish()
        .unwrap();
    let pixel = |x: usize, y: usize| image.rgba8()[(y * 160 + x) * 4];
    assert_eq!(
        pixel(21, 38),
        128,
        "a backdrop captured the surface's own shadow"
    );
    assert!(
        pixel(19, 38) < 128,
        "the surface shadow was removed instead of excluded from its backdrop input"
    );
}
