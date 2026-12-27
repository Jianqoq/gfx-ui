use std::{rc::Rc, time::Duration};

mod icons;
mod interaction;
mod theme;

use gfx_ui::{
    Brush, Color, MotionPolicy,
    build::{BuildContext, ElementSetup, Widget},
    elements::{Icon, IconDrawList, Rect, Svg, Text},
    interaction::component_event::Activated,
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, justify_center, pct, px},
    rendering::backend::kurbo::Rect as KurboRect,
    scene::event_ctx::EventCtx,
    semantics::SemanticRole,
    text::TextAlign,
    var::{CheckedDerived, Derived, DerivedCell, StateCell},
};

pub use icons::{WindowTitleBarIcon, window_title_bar_icon_draws};
use interaction::install_control_transition;
use theme::{bind_hover_background, bind_icon_draws, bind_palette_brush};

/// Compact vector mark used by the title-bar example.
pub const GFX_UI_APP_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m12 2 9 5-9 5-9-5 9-5Z" fill="#70d5ff"/><path d="m3 11 9 5 9-5v5l-9 5-9-5v-5Z" fill="#4b76ff"/><path d="m12 12 9-5v4l-9 5v-4Z" fill="#9ce8ff" opacity=".8"/></svg>"##;

/// Standard logical height for compact desktop window chrome.
pub const DEFAULT_WINDOW_TITLE_BAR_HEIGHT: f32 = 32.0;

const DEFAULT_HOVER_DURATION: Duration = Duration::from_millis(140);

#[component(
    hierarchy: bar {
        drag_region { app_icon, title }
        minimize_button { minimize_icon }
        maximize_button { maximize_icon }
        close_button { close_icon }
    },
    initialize: initialize_checked,
)]
pub struct WindowTitleBar {
    #[child]
    bar: Rect,
    #[child]
    drag_region: Rect,
    #[child]
    app_icon: Svg,
    #[child]
    title: Text,
    #[child]
    minimize_button: Rect,
    #[child]
    minimize_icon: Icon,
    #[child]
    maximize_button: Rect,
    #[child]
    maximize_icon: Icon,
    #[child]
    close_button: Rect,
    #[child]
    close_icon: Icon,

    #[default(StateCell::new(0.0))]
    minimize_hover: StateCell<f32>,
    #[default(StateCell::new(0.0))]
    maximize_hover: StateCell<f32>,
    #[default(StateCell::new(0.0))]
    close_hover: StateCell<f32>,
    #[default(CheckedDerived::new(Brush::Solid(Color::TRANSPARENT), build_ctx.error_reporter()))]
    minimize_background: CheckedDerived<Brush>,
    #[default(CheckedDerived::new(Brush::Solid(Color::TRANSPARENT), build_ctx.error_reporter()))]
    maximize_background: CheckedDerived<Brush>,
    #[default(CheckedDerived::new(Brush::Solid(Color::TRANSPARENT), build_ctx.error_reporter()))]
    close_background: CheckedDerived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    bar_background: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::WHITE)))]
    title_brush: Derived<Brush>,
    #[default(CheckedDerived::new(IconDrawList::default(), build_ctx.error_reporter()))]
    minimize_icon_draws: CheckedDerived<IconDrawList>,
    #[default(CheckedDerived::new(IconDrawList::default(), build_ctx.error_reporter()))]
    maximize_icon_draws: CheckedDerived<IconDrawList>,
    #[default(CheckedDerived::new(IconDrawList::default(), build_ctx.error_reporter()))]
    close_icon_draws: CheckedDerived<IconDrawList>,
    #[default(DerivedCell::new(WindowTitleBarPalette::default()))]
    palette: DerivedCell<WindowTitleBarPalette>,
    #[default(DerivedCell::new(false))]
    #[cfg(target_os = "macos")]
    native_dark: DerivedCell<bool>,
    #[default(Default::default())]
    #[cfg(target_os = "macos")]
    native_appearance_binding: Rc<std::cell::RefCell<gfx_ui::var::WatchHandle>>,
}

