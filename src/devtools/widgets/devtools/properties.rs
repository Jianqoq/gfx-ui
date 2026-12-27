use super::{
    enum_property_row::{DevtoolsEnumPropertyRow, DevtoolsEnumPropertyRowArgs},
    property_row::{DevtoolsNumericProperty, DevtoolsPropertyRow, DevtoolsPropertyRowArgs},
    style_property_list::DevtoolsStylePropertyList,
    theme::{
        ACCENT, BORDER, CODE_FONT, PROPERTY_SURFACE, SECTION_SURFACE, TEXT, TEXT_DIM, TEXT_MUTED,
        UI_FONT,
    },
};
use gfx_ui::{
    build::{BuildContext, ElementSetup, Widget},
    devtools::{
        DEVTOOLS_LAYOUT_EDITOR_PROPERTIES, DEVTOOLS_LAYOUT_ENUM_PROPERTIES,
        DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT, DevtoolsLayoutEnumProperty, DevtoolsLayoutProperty,
        DevtoolsSelection, DevtoolsSession,
    },
    elements::{Rect, Text},
    input::{CursorIcon, MouseButton},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_column, flex_row, pct, px},
    props::BorderWidths,
    text::{TextAlign, TextWeight},
    var::{Derived, DerivedCell, StateCell},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DevtoolsTab {
    #[default]
    Layout,
    Style,
    Computed,
    Events,
}

#[component(
    hierarchy: root {
        selected_header { selected_title selected_path }
        tabs { layout_tab style_tab computed_tab events_tab }
        layout_content {
            property_list {
                display
                box_sizing
                direction
                overflow_x
                overflow_y
                position_mode
                align_items
                align_self
                justify_items
                justify_self
                align_content
                justify_content
                text_align
                flex_direction
                flex_wrap
                grid_auto_flow
                float_mode
                clear
                width
                height
                min_width
                min_height
                max_width
                max_height
                margin_left
                margin_right
                margin_top
                margin_bottom
                padding_left
                padding_right
                padding_top
                padding_bottom
                border_left
                border_right
                border_top
                border_bottom
                inset_left
                inset_right
                inset_top
                inset_bottom
                column_gap
                row_gap
                grid_template_columns
                grid_template_rows
                grid_auto_columns
                grid_auto_rows
                grid_column_start
                grid_column_end
                grid_row_start
                grid_row_end
                flex_basis
                flex_grow
                flex_shrink
                aspect_ratio
                scrollbar_width
            }
            style_property_list
            note_bar { note }
        }
    }
)]
pub(super) struct DevtoolsPropertiesContent {
    #[child]
    root: Rect,
    #[child]
    selected_header: Rect,
    #[child]
    selected_title: Text,
    #[child]
    selected_path: Text,
    #[child]
    tabs: Rect,
    #[child]
    layout_tab: Text,
    #[child]
    style_tab: Text,
    #[child]
    computed_tab: Text,
    #[child]
    events_tab: Text,
    #[child]
    layout_content: Rect,
    #[child]
    property_list: Rect,
    #[child]
    display: DevtoolsEnumPropertyRow,
    #[child]
    box_sizing: DevtoolsEnumPropertyRow,
    #[child]
    direction: DevtoolsEnumPropertyRow,
    #[child]
    overflow_x: DevtoolsEnumPropertyRow,
    #[child]
    overflow_y: DevtoolsEnumPropertyRow,
    #[child]
    position_mode: DevtoolsEnumPropertyRow,
    #[child]
    align_items: DevtoolsEnumPropertyRow,
    #[child]
    align_self: DevtoolsEnumPropertyRow,
    #[child]
    justify_items: DevtoolsEnumPropertyRow,
    #[child]
    justify_self: DevtoolsEnumPropertyRow,
    #[child]
    align_content: DevtoolsEnumPropertyRow,
    #[child]
    justify_content: DevtoolsEnumPropertyRow,
    #[child]
    text_align: DevtoolsEnumPropertyRow,
    #[child]
    flex_direction: DevtoolsEnumPropertyRow,
    #[child]
    flex_wrap: DevtoolsEnumPropertyRow,
    #[child]
    grid_auto_flow: DevtoolsEnumPropertyRow,
    #[child]
    float_mode: DevtoolsEnumPropertyRow,
    #[child]
    clear: DevtoolsEnumPropertyRow,
    #[child]
    width: DevtoolsPropertyRow,
    #[child]
    height: DevtoolsPropertyRow,
    #[child]
    min_width: DevtoolsPropertyRow,
    #[child]
    min_height: DevtoolsPropertyRow,
    #[child]
    max_width: DevtoolsPropertyRow,
    #[child]
    max_height: DevtoolsPropertyRow,
    #[child]
    margin_left: DevtoolsPropertyRow,
    #[child]
    margin_right: DevtoolsPropertyRow,
    #[child]
    margin_top: DevtoolsPropertyRow,
    #[child]
    margin_bottom: DevtoolsPropertyRow,
    #[child]
    padding_left: DevtoolsPropertyRow,
    #[child]
    padding_right: DevtoolsPropertyRow,
    #[child]
    padding_top: DevtoolsPropertyRow,
    #[child]
    padding_bottom: DevtoolsPropertyRow,
    #[child]
    border_left: DevtoolsPropertyRow,
    #[child]
    border_right: DevtoolsPropertyRow,
    #[child]
    border_top: DevtoolsPropertyRow,
    #[child]
    border_bottom: DevtoolsPropertyRow,
    #[child]
    inset_left: DevtoolsPropertyRow,
    #[child]
    inset_right: DevtoolsPropertyRow,
    #[child]
    inset_top: DevtoolsPropertyRow,
    #[child]
    inset_bottom: DevtoolsPropertyRow,
    #[child]
    column_gap: DevtoolsPropertyRow,
    #[child]
    row_gap: DevtoolsPropertyRow,
    #[child]
    grid_template_columns: DevtoolsPropertyRow,
    #[child]
    grid_template_rows: DevtoolsPropertyRow,
    #[child]
    grid_auto_columns: DevtoolsPropertyRow,
    #[child]
    grid_auto_rows: DevtoolsPropertyRow,
    #[child]
    grid_column_start: DevtoolsPropertyRow,
    #[child]
    grid_column_end: DevtoolsPropertyRow,
    #[child]
    grid_row_start: DevtoolsPropertyRow,
    #[child]
    grid_row_end: DevtoolsPropertyRow,
    #[child]
    flex_basis: DevtoolsPropertyRow,
    #[child]
    flex_grow: DevtoolsPropertyRow,
    #[child]
    flex_shrink: DevtoolsPropertyRow,
    #[child]
    aspect_ratio: DevtoolsPropertyRow,
    #[child]
    scrollbar_width: DevtoolsPropertyRow,
    #[child]
    style_property_list: DevtoolsStylePropertyList,
    #[child]
    note_bar: Rect,
    #[child]
    note: Text,

