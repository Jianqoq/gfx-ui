use super::{
    properties::DevtoolsPropertiesContent,
    theme::{
        BORDER, CLOSE_HOVER, CONTROL_BORDER, CONTROL_HOVER, PROPERTY_SURFACE, SECTION_SURFACE,
        SHELL, TEXT, TREE_SURFACE, WINDOW_CONTROL_ICON, style_section_label,
    },
    tree::{DevtoolsElementsContent, DevtoolsElementsModel},
};
use crate::devtools::widgets::{
    scroll_area::{ScrollArea, ScrollAreaStyle},
    scroll_bar::{ScrollBarStyle, ScrollBarVisibility},
    window_title_bar::{
        GFX_UI_APP_ICON, WindowTitleBar, WindowTitleBarEvents, WindowTitleBarModel,
        WindowTitleBarPalette, WindowTitleBarStyle,
    },
};
use gfx_ui::{
    Color, MotionPolicy,
    build::{BuildContext, ElementSetup, WidgetInit},
    devtools::DevtoolsSession,
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, align_stretch, flex_column, pct, px},
    props::BorderWidths,
};
use std::time::Duration;

pub(super) fn devtools_scroll_area_style() -> ScrollAreaStyle {
    ScrollAreaStyle {
        scroll_bar: ScrollBarStyle {
            resting_thickness: 3.0,
            hover_thickness: 8.0,
            hit_thickness: 12.0,
            thickness_transition: MotionPolicy::Animated(Duration::from_millis(120)),
            min_thumb: 20.0,
            border_radius: 4.0,
            visibility: ScrollBarVisibility::Always,
        },
        ..ScrollAreaStyle::default()
    }
}

#[component(
    hierarchy: root {
        title_bar
        elements_header { elements_label }
        elements
        divider
        properties
    }
)]
pub(super) struct DevtoolsPanel {
    #[child]
    root: Rect,
    #[child]
    title_bar: WindowTitleBar,
    #[child]
    elements_header: Rect,
    #[child]
    elements_label: Text,
    #[child]
    pub(super) elements: ScrollArea<DevtoolsElementsContent>,
    #[child]
    divider: Rect,
    #[child]
    pub(super) properties: ScrollArea<DevtoolsPropertiesContent>,
}

impl ElementSetup for DevtoolsPanel {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = &'a DevtoolsSession;
    type EventArgs<'a> = &'a DevtoolsSession;

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root
            .width(pct(100.0))
            .height(pct(100.0))
            .min_width(px(0.0))
            .min_height(px(0.0))
            .flex_direction(flex_column())
            .align_items(align_stretch());

        self.title_bar.setup_styles(WindowTitleBarStyle {
            show_app_icon: false,
            title_font_size: 14.0,
            ..WindowTitleBarStyle::default()
        })?;
        self.elements_header
            .width(pct(100.0))
            .height(px(36.0))
            .flex_shrink(0.0)
            .align_items(align_center())
            .pad_left(px(14.0))
            .border_widths(BorderWidths::bottom(1.0));
        style_section_label(&mut self.elements_label);
        self.elements
            .width(pct(100.0))
            .height(px(282.0))
            .min_height(px(76.0))
            .flex_shrink(0.0);
        self.elements.setup_styles(devtools_scroll_area_style())?;
        self.elements.content.setup_styles(())?;

        self.divider
            .width(pct(100.0))
            .height(px(1.0))
            .flex_shrink(0.0);
        self.properties
            .width(pct(100.0))
            .min_height(px(120.0))
            .flex_grow(1.0);
        self.properties.setup_styles(devtools_scroll_area_style())?;
        self.properties.content.setup_styles(())?;
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, session: &DevtoolsSession) -> gfx_ui::errors::Result<()> {
        self.title_bar.setup_model(WindowTitleBarModel {
            title: "Devtool",
            app_icon: GFX_UI_APP_ICON,
        })?;
        self.elements_label.text("Elements".to_owned());
        self.elements.content.setup_model(DevtoolsElementsModel {
            session,
            scroll: self.elements.controller(),
        })?;
        self.properties.content.setup_model(session)?;
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root.color(SHELL);
        self.title_bar.setup_theme(WindowTitleBarPalette {
            background: SHELL,
            title: TEXT,
            control: SHELL,
            control_hover: CONTROL_HOVER,
            control_icon: WINDOW_CONTROL_ICON,
            close: SHELL,
            close_hover: CLOSE_HOVER,
            close_icon: WINDOW_CONTROL_ICON,
            close_icon_hover: Color::WHITE,
        })?;
        self.elements_header
            .border_color(BORDER)
            .color(SECTION_SURFACE);
        self.elements_label.color(super::theme::TEXT_MUTED);
        self.elements.viewport.color(TREE_SURFACE);
        self.elements.scroll_bar_color(CONTROL_BORDER);
        self.elements.content.setup_theme(())?;
        self.divider.color(BORDER);
        self.properties.viewport.color(PROPERTY_SURFACE);
        self.properties.scroll_bar_color(CONTROL_BORDER);
        self.properties.content.setup_theme(())?;
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        session: &DevtoolsSession,
    ) -> gfx_ui::errors::Result<()> {
        let close_session = session.clone();
        self.title_bar.setup_events(
            ctx,
            WindowTitleBarEvents::new(move |_| {
                close_session.request_close();
                Ok(())
            }),
        )?;
        self.elements.setup_events(ctx, ())?;
        self.elements.content.setup_events(ctx, ())?;
        self.properties.setup_events(ctx, ())?;
        self.properties.content.setup_events(ctx, session)?;
        Ok(())
    }
}

impl WidgetInit for DevtoolsPanel {
    type Args<'a> = DevtoolsSession;

    fn init(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        session: Self::Args<'_>,
    ) -> anyhow::Result<()> {
        self.setup(ctx, (), (), &session, &session)?;
        Ok(())
    }
}