#[derive(Clone, Copy, Debug)]
pub struct WindowTitleBarStyle {
    pub height: f32,
    pub control_width: f32,
    pub app_icon_size: f32,
    pub show_app_icon: bool,
    pub title_font_size: f32,
}

impl Default for WindowTitleBarStyle {
    fn default() -> Self {
        Self {
            height: DEFAULT_WINDOW_TITLE_BAR_HEIGHT,
            control_width: 46.0,
            app_icon_size: 16.0,
            show_app_icon: true,
            title_font_size: 13.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowTitleBarPalette {
    pub background: Color,
    pub title: Color,
    pub control: Color,
    pub control_hover: Color,
    pub control_icon: Color,
    pub close: Color,
    pub close_hover: Color,
    pub close_icon: Color,
    pub close_icon_hover: Color,
}

impl Default for WindowTitleBarPalette {
    fn default() -> Self {
        Self {
            background: Color::rgb(27, 31, 42),
            title: Color::rgb(232, 235, 242),
            control: Color::rgb(27, 31, 42),
            control_hover: Color::rgb(49, 55, 70),
            control_icon: Color::WHITE,
            close: Color::rgb(111, 35, 49),
            close_hover: Color::rgb(196, 43, 65),
            close_icon: Color::WHITE,
            close_icon_hover: Color::WHITE,
        }
    }
}

pub struct WindowTitleBarModel<'a> {
    pub title: &'a str,
    pub app_icon: &'a str,
}

pub type WindowTitleBarCloseHandler = Rc<dyn Fn(&mut EventCtx<Activated>) -> anyhow::Result<()>>;

pub struct WindowTitleBarEvents {
    /// Callback for the framework-drawn close control. On macOS, AppKit's red
    /// button uses the application's `AppRunner::on_close_requested` policy.
    pub on_close: WindowTitleBarCloseHandler,
    pub visual_transition: Option<MotionPolicy>,
}

impl WindowTitleBarEvents {
    pub fn new(
        on_close: impl Fn(&mut EventCtx<Activated>) -> anyhow::Result<()> + 'static,
    ) -> Self {
        Self {
            on_close: Rc::new(on_close),
            visual_transition: Some(MotionPolicy::Animated(DEFAULT_HOVER_DURATION)),
        }
    }
}

impl WindowTitleBar {
    fn initialize_checked(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let minimize_background = self.minimize_background.clone();
        let maximize_background = self.maximize_background.clone();
        let close_background = self.close_background.clone();
        let minimize_icon_draws = self.minimize_icon_draws.clone();
        let maximize_icon_draws = self.maximize_icon_draws.clone();
        let close_icon_draws = self.close_icon_draws.clone();
        // Reactive computation ownership ends with the node, even if the widget box is retained.
        ctx.on_unmount(self.id(), move |_| {
            minimize_background.clear_bindings();
            maximize_background.clear_bindings();
            close_background.clear_bindings();
            minimize_icon_draws.clear_bindings();
            maximize_icon_draws.clear_bindings();
            close_icon_draws.clear_bindings();
            Ok(())
        })?;
        Ok(())
    }
}

impl ElementSetup for WindowTitleBar {
    type StyleArgs<'a> = WindowTitleBarStyle;
    type ThemeArgs<'a> = WindowTitleBarPalette;
    type ModelArgs<'a> = WindowTitleBarModel<'a>;
    type EventArgs<'a> = WindowTitleBarEvents;

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.bar
            .width(pct(100.0))
            .height(px(style.height))
            .flex_shrink(0.0)
            .flex_direction(flex_row())
            .align_items(align_center());
        self.drag_region
            .height(pct(100.0))
            .flex_grow(1.0)
            .flex_direction(flex_row())
            .align_items(align_center())
            .gap(px(10.0))
            // AppKit draws/hit-tests native traffic lights above the full-size content.
            .pad_left(px(if cfg!(target_os = "macos") {
                80.0
            } else {
                14.0
            }));
        self.app_icon
            .width(px(style.app_icon_size))
            .height(px(style.app_icon_size))
            .flex_shrink(0.0)
            .visible(style.show_app_icon);
        self.title
            .font_size(style.title_font_size)
            .align(TextAlign::Left);
        style_control_button(&mut self.minimize_button, style.control_width);
        style_control_button(&mut self.maximize_button, style.control_width);
        style_control_button(&mut self.close_button, style.control_width);
        #[cfg(target_os = "macos")]
        for control in [
            &mut self.minimize_button,
            &mut self.maximize_button,
            &mut self.close_button,
        ] {
            control.visible(false);
        }
        self.minimize_button
            .semantic_role(SemanticRole::Button)
            .accessible_name("Minimize");
        self.maximize_button
            .semantic_role(SemanticRole::Button)
            .accessible_name("Maximize or restore");
        self.close_button
            .semantic_role(SemanticRole::Button)
            .accessible_name("Close");
        self.minimize_icon.width(px(16.0)).height(px(16.0));
        self.maximize_icon.width(px(12.0)).height(px(12.0));
        self.close_icon.width(px(14.0)).height(px(14.0));
        for icon in [
            &mut self.minimize_icon,
            &mut self.maximize_icon,
            &mut self.close_icon,
        ] {
            icon.view_box(KurboRect::new(0.0, 0.0, 24.0, 24.0));
        }
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.app_icon.pixel_snap(true).data(model.app_icon)?;
        self.title.text(model.title.to_string());
        Ok(())
    }

    fn setup_theme(
        self: &mut Box<Self>,
        palette: Self::ThemeArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.palette.clear_bindings();
        self.palette.set(palette);
        bind_palette_brush(&self.bar_background, &self.palette, |palette| {
            palette.background
        });
        bind_palette_brush(&self.title_brush, &self.palette, |palette| palette.title);
        self.bar.color(&self.bar_background);
        self.title.color(&self.title_brush);
        bind_hover_background(
            &self.minimize_background,
            &self.minimize_hover,
            &self.palette,
            |palette| (palette.control, palette.control_hover),
        );
        bind_hover_background(
            &self.maximize_background,
            &self.maximize_hover,
            &self.palette,
            |palette| (palette.control, palette.control_hover),
        );
        bind_hover_background(
            &self.close_background,
            &self.close_hover,
            &self.palette,
            |palette| (palette.close, palette.close_hover),
        );
        bind_icon_draws(
            &self.minimize_icon_draws,
            &self.palette,
            &self.minimize_hover,
            WindowTitleBarIcon::Minimize,
            false,
        );
        bind_icon_draws(
            &self.maximize_icon_draws,
            &self.palette,
            &self.maximize_hover,
            WindowTitleBarIcon::Maximize,
            false,
        );
        bind_icon_draws(
            &self.close_icon_draws,
            &self.palette,
            &self.close_hover,
            WindowTitleBarIcon::Close,
            true,
        );
        self.minimize_button
            .color(self.minimize_background.as_state());
        self.maximize_button
            .color(self.maximize_background.as_state());
        self.close_button.color(self.close_background.as_state());
        self.minimize_icon
            .draws(self.minimize_icon_draws.as_state());
        self.maximize_icon
            .draws(self.maximize_icon_draws.as_state());
        self.close_icon.draws(self.close_icon_draws.as_state());
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.drag_region.on_native_window_drag();
        #[cfg(target_os = "macos")]
        {
            self.native_dark
                .bind_cell(self.palette.as_state(), |palette| {
                    theme::native_dark_appearance(palette.background)
                });
            let dark = self.native_dark.clone();
            let binding = self.native_appearance_binding.clone();
            // Mount hooks are consumed once. The widget owns the source and watcher
            // so later palette changes still update native controls after mounting.
            self.bar.on_mounted(ctx, move |ctx| {
                *binding.borrow_mut() = ctx.bind_native_window_dark_appearance(&dark);
                Ok(())
            });
        }

        if cfg!(target_os = "macos") {
            // Native AppKit controls own their input, hover and close-request policy.
            return Ok(());
        }
        let WindowTitleBarEvents {
            on_close,
            visual_transition,
        } = events;
        // Native dragging stays pointer-only, while actual window controls use semantic
        // activation so they remain reachable with Tab, Enter, and Space.
        self.minimize_button.on_activated(ctx, |event_ctx| {
            event_ctx.set_minimized(true)?;
            Ok(())
        });
        self.maximize_button.on_activated(ctx, |event_ctx| {
            event_ctx.toggle_maximized()?;
            Ok(())
        });
        self.close_button
            .on_activated(ctx, move |event_ctx| on_close(event_ctx));

        install_control_transition(
            ctx,
            &mut self.minimize_button,
            &self.minimize_hover,
            visual_transition,
        );
        install_control_transition(
            ctx,
            &mut self.maximize_button,
            &self.maximize_hover,
            visual_transition,
        );
        install_control_transition(
            ctx,
            &mut self.close_button,
            &self.close_hover,
            visual_transition,
        );
        Ok(())
    }
}

fn style_control_button(button: &mut Rect, width: f32) {
    button
        .width(px(width))
        .height(pct(100.0))
        .flex_shrink(0.0)
        .flex_direction(flex_row())
        .align_items(align_center())
        .justify_content(justify_center());
}

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_window_controls_have_visible_hover_states() {
        let palette = WindowTitleBarPalette::default();
        assert_ne!(palette.control, palette.control_hover);
        assert_ne!(palette.close, palette.close_hover);
    }