    #[default(StateCell::new(DevtoolsTab::Layout))]
    tab: StateCell<DevtoolsTab>,
    #[default(Derived::new(String::from("No selection")))]
    selected_title_value: Derived<String>,
    #[default(Derived::new(String::new()))]
    selected_path_value: Derived<String>,
    #[default(DerivedCell::new(true))]
    layout_visible: DerivedCell<bool>,
    #[default(DerivedCell::new(false))]
    style_visible: DerivedCell<bool>,
    #[default(DerivedCell::new(false))]
    note_visible: DerivedCell<bool>,
    #[default(DerivedCell::new(ACCENT))]
    layout_color: DerivedCell<gfx_ui::Color>,
    #[default(DerivedCell::new(TEXT_DIM))]
    style_color: DerivedCell<gfx_ui::Color>,
    #[default(DerivedCell::new(TEXT_DIM))]
    computed_color: DerivedCell<gfx_ui::Color>,
    #[default(DerivedCell::new(TEXT_DIM))]
    events_color: DerivedCell<gfx_ui::Color>,
    #[default(Derived::new(String::new()))]
    note_value: Derived<String>,
}

impl ElementSetup for DevtoolsPropertiesContent {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = &'a DevtoolsSession;
    type EventArgs<'a> = &'a DevtoolsSession;

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root
            .width(pct(100.0))
            .min_height(px(500.0))
            .flex_direction(flex_column());
        self.selected_header
            .width(pct(100.0))
            .height(px(64.0))
            .flex_shrink(0.0)
            .flex_direction(flex_column())
            .justify_content(gfx_ui::prelude::justify_center())
            .gap(px(1.0))
            .pad_left(px(14.0))
            .pad_right(px(14.0))
            .border_widths(BorderWidths::bottom(1.0));
        self.selected_title
            .font_size(13.0)
            .line_height(19.0)
            .family(CODE_FONT)
            .weight(TextWeight::MEDIUM)
            .align(TextAlign::Left);
        self.selected_path
            .width(pct(100.0))
            .font_size(11.0)
            .line_height(16.0)
            .family(CODE_FONT)
            .overflow(gfx_ui::text::TextOverflow::Clip)
            .align(TextAlign::Left);
        self.selected_path.wrap(gfx_ui::text::TextWrap::None);
        self.tabs
            .width(pct(100.0))
            .height(px(36.0))
            .flex_shrink(0.0)
            .flex_direction(flex_row())
            .align_items(align_center())
            .gap(px(22.0))
            .pad_left(px(14.0))
            .border_widths(BorderWidths::bottom(1.0));
        for tab in [
            &mut self.layout_tab,
            &mut self.style_tab,
            &mut self.computed_tab,
            &mut self.events_tab,
        ] {
            style_tab(tab);
        }
        self.layout_content
            .width(pct(100.0))
            .flex_direction(flex_column())
            .pad_left(px(14.0))
            .pad_right(px(14.0))
            .pad_top(px(12.0))
            .gap(px(10.0));
        self.property_list
            .width(pct(100.0))
            .flex_direction(flex_column())
            .gap(px(2.0));
        for row in self.enum_property_rows_mut() {
            row.setup_styles(())?;
        }
        for row in self.property_rows_mut() {
            row.setup_styles(())?;
        }
        self.style_property_list.setup_styles(())?;
        self.note_bar
            .width(pct(100.0))
            .min_height(px(40.0))
            .align_items(align_center())
            .pad_left(px(10.0))
            .pad_right(px(10.0))
            .border_radius(gfx_ui::props::BorderRadius::all(5.0))
            .border_widths(BorderWidths::all(1.0));
        self.note
            .width(pct(100.0))
            .pad_top(px(8.0))
            .pad_bottom(px(8.0))
            .font_size(11.0)
            .line_height(17.0)
            .family(UI_FONT)
            .align(TextAlign::Left);
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, session: &DevtoolsSession) -> gfx_ui::errors::Result<()> {
        self.selected_title.text(&self.selected_title_value);
        self.selected_path.text(&self.selected_path_value);
        self.layout_tab.text("Layout".to_owned());
        self.style_tab.text("Style".to_owned());
        self.computed_tab.text("Computed".to_owned());
        self.events_tab.text("Events".to_owned());
        self.note.text(&self.note_value);

        let selected = session.selection_state();
        self.selected_title_value.bind_state(&selected, |selected| {
            selected.as_ref().map_or_else(
                || "No selection".to_owned(),
                |selection| format!("{}  {:?}", selection.widget, selection.element_id),
            )
        });
        self.selected_path_value.bind_state(&selected, |selected| {
            selected
                .as_ref()
                .map_or_else(String::new, |selection| selection.component_path.clone())
        });
        self.layout_visible
            .bind_cell(&self.tab, |tab| tab == DevtoolsTab::Layout);
        self.style_visible
            .bind_cell(&self.tab, |tab| tab == DevtoolsTab::Style);
        self.note_visible.bind_cell(&self.tab, |tab| {
            matches!(tab, DevtoolsTab::Computed | DevtoolsTab::Events)
        });
        let layout_visible = self.layout_visible.clone();
        self.property_list.visible(&layout_visible);
        self.style_property_list.visible(&self.style_visible);
        self.note_bar.visible(&self.note_visible);
        for row in self.enum_property_rows_mut() {
            row.visible(&layout_visible);
        }
        for row in self.property_rows_mut() {
            row.visible(&layout_visible);
        }
        let selected_for_note = selected.clone();
        self.note_value.bind_cell(&self.tab, move |tab| {
            format_note(tab, selected_for_note.get_ref().as_ref())
        });
        let tab_for_note = self.tab.clone();
        self.note_value.bind_state(&selected, move |selection| {
            format_note(tab_for_note.get_val(), selection.as_ref())
        });

        for (row, property) in self
            .enum_property_rows_mut()
            .into_iter()
            .zip(DEVTOOLS_LAYOUT_ENUM_PROPERTIES)
        {
            row.setup_model(enum_property_args(session, property))?;
        }
        for (row, property) in self
            .property_rows_mut()
            .into_iter()
            .zip(DEVTOOLS_LAYOUT_EDITOR_PROPERTIES)
        {
            row.setup_model(property_args(session, property))?;
        }
        self.style_property_list.setup_model(session)?;
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root.color(PROPERTY_SURFACE);
        self.selected_header
            .border_color(BORDER)
            .color(PROPERTY_SURFACE);
        self.selected_title.color(TEXT);
        self.selected_path.color(TEXT_DIM);
        self.tabs.border_color(BORDER).color(SECTION_SURFACE);
        bind_tab_color(&self.layout_color, &self.tab, DevtoolsTab::Layout);
        bind_tab_color(&self.style_color, &self.tab, DevtoolsTab::Style);
        bind_tab_color(&self.computed_color, &self.tab, DevtoolsTab::Computed);
        bind_tab_color(&self.events_color, &self.tab, DevtoolsTab::Events);
        self.layout_tab.color(&self.layout_color);
        self.style_tab.color(&self.style_color);
        self.computed_tab.color(&self.computed_color);
        self.events_tab.color(&self.events_color);
        self.note_bar.border_color(BORDER).color(SECTION_SURFACE);
        self.note.color(TEXT_MUTED);
        for row in self.enum_property_rows_mut() {
            row.setup_theme(())?;
        }
        for row in self.property_rows_mut() {
            row.setup_theme(())?;
        }
        self.style_property_list.setup_theme(())?;
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        session: &DevtoolsSession,
    ) -> gfx_ui::errors::Result<()> {
        self.selected_path
            .additional_word_separators(".")
            .selectable(ctx)?;
        for (row, property) in self
            .enum_property_rows_mut()
            .into_iter()
            .zip(DEVTOOLS_LAYOUT_ENUM_PROPERTIES)
        {
            row.setup_events(ctx, enum_property_args(session, property))?;
        }
        for (row, property) in self
            .property_rows_mut()
            .into_iter()
            .zip(DEVTOOLS_LAYOUT_EDITOR_PROPERTIES)
        {
            row.setup_events(ctx, property_args(session, property))?;
        }
        self.style_property_list.setup_events(ctx, session)?;
        wire_tab(&mut self.layout_tab, ctx, &self.tab, DevtoolsTab::Layout);
        wire_tab(&mut self.style_tab, ctx, &self.tab, DevtoolsTab::Style);
        wire_tab(
            &mut self.computed_tab,
            ctx,
            &self.tab,
            DevtoolsTab::Computed,
        );
        wire_tab(&mut self.events_tab, ctx, &self.tab, DevtoolsTab::Events);
        Ok(())
    }
}

