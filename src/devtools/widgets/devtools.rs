mod enum_property_row;
mod properties;
mod property_row;
mod shell;
mod style_property_list;
mod theme;
mod tree;
mod tree_row;

use gfx_ui::{
    app::{Window, WindowConfig, WindowFlags},
    devtools::{DevtoolsSession, DevtoolsWindow},
};

use self::{
    shell::DevtoolsPanel,
    theme::{SHELL, UI_FONT},
};

fn window_config(logical_size: Option<(u32, u32)>) -> WindowConfig {
    let flags = WindowFlags::default()
        | WindowFlags::ALWAYS_ON_TOP
        | WindowFlags::HIDE_TITLE_BAR
        | WindowFlags::RESIZABLE;
    // Logical and physical initial extents are mutually exclusive in WindowConfig.
    let (width, height) = if logical_size.is_some() {
        (0, 0)
    } else {
        (1000, 700)
    };
    WindowConfig {
        title: "gfx_ui Devtools".to_owned(),
        logical_size,
        width,
        height,
        flags,
        base_color: SHELL,
        default_font: Some(UI_FONT),
        ..Default::default()
    }
}

pub(in crate::devtools) fn create_window(
    session: DevtoolsSession,
    logical_size: Option<(u32, u32)>,
) -> anyhow::Result<DevtoolsWindow> {
    let window = Window::<DevtoolsPanel>::new(window_config(logical_size));
    Ok(DevtoolsWindow::new(window, session))
}

#[cfg(test)]
mod tests {
    use super::theme::CODE_FONT;
    use super::*;
    use gfx_ui::{
        build::{Widget, WidgetInit},
        testing::with_build_context,
    };

    #[test]
    fn panel_uses_two_independent_scroll_areas() {
        with_build_context(|ctx| {
            let mut panel = DevtoolsPanel::build(ctx).unwrap();
            panel.init(ctx, DevtoolsSession::new()).unwrap();
            assert_ne!(panel.elements.vertical.id(), panel.properties.vertical.id());
        });
    }

    #[test]
    fn runner_owns_devtools_startup_visibility() {
        assert!(!window_config(None).flags.open_on_start());
    }

    #[test]
    fn panel_scrollbars_expand_from_a_compact_persistent_rail() {
        let style = shell::devtools_scroll_area_style();
        assert_eq!(style.scroll_bar.resting_thickness, 3.0);
        assert_eq!(style.scroll_bar.hover_thickness, 8.0);
        assert_eq!(style.scroll_bar.hit_thickness, 12.0);
        assert_eq!(
            style.scroll_bar.thickness_transition,
            gfx_ui::MotionPolicy::Animated(std::time::Duration::from_millis(120))
        );
        assert_eq!(
            style.scroll_bar.visibility,
            crate::devtools::widgets::scroll_bar::ScrollBarVisibility::Always
        );
    }

    #[test]
    fn overflowing_properties_keep_the_selection_header_and_tabs_at_their_designed_height() {
        with_build_context(|ctx| {
            let mut panel = DevtoolsPanel::build(ctx).unwrap();
            panel.init(ctx, DevtoolsSession::new()).unwrap();
            panel.before_compute_layout(ctx, true).unwrap();
            ctx.compute_layout(panel.id(), (1000.0, 700.0)).unwrap();
            let (selected_header, tabs) = panel.properties.content.fixed_header_ids();

            assert_eq!(ctx.tree.layout(selected_header).unwrap().size.height, 64.0);
            assert_eq!(ctx.tree.layout(tabs).unwrap().size.height, 36.0);
        });
    }

    #[test]
    fn renderer_builds_its_inspector_without_the_component_library() {
        assert!(create_window(DevtoolsSession::new(), None).is_ok());
    }

    #[test]
    fn custom_extent_is_logical_and_preserves_window_behavior() {
        for size in [(800, 600), (1600, 1000)] {
            let config = window_config(Some(size));
            assert_eq!(config.logical_size, Some(size));
            assert_eq!(
                (config.width, config.height),
                (0, 0),
                "logical sizing must not also set physical dimensions"
            );
            assert!(config.flags.resizable());
            assert!(!config.flags.open_on_start());
        }
        assert_eq!(window_config(None).logical_size, None);
    }

    #[test]
    fn host_matches_the_approved_default_extent() {
        let config = window_config(None);
        assert_eq!((config.width, config.height), (1000, 700));
        assert!(config.flags.always_on_top());
        assert!(config.flags.hide_title_bar());
        assert!(config.flags.resizable());
        assert_eq!(config.default_font, Some(UI_FONT));
    }

    #[test]
    fn inspector_resolves_generic_families_without_bundled_fonts() {
        use crate::text_sys::font_defaults::{configure_default_families, validate_default_font};
        use gfx_ui::text::Family;

        assert_eq!(window_config(None).default_font, Some(Family::SansSerif));
        assert_eq!(CODE_FONT, Family::Monospace);
        let mut fonts = cosmic_text::FontSystem::new();
        configure_default_families(&mut fonts);
        validate_default_font(&fonts, UI_FONT).unwrap();
        validate_default_font(&fonts, CODE_FONT).unwrap();
    }
}
