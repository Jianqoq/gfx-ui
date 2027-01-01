# gfx_ui

[English](README.md) · 简体中文

面向 Windows 和 macOS 的原生 Rust UI 工具包，用于开发 GPU 渲染的桌面应用。

- **用 Rust 构建自定义界面。** 使用 Flexbox 或 Grid 布局，绑定响应式状态，并组合文本、SVG、图像和输入等基础组件。
- **使用 GPU 渲染。** Tileink 的保留式场景渲染支持 Windows 上的 DX12 和 Vulkan，以及受支持的 Apple Silicon GPU 上的 Metal。
- **调试真实窗口。** 使用内置 Devtools 检查组件树，通过原生自动化 API 模拟输入、检查辅助功能和截图。

## 快速开始

使用 Rust 1.101 或更高版本，并启用一个渲染后端。下面的示例使用 Windows 上的 DX12。如果 Tileink 找不到 DXC，请将 `TILEINK_NATIVE_DXC_PATH` 设为 `dxc.exe` 的路径。

`gfx_ui` 0.1.0 发布到 crates.io 后，将以下依赖加入 `Cargo.toml`。

```toml
[dependencies]
anyhow = "1"
gfx_ui = { version = "0.1.0", features = ["dx12"] }
```

将以下代码放入 `src/main.rs`，然后运行 `cargo run --release`。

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

在 crates.io 版本发布前，如果你有 SDK 及其 Git 依赖的访问权限，可以使用固定的 Git 提交。

```sh
cargo add anyhow
cargo add gfx_ui --git https://github.com/Jianqoq/gfx-ui.git --rev 0447cb334d92f391db445be69d7fa9a369fcc287 --features dx12
```

## 相关项目

- [gfx_ui_shadcn](https://github.com/Jianqoq/gfx_ui_shadcn) 提供可直接使用的原生组件和源码安装工具。
- [gfx_motion](https://github.com/Jianqoq/gfx_motion) 通过 [`gfx_ui::motion`](docs/development/motion.md) 提供弹簧、时间线和手势驱动的动画。
- [UI 开发指南](UI_DEV.md) 介绍布局、渲染、文本、输入和自动化。

## 许可证

原创代码可按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 使用。分发时请查阅[第三方声明](THIRD_PARTY_NOTICES.txt)和[分发指南](third_party_licenses/README.md)。
