# gfx_ui

English · [简体中文](README.zh-CN.md)

A native Rust toolkit for building GPU-rendered desktop apps on Windows and macOS.

- **Build custom UI in Rust.** Compose widgets with Flexbox or Grid, bind reactive state, and use common primitives for text, SVG, images, and input.
- **Render on the GPU.** Tileink renders retained scenes with DX12 or Vulkan on Windows and Metal on supported Apple Silicon GPUs.
- **Debug real windows.** Inspect the widget tree with built-in Devtools and drive input, accessibility, and screenshots through the native automation API.

## Quick start

Use Rust 1.101 or newer and choose one backend feature. This example uses DX12 on Windows. Set `TILEINK_NATIVE_DXC_PATH` to your `dxc.exe` if Tileink cannot find DXC.

Add these dependencies to `Cargo.toml` once `gfx_ui` 0.1.0 is available on crates.io.

```toml
[dependencies]
anyhow = "1"
gfx_ui = { version = "0.1.0", features = ["dx12"] }
```

Put this in `src/main.rs` and run `cargo run --release`.

```rust
use gfx_ui::{
    Color,
    app::{AppRunner, Window, WindowConfig, WindowFlags},
    build::{BuildContext, WidgetInit},
    elements::Text,
    macros::{app, component},
    text::Family,
};

#[component(hierarchy: label)]
struct Greeting {
    #[child]
    label: Text,
}

impl WidgetInit for Greeting {
    type Args<'a> = ();

    fn init(self: &mut Box<Self>, _: &mut BuildContext, _: ()) -> anyhow::Result<()> {
        self.label
            .text("Hello, gfx_ui!".to_owned())
            .font_size(24.0)
            .color(Color::BLACK);
        Ok(())
    }
}

#[app(hierarchy: window, args: ())]
struct HelloApp {
    window: Window<Greeting>,
}

fn main() -> anyhow::Result<()> {
    let window = Window::new(WindowConfig {
        title: "Hello, gfx_ui".into(),
        logical_size: Some((480, 240)),
        default_font: Some(Family::SansSerif),
        base_color: Color::WHITE,
        flags: WindowFlags::default() | WindowFlags::OPEN_ON_START,
        ..Default::default()
    });
    AppRunner::new(HelloApp { window }).run(())
}
```

Before the crates.io release, use the pinned Git revision in a project with access to the SDK and its Git dependencies.

```sh
cargo add anyhow
cargo add gfx_ui --git https://github.com/Jianqoq/gfx-ui.git --rev 0447cb334d92f391db445be69d7fa9a369fcc287 --features dx12
```

## Related projects

- [gfx_ui_shadcn](https://github.com/Jianqoq/gfx_ui_shadcn) provides ready-to-use native components and a source installer.
- [gfx_motion](https://github.com/Jianqoq/gfx_motion) powers springs, timelines, and gesture-driven animation through [`gfx_ui::motion`](docs/development/motion.md).
- [UI development guide](UI_DEV.md) covers layout, rendering, text, input, and automation.

## License

Original code is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). See the [third-party notices](THIRD_PARTY_NOTICES.txt) and [distribution guide](third_party_licenses/README.md).
