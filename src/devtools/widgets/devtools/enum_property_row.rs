use super::{
    property_row::compact_select_style,
    theme::{TEXT_MUTED, UI_FONT},
};
use crate::devtools::widgets::select::{Select, SelectEvents, SelectModel, SelectPalette};
use gfx_ui::{
    build::{BuildContext, ElementSetup},
    devtools::{DevtoolsLayoutEnumProperty, DevtoolsSession},
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, justify_space_between, pct, px},
    text::TextAlign,
    var::{StateCell, WatchHandle},
};

#[component(hierarchy: root { label select })]
pub(super) struct DevtoolsEnumPropertyRow {
    #[child]
    root: Rect,
    #[child]
    label: Text,
    #[child]
    select: Select,

    #[default(StateCell::new(None))]
    selected: StateCell<Option<usize>>,
    #[default(StateCell::new(false))]
    enabled: StateCell<bool>,
    #[default(None)]
    selection_watch: Option<WatchHandle>,
}

#[derive(Clone, Copy)]
pub(super) struct DevtoolsEnumPropertyRowArgs<'a> {
    pub(super) session: &'a DevtoolsSession,
    pub(super) property: DevtoolsLayoutEnumProperty,
}

impl ElementSetup for DevtoolsEnumPropertyRow {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = DevtoolsEnumPropertyRowArgs<'a>;
    type EventArgs<'a> = DevtoolsEnumPropertyRowArgs<'a>;

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.root
            .width(pct(100.0))
            .height(px(36.0))
            .min_width(px(0.0))
            .flex_direction(flex_row())
            .align_items(align_center())
            .justify_content(justify_space_between())
            .pad_left(px(2.0))
            .pad_right(px(2.0));
        self.label
            .font_size(12.0)
            .line_height(18.0)
            .family(UI_FONT)
            .align(TextAlign::Left);
        self.select
            .setup_styles(compact_select_style(174.0, 196.0))?;
        Ok(())
    }

    fn setup_model(
        self: &mut Box<Self>,
        args: DevtoolsEnumPropertyRowArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.label.text(args.property.label().to_owned());
        refresh_property(&self.selected, &self.enabled, args.session, args.property);
        self.select.setup_model(
            SelectModel::default()
                .selected(&self.selected)
                .enabled(&self.enabled)
                .placeholder("--"),
        )?;
        let selected = self.selected.clone();
        let enabled = self.enabled.clone();
        let watched_session = args.session.clone();
        self.selection_watch = Some(args.session.selection_state().watch(move || {
            refresh_property(&selected, &enabled, &watched_session, args.property);
        }));
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.label.color(TEXT_MUTED);
        self.select.setup_theme(SelectPalette::light())?;
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: DevtoolsEnumPropertyRowArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let options = self.select.options();
        let items = args
            .property
            .options()
            .iter()
            .map(|label| options.item(label))
            .collect();
        let session = args.session.clone();
        self.select.setup_events(
            ctx,
            SelectEvents::new(items).on_select(move |index, _| {
                session.set_layout_enum_override(args.property, index)?;
                Ok(())
            }),
        )?;
        Ok(())
    }
}

fn refresh_property(
    selected: &StateCell<Option<usize>>,
    enabled: &StateCell<bool>,
    session: &DevtoolsSession,
    property: DevtoolsLayoutEnumProperty,
) {
    let value = session.layout_enum_value(property);
    let has_selection = session.selection_state().get_ref().is_some();
    selected.set_if_changed(value);
    // An unknown current value has no selected option, but the user can still choose an explicit
    // supported declaration. Availability and representation are independent states.
    enabled.set_if_changed(has_selection);
}

#[cfg(test)]
impl DevtoolsEnumPropertyRow {
    pub(super) fn select_geometry_for_test(
        &self,
    ) -> (gfx_ui::ids::ElementId, (f32, f32), (f32, f32)) {
        use gfx_ui::build::Widget as _;

        (
            self.select.id(),
            self.select.get_base().get_global_pos(),
            self.select.get_base().get_size(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gfx_ui::devtools::DevtoolsLayoutEnumProperty;

    #[test]
    fn an_unrepresented_current_value_can_be_replaced_with_an_explicit_option() {
        use super::*;
        use gfx_ui::{
            devtools::DevtoolsComputedStyle, ids::ElementId, lib::taffy,
            testing::devtools_selection,
        };
        let session = DevtoolsSession::new();
        let mut selection = devtools_selection(ElementId::new(7), "Rect", &[]);
        selection.computed = DevtoolsComputedStyle::from_layout(
            &taffy::Layout::default(),
            &taffy::Style {
                align_items: taffy::AlignItems {
                    keyword: taffy::AlignItemsKeyword::Baseline,
                    safety: taffy::AlignmentSafety::Safe,
                },
                ..taffy::Style::default()
            },
        );
        session.select_element(selection);
        let selected = StateCell::new(Some(0));
        let enabled = StateCell::new(false);
        let property = DevtoolsLayoutEnumProperty::AlignItems;

        refresh_property(&selected, &enabled, &session, property);

        assert_eq!(selected.get_val(), None);
        assert!(
            enabled.get_val(),
            "unknown current values must not prevent choosing a supported override"
        );
        let center = property
            .options()
            .iter()
            .position(|option| *option == "center")
            .unwrap();
        session.set_layout_enum_override(property, center).unwrap();
        refresh_property(&selected, &enabled, &session, property);
        assert_eq!(selected.get_val(), Some(center));
        refresh_property(&selected, &enabled, &DevtoolsSession::new(), property);
        assert_eq!(selected.get_val(), None);
        assert!(!enabled.get_val());
    }

    #[test]
    fn every_enum_editor_has_multiple_selectable_options() {
        for property in gfx_ui::devtools::DEVTOOLS_LAYOUT_ENUM_PROPERTIES {
            assert!(property.options().len() > 1, "{property:?}");
        }
        assert!(
            DevtoolsLayoutEnumProperty::AlignItems
                .options()
                .contains(&"safe center")
        );
    }
}