impl DevtoolsPropertiesContent {
    fn enum_property_rows_mut(
        &mut self,
    ) -> [&mut Box<DevtoolsEnumPropertyRow>; DEVTOOLS_LAYOUT_ENUM_PROPERTY_COUNT] {
        [
            &mut self.display,
            &mut self.box_sizing,
            &mut self.direction,
            &mut self.overflow_x,
            &mut self.overflow_y,
            &mut self.position_mode,
            &mut self.align_items,
            &mut self.align_self,
            &mut self.justify_items,
            &mut self.justify_self,
            &mut self.align_content,
            &mut self.justify_content,
            &mut self.text_align,
            &mut self.flex_direction,
            &mut self.flex_wrap,
            &mut self.grid_auto_flow,
            &mut self.float_mode,
            &mut self.clear,
        ]
    }

    fn property_rows_mut(
        &mut self,
    ) -> [&mut Box<DevtoolsPropertyRow>; DEVTOOLS_LAYOUT_EDITOR_PROPERTIES.len()] {
        [
            &mut self.width,
            &mut self.height,
            &mut self.min_width,
            &mut self.min_height,
            &mut self.max_width,
            &mut self.max_height,
            &mut self.margin_left,
            &mut self.margin_right,
            &mut self.margin_top,
            &mut self.margin_bottom,
            &mut self.padding_left,
            &mut self.padding_right,
            &mut self.padding_top,
            &mut self.padding_bottom,
            &mut self.border_left,
            &mut self.border_right,
            &mut self.border_top,
            &mut self.border_bottom,
            &mut self.inset_left,
            &mut self.inset_right,
            &mut self.inset_top,
            &mut self.inset_bottom,
            &mut self.column_gap,
            &mut self.row_gap,
            &mut self.grid_template_columns,
            &mut self.grid_template_rows,
            &mut self.grid_auto_columns,
            &mut self.grid_auto_rows,
            &mut self.grid_column_start,
            &mut self.grid_column_end,
            &mut self.grid_row_start,
            &mut self.grid_row_end,
            &mut self.flex_basis,
            &mut self.flex_grow,
            &mut self.flex_shrink,
            &mut self.aspect_ratio,
            &mut self.scrollbar_width,
        ]
    }

