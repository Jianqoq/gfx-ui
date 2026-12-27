//! Native acceptance: the same declared surface clips owned and externally composed children.
use gfx_ui::{
    Color,
    app::{AppRunner, Window, WindowConfig, WindowFlags},
    automation::{AutomationScenario, Screenshot},
    build::{BuildContext, Widget, WidgetInit},
    elements::{DynChildren, Rect},
    layout::StyleExt,
    macros::{app, component},
    prelude::*,
    props::{BorderRadius, BorderWidths},
};
use std::time::Duration;
#[component(hierarchy:root)]
struct Surface {
    #[child]
    root: DynChildren,
}
#[component(hierarchy:root {left {left_static left_portal} right {right_static right_portal}})]
struct Scene {
    #[child]
    root: Rect,
    #[child]
    left: Surface,
    #[child]
    left_static: Rect,
    #[child]
    #[portal]
    left_portal: Rect,
    #[child]
    right: Surface,
    #[child]
    right_static: Rect,
    #[child]
    #[portal]
    right_portal: Rect,
}
impl WidgetInit for Scene {
    type Args<'a> = ();
    fn init(self: &mut Box<Self>, _: &mut BuildContext, _: ()) -> anyhow::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .color(Color::WHITE);
        for (surface, x, clip) in [
            (&mut self.left, 40.0, true),
            (&mut self.right, 240.0, false),
        ] {
            surface
                .root
                .position(absolute())
                .inset_left(px(x))
                .inset_top(px(40.0))
                .width(px(100.0))
                .height(px(100.0))
                .clip_children(clip);
            surface
                .root
                .surface_mut()
                .color(Color::WHITE)
                .border_widths(BorderWidths::all(4.0))
                .border_color(Color::BLACK)
                .border_radius(BorderRadius::all(20.0));
            surface.root.handle().push_with::<Rect, _>(|child, _| {
                child
                    .position(absolute())
                    .inset_left(px(-10.0))
                    .inset_top(px(-10.0))
                    .width(px(140.0))
                    .height(px(50.0))
                    .color(Color::rgba(225, 70, 50, 1.0));
                Ok(())
            })?;
        }
        for (child, id) in [
            (&mut self.left_static, "left-static"),
            (&mut self.right_static, "right-static"),
        ] {
            child
                .position(absolute())
                .inset_left(px(-10.0))
                .inset_top(px(50.0))
                .width(px(140.0))
                .height(px(80.0))
                .color(Color::rgba(45, 175, 100, 1.0))
                .automation_id(id);
        }
        for portal in [&mut self.left_portal, &mut self.right_portal] {
            portal
                .position(absolute())
                .inset_left(px(150.0))
                .inset_top(px(0.0))
                .width(px(30.0))
                .height(px(30.0))
                .color(Color::rgba(155, 80, 210, 1.0));
        }
        Ok(())
    }
}
#[app(hierarchy:window,args:())]
struct ClipTest {
    window: Window<Scene>,
}
fn assert_pixel(image: &Screenshot, x: u32, y: u32, expected: [u8; 3]) {
    let index = ((y * image.width() + x) * 4) as usize;
    let actual = &image.rgba8()[index..index + 3];
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(&a, b)| a.abs_diff(b) <= 1),
        "pixel ({x},{y}): {actual:?}, expected {expected:?}"
    );
}
fn main() -> anyhow::Result<()> {
    #[cfg(feature = "vulkan")]
    gfx_ui::testing::prepare_vulkan_test_process();
    let window = Window::new(WindowConfig {
        title: "Declared clipping: left; overflow visible: right".into(),
        width: 440,
        height: 220,
        pixel_align: false,
        default_font: Some(gfx_ui::text::Family::SansSerif),
        base_color: Color::WHITE,
        flags: WindowFlags::default() | WindowFlags::OPEN_ON_START,
        ..Default::default()
    });
    let scenario = AutomationScenario::new("declared-child-clips").step(
        "real static/dynamic, padding-box, rounded and portal paint",
        |ui| async move {
            ui.wait_for_id("left-static").visible().await?;
            ui.wait_until_idle(Duration::from_secs(2)).await?;
            let image = ui.screenshot_full().await?;
            assert_eq!((image.width(), image.height()), (440, 220));
            for (x, y, color) in [
                (43, 43, [255, 255, 255]),
                (41, 80, [0, 0, 0]),
                (155, 70, [255, 255, 255]),
                (80, 155, [255, 255, 255]),
                (80, 70, [225, 70, 50]),
                (80, 110, [45, 175, 100]),
                (355, 70, [225, 70, 50]),
                (280, 155, [45, 175, 100]),
                (200, 50, [155, 80, 210]),
                (400, 50, [155, 80, 210]),
            ] {
                assert_pixel(&image, x, y, color);
            }
            if let Some(path) = std::env::var_os("GFX_CHILD_CLIP_CAPTURE_PATH") {
                image.save(path)?;
            }
            Ok(())
        },
    );
    let window = window.spawn_automation_test(1, scenario);
    AppRunner::new(ClipTest { window }).run(())
}
