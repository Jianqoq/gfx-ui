//! Render the same authored cases as the Chromium comparison in a native window.
use gfx_ui::{
    Color,
    app::{AppRunner, Window, WindowConfig, WindowFlags},
    automation::AutomationScenario,
    build::{BuildContext, Widget, WidgetInit},
    elements::{DynChildren, Rect},
    layout::StyleExt,
    macros::{app, component},
    prelude::*,
    props::{BorderRadius, BorderStyle, BorderWidths},
};
use std::{path::PathBuf, sync::LazyLock, time::Duration};

static CASES: LazyLock<Vec<Case>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("fixtures/dashed-border-cases.json"))
        .expect("invalid dashed border fixture")
});

#[derive(serde::Deserialize, serde::Serialize)]
struct Case {
    name: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    widths: [f32; 4],
    alpha: f32,
}

#[derive(serde::Serialize)]
struct Capture {
    capture_completed: bool,
    boxes: Vec<serde_json::Value>,
    cases: &'static [Case],
}

#[component(hierarchy:root)]
struct Scene {
    #[child]
    root: DynChildren,
}
impl WidgetInit for Scene {
    type Args<'a> = ();
    fn init(self: &mut Box<Self>, _ctx: &mut BuildContext, _: ()) -> anyhow::Result<()> {
        self.root
            .width(px(900.))
            .height(px(950.))
            .surface_mut()
            .color(Color::WHITE);
        for case in CASES.iter() {
            self.root
                .handle()
                .push_with::<Rect, _>(move |r, _| {
                    r.position(absolute())
                        .inset_left(px(case.x))
                        .inset_top(px(case.y))
                        .width(px(case.width))
                        .height(px(case.height));
                    r.color(Color::WHITE)
                        .border_color(Color::rgba(40, 40, 40, case.alpha))
                        .border_radius(BorderRadius::all(case.radius));
                    r.border_widths(BorderWidths {
                        top: case.widths[0],
                        right: case.widths[1],
                        bottom: case.widths[2],
                        left: case.widths[3],
                    })
                    .border_style(BorderStyle::Dashed);
                    r.automation_id(&case.name);
                    Ok(())
                })
                .map_err(anyhow::Error::from)?;
        }
        Ok(())
    }
}
#[app(hierarchy:window,args:())]
struct BorderTest {
    window: Window<Scene>,
}
fn main() -> anyhow::Result<()> {
    #[cfg(feature = "vulkan")]
    gfx_ui::testing::prepare_vulkan_test_process();
    let window = Window::new(WindowConfig {
        title: "Native dashed borders".into(),
        width: 900,
        height: 950,
        pixel_align: false,
        default_font: Some(gfx_ui::text::Family::SansSerif),
        flags: WindowFlags::default() | WindowFlags::OPEN_ON_START,
        ..Default::default()
    });
    let scenario = AutomationScenario::new("dashed-borders").step(
        "Capture patterned rectangles",
        |ui| async move {
            let last = CASES.last().expect("empty dashed border fixture");
            ui.wait_for_id(&last.name).visible().await?;
            ui.wait_until_idle(Duration::from_secs(3)).await?;
            ui.move_mouse((890., 940.)).await?;
            let image = ui.screenshot_full().await?;
            assert_eq!((image.width(), image.height()), (900, 950));
            let snapshot = ui.semantics_snapshot().await?;
            let mut boxes = Vec::with_capacity(CASES.len());
            for case in CASES.iter() {
                let node = snapshot
                    .unique_node_by_automation_id(&case.name)
                    .ok_or_else(|| anyhow::anyhow!("Missing native border {}", case.name))?;
                let b = node.bounds;
                boxes.push(serde_json::json!({
                    "name": case.name, "x": b.x, "y": b.y, "width": b.width, "height": b.height
                }));
            }
            if let Some(dir) = std::env::var_os("BORDER_ARTIFACTS") {
                std::fs::create_dir_all(&dir)?;
                let output = PathBuf::from(dir).join("native-dashed-borders.png");
                image.save(&output)?;
                let capture = Capture {
                    capture_completed: true,
                    boxes,
                    cases: &CASES,
                };
                std::fs::write(
                    output.with_extension("json"),
                    serde_json::to_vec_pretty(&capture)?,
                )?;
            }
            Ok(())
        },
    );
    let window = window.spawn_automation_test(1, scenario);
    AppRunner::new(BorderTest { window }).run(())
}