    #[cfg(test)]
    pub(super) fn fixed_header_ids(&self) -> (gfx_ui::ids::ElementId, gfx_ui::ids::ElementId) {
        (self.selected_header.id(), self.tabs.id())
    }
}

fn property_args<'a>(
    session: &'a DevtoolsSession,
    property: DevtoolsLayoutProperty,
) -> DevtoolsPropertyRowArgs<'a> {
    DevtoolsPropertyRowArgs {
        session,
        property: DevtoolsNumericProperty::Layout(property),
    }
}

fn enum_property_args<'a>(
    session: &'a DevtoolsSession,
    property: DevtoolsLayoutEnumProperty,
) -> DevtoolsEnumPropertyRowArgs<'a> {
    DevtoolsEnumPropertyRowArgs { session, property }
}

fn format_note(tab: DevtoolsTab, selection: Option<&DevtoolsSelection>) -> String {
    match tab {
        DevtoolsTab::Layout => String::new(),
        DevtoolsTab::Style => String::new(),
        DevtoolsTab::Computed => selection.map_or_else(
            || "Select an element to inspect computed geometry.".to_owned(),
            |selection| {
                format!(
                    "bounds: x {:.1}, y {:.1}, w {:.1}, h {:.1}\ncomponent: {}",
                    selection.bounds[0],
                    selection.bounds[1],
                    selection.bounds[2],
                    selection.bounds[3],
                    selection.component_path
                )
            },
        ),
        DevtoolsTab::Events => "Pointer and keyboard listener tracing will appear here.".to_owned(),
    }
}