    #[test]
    fn title_bar_uses_the_declared_default_visual_transition() {
        assert_eq!(
            WindowTitleBarEvents::new(|_| Ok(())).visual_transition,
            Some(MotionPolicy::Animated(DEFAULT_HOVER_DURATION))
        );
    }

    #[test]
    fn default_geometry_matches_compact_desktop_title_bar_metrics() {
        let style = WindowTitleBarStyle::default();
        assert_eq!(style.height, 32.0);
        assert_eq!(style.control_width, 46.0);
        assert_eq!(style.app_icon_size, 16.0);
        assert!(style.show_app_icon);
        assert_eq!(style.title_font_size, 13.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn appkit_controls_replace_framework_window_buttons() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut bar = WindowTitleBar::build(ctx).unwrap();
            bar.setup_styles(WindowTitleBarStyle::default()).unwrap();
            assert!(!bar.minimize_button.is_visible());
            assert!(!bar.maximize_button.is_visible());
            assert!(!bar.close_button.is_visible());
            assert!(bar.app_icon.is_visible());
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_theme_binding_survives_consumed_mount_hook() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut bar = WindowTitleBar::build(ctx).unwrap();
            bar.setup_events(ctx, WindowTitleBarEvents::new(|_| Ok(())))
                .unwrap();
            let observed = Rc::new(std::cell::Cell::new(false));
            let observed_for_mount = observed.clone();
            let source = bar.native_dark.clone();
            let binding = bar.native_appearance_binding.clone();
            // Model the one-shot mount hook installing the platform watcher and
            // then being consumed. The widget, not that closure, owns its lifetime.
            let mount = move || {
                *binding.borrow_mut() = source.watch(move |dark| observed_for_mount.set(dark));
            };
            mount();
            bar.palette.set(WindowTitleBarPalette {
                background: Color::WHITE,
                ..bar.palette.get_val()
            });
            assert!(!observed.get());
            bar.palette.set(WindowTitleBarPalette {
                background: Color::BLACK,
                ..bar.palette.get_val()
            });
            assert!(observed.get());
        });
    }

    #[test]
    fn title_only_style_removes_the_app_icon_from_layout() {
        gfx_ui::testing::with_build_context(|ctx| {
            let mut title_bar = WindowTitleBar::build(ctx).unwrap();
            title_bar
                .setup_styles(WindowTitleBarStyle {
                    show_app_icon: false,
                    ..WindowTitleBarStyle::default()
                })
                .unwrap();

            assert!(!title_bar.app_icon.is_visible());
        });
    }
}