fn style_tab(text: &mut Text) {
    text.font_size(12.0)
        .line_height(18.0)
        .family(UI_FONT)
        .weight(TextWeight::SEMIBOLD)
        .align(TextAlign::Left)
        .cursor_icon(CursorIcon::Pointer);
}

fn bind_tab_color(
    color: &DerivedCell<gfx_ui::Color>,
    tab: &StateCell<DevtoolsTab>,
    own: DevtoolsTab,
) {
    color.bind_cell(
        tab,
        move |current| if current == own { ACCENT } else { TEXT_DIM },
    );
}

fn wire_tab(
    text: &mut Text,
    ctx: &mut BuildContext,
    tab: &StateCell<DevtoolsTab>,
    value: DevtoolsTab,
) {
    let tab = tab.clone();
    text.on_clicked(ctx, MouseButton::Left, move |_| {
        tab.set_if_changed(value);
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::devtools::shell::DevtoolsPanel;
    use gfx_ui::{
        build::{Widget, WidgetInit},
        hit_test::result::BoxHitTestResult,
        ids::ElementId,
        testing::{devtools_selection, settled_semantic_snapshot, with_build_context},
    };

    #[test]
    fn selected_header_exposes_the_complete_widget_trace_path() {
        with_build_context(|ctx| {
            let session = DevtoolsSession::new();
            session.select_element(devtools_selection(
                ElementId::new(7),
                "gfx_components::button::Button",
                &[],
            ));
            let mut content = DevtoolsPropertiesContent::build(ctx).unwrap();
            content.setup_model(&session).unwrap();

            assert_eq!(
                content.selected_path_value.get().as_str(),
                "gfx_components::button::Button"
            );
            assert_eq!(
                ctx.tree.parent(content.selected_path.id()).unwrap(),
                Some(content.selected_header.id())
            );
        });
    }

    #[test]
    fn selected_widget_trace_path_is_selectable_text() {
        with_build_context(|ctx| {
            let session = DevtoolsSession::new();
            let mut content = DevtoolsPropertiesContent::build(ctx).unwrap();

            content.setup_events(ctx, &session).unwrap();

            assert_eq!(
                content.selected_path.get_base().get_cursor(),
                Some(CursorIcon::Text)
            );
        });
    }

    #[test]
    fn layout_properties_are_one_row_per_property() {
        with_build_context(|ctx| {
            let content = DevtoolsPropertiesContent::build(ctx).unwrap();

            for row in [
                content.display.id(),
                content.position_mode.id(),
                content.flex_direction.id(),
                content.width.id(),
                content.height.id(),
                content.min_width.id(),
                content.padding_left.id(),
                content.inset_top.id(),
                content.grid_template_columns.id(),
                content.grid_column_start.id(),
                content.flex_basis.id(),
                content.scrollbar_width.id(),
            ] {
                assert_eq!(
                    ctx.tree.parent(row).unwrap(),
                    Some(content.property_list.id())
                );
            }
        });
    }

    #[test]
    fn primitive_style_schema_has_one_row_per_property() {
        with_build_context(|ctx| {
            let content = DevtoolsPropertiesContent::build(ctx).unwrap();

            let rows = content.style_property_list.row_ids();
            assert_eq!(
                rows.len(),
                gfx_ui::devtools::DEVTOOLS_STYLE_PROPERTIES.len()
            );
            for row in rows {
                assert_eq!(
                    ctx.tree.parent(row).unwrap(),
                    Some(content.style_property_list.id())
                );
            }
        });
    }

    #[test]
    fn layout_tab_has_no_helper_copy() {
        assert!(format_note(DevtoolsTab::Layout, None).is_empty());
        assert!(format_note(DevtoolsTab::Style, None).is_empty());
    }

    #[test]
    fn scrolled_enum_triggers_keep_their_complete_visible_hit_regions() {
        with_build_context(|ctx| {
            let session = DevtoolsSession::new();
            let inspected = Rect::build(ctx).unwrap();
            let mut selection = gfx_ui::testing::devtools_selection(inspected.id(), "Rect", &[]);
            selection.computed = gfx_ui::devtools::DevtoolsComputedStyle::from_layout(
                ctx.tree.layout(inspected.id()).unwrap(),
                ctx.tree.taffy_style(inspected.id()).unwrap(),
            );
            session.select_element(selection);
            let mut panel = DevtoolsPanel::build(ctx).unwrap();
            panel.init(ctx, session).unwrap();

            settled_semantic_snapshot(panel.as_mut(), ctx, (1_000.0, 700.0)).unwrap();
            let targets = [
                panel
                    .properties
                    .content
                    .justify_content
                    .select_geometry_for_test(),
                panel
                    .properties
                    .content
                    .text_align
                    .select_geometry_for_test(),
            ];
            let (_, text_align_origin, text_align_size) = panel
                .properties
                .content
                .text_align
                .select_geometry_for_test();
            let controller = panel.properties.controller();
            let viewport = controller.viewport().unwrap();
            let target_y = viewport.y + viewport.height / 2.0;
            controller
                .vertical_controller()
                .set_offset(text_align_origin.1 + text_align_size.1 / 2.0 - target_y)
                .unwrap();
            settled_semantic_snapshot(panel.as_mut(), ctx, (1_000.0, 700.0)).unwrap();
            settled_semantic_snapshot(panel.as_mut(), ctx, (1_000.0, 700.0)).unwrap();

            let offset = controller.offset().1;
            for (trigger, unscrolled_origin, size) in targets {
                let point = (
                    unscrolled_origin.0 + size.0 / 2.0,
                    unscrolled_origin.1 + size.1 / 2.0 - offset,
                );
                assert!(
                    point.1 >= viewport.y && point.1 < viewport.y + viewport.height,
                    "test target must remain inside the visible properties viewport"
                );
                let mut hit = BoxHitTestResult::new();
                assert!(panel.hit_test_tree(&mut hit, point, None).unwrap());
                assert!(
                    hit.entries().iter().any(|entry| entry.target == trigger),
                    "scrolled trigger {trigger:?} was not in hit path at {point:?}: {:?}",
                    hit.entries()
                );
            }
        });
    }
}
