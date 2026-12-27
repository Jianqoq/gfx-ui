use super::{DevtoolsNumericProperty, is_numeric_draft};
use gfx_ui::devtools::DevtoolsStyleProperty;

#[test]
fn a_missing_or_invalid_unit_cannot_write_a_layout_override() {
    use super::*;
    use gfx_ui::{devtools::DevtoolsLayoutProperty, ids::ElementId, testing::devtools_selection};

    for index in [None, Some(usize::MAX)] {
        let session = DevtoolsSession::new();
        session.select_element(devtools_selection(ElementId::new(7), "Rect", &[]));
        session
            .set_layout_override(DevtoolsLayoutProperty::Width, 12.0)
            .unwrap();
        let draft = State::new("64".to_owned());
        let unit = StateCell::new(index);

        let result = apply_valid_property_draft(
            "64",
            &draft,
            &unit,
            &session,
            DevtoolsNumericProperty::Layout(DevtoolsLayoutProperty::Width),
        );
        assert_eq!(result, Err(DevtoolsOverrideError::UnsupportedUnit));

        assert_eq!(
            session.layout_value(DevtoolsLayoutProperty::Width),
            Some(DevtoolsLayoutValue::new(12.0, DevtoolsLayoutUnit::Pixels))
        );
    }
}

#[test]
fn numeric_display_preserves_the_editable_value() {
    for value in [0.0001_f32, 12.345678, 1.0001, -0.125, 100.0] {
        assert_eq!(super::format_value(value).parse::<f32>().unwrap(), value);
    }
}

#[test]
fn an_automatic_property_starts_with_a_valid_numeric_editing_draft() {
    use super::*;
    use gfx_ui::{
        devtools::DevtoolsComputedStyle,
        ids::ElementId,
        lib::taffy,
        testing::{devtools_selection, with_build_context},
    };
    with_build_context(|ctx| {
        let session = DevtoolsSession::new();
        let mut selection = devtools_selection(ElementId::new(7), "Rect", &[]);
        selection.computed =
            DevtoolsComputedStyle::from_layout(&taffy::Layout::default(), &taffy::Style::default());
        session.select_element(selection);
        for property in [
            DevtoolsLayoutProperty::MinWidth,
            DevtoolsLayoutProperty::GridTemplateColumns,
        ] {
            let mut row = DevtoolsPropertyRow::build(ctx).unwrap();
            let args = DevtoolsPropertyRowArgs {
                session: &session,
                property: DevtoolsNumericProperty::Layout(property),
            };
            row.setup(ctx, (), (), args, args).unwrap();
            let draft = row.input.value_state();
            assert!(
                is_numeric_draft(&draft.get_ref(), false, true),
                "initial draft must accept ordinary numeric typing"
            );
        }
    });
}

#[test]
fn automatic_and_empty_declarations_remain_editable_without_numeric_seeds() {
    use super::*;
    use gfx_ui::{
        devtools::DevtoolsComputedStyle, ids::ElementId, lib::taffy, testing::devtools_selection,
    };
    let session = DevtoolsSession::new();
    let mut selection = devtools_selection(ElementId::new(7), "Rect", &[]);
    selection.computed =
        DevtoolsComputedStyle::from_layout(&taffy::Layout::default(), &taffy::Style::default());
    session.select_element(selection);
    for (property, label) in [
        (DevtoolsLayoutProperty::MinWidth, "auto"),
        (DevtoolsLayoutProperty::GridTemplateColumns, "none"),
    ] {
        let draft = State::new(String::new());
        let placeholder = State::new(String::new());
        let enabled = StateCell::new(false);
        let unit = StateCell::new(None);
        let property = DevtoolsNumericProperty::Layout(property);
        refresh_property(
            &draft,
            &placeholder,
            &enabled,
            &unit,
            property.reading(&session),
            property,
        );
        assert!(enabled.get_val());
        assert!(draft.get_ref().is_empty());
        assert_eq!(&*placeholder.get_ref(), label);
        assert_eq!(unit.get_val(), Some(0));

        commit_property("12.345", &draft, &unit, &session, property).unwrap();

        assert_eq!(&*draft.get_ref(), "12.345");
    }
}

#[test]
fn a_rejected_numeric_edit_reports_the_error_and_preserves_the_value() {
    use super::*;
    use gfx_ui::{ids::ElementId, testing::devtools_selection};
    let session = DevtoolsSession::new();
    session.select_element(devtools_selection(
        ElementId::new(7),
        "Text",
        &[(DevtoolsStyleProperty::TextFontSize, 12.0)],
    ));
    let draft = State::new("0".to_owned());
    let unit = StateCell::new(Some(0));
    assert_eq!(
        commit_property(
            "0",
            &draft,
            &unit,
            &session,
            DevtoolsNumericProperty::Style(DevtoolsStyleProperty::TextFontSize)
        ),
        Err(DevtoolsOverrideError::InvalidValue)
    );
    assert_eq!(
        session.style_value(DevtoolsStyleProperty::TextFontSize),
        Some(12.0)
    );
    assert_eq!(&*draft.get_ref(), "12");
}

#[test]
fn numeric_draft_filter_accepts_editing_intermediates_only() {
    for accepted in ["", ".", "0.", "12", "12.5"] {
        assert!(is_numeric_draft(accepted, false, true), "{accepted:?}");
    }
    for accepted in ["-", "-.", "-1", "-12.5"] {
        assert!(is_numeric_draft(accepted, true, true), "{accepted:?}");
    }
    for rejected in ["-1", "1.2.3", "12px", " "] {
        assert!(!is_numeric_draft(rejected, false, true), "{rejected:?}");
    }
    assert!(is_numeric_draft("-12", true, false));
    assert!(!is_numeric_draft("-12.5", true, false));
}

#[test]
fn primitive_style_rows_keep_their_declared_fixed_units() {
    assert_eq!(
        DevtoolsNumericProperty::Style(DevtoolsStyleProperty::TextFontSize).fixed_unit_label(),
        "px"
    );
    assert_eq!(
        DevtoolsNumericProperty::Style(DevtoolsStyleProperty::TextLetterSpacing).fixed_unit_label(),
        "em"
    );
    assert_eq!(
        DevtoolsNumericProperty::Style(DevtoolsStyleProperty::RectOpacity).fixed_unit_label(),
        ""
    );
}

#[test]
fn unrelated_selection_geometry_preserves_a_pending_unit_choice() {
    use super::*;
    use gfx_ui::{
        devtools::DevtoolsComputedStyle,
        ids::ElementId,
        lib::taffy,
        testing::{devtools_selection, with_build_context},
    };
    with_build_context(|ctx| {
        let session = DevtoolsSession::new();
        let mut selection = devtools_selection(ElementId::new(7), "Rect", &[]);
        selection.computed =
            DevtoolsComputedStyle::from_layout(&taffy::Layout::default(), &taffy::Style::default());
        session.select_element(selection);
        let property = DevtoolsNumericProperty::Layout(DevtoolsLayoutProperty::MinWidth);
        let mut row = DevtoolsPropertyRow::build(ctx).unwrap();
        let args = DevtoolsPropertyRowArgs {
            session: &session,
            property,
        };
        row.setup(ctx, (), (), args, args).unwrap();
        row.unit_index.set(Some(1));

        session
            .selection_state()
            .update(|selection| selection.as_mut().unwrap().bounds[0] += 1.0);

        assert_eq!(row.unit_index.get_val(), Some(1));
        apply_valid_property_draft(
            "25",
            &row.input.value_state(),
            &row.unit_index,
            &session,
            property,
        )
        .unwrap();
        assert_eq!(
            session.layout_value(DevtoolsLayoutProperty::MinWidth),
            Some(DevtoolsLayoutValue::new(25.0, DevtoolsLayoutUnit::Percent))
        );
    });
}

#[test]
fn unrelated_selection_updates_preserve_intermediate_numeric_spelling() {
    use super::*;
    use gfx_ui::{
        ids::ElementId,
        testing::{devtools_selection, with_build_context},
    };
    for spelling in ["12.", "-", ""] {
        with_build_context(|ctx| {
            let session = DevtoolsSession::new();
            session.select_element(devtools_selection(ElementId::new(7), "Rect", &[]));
            session
                .set_layout_override(DevtoolsLayoutProperty::MarginLeft, 12.0)
                .unwrap();
            let property = DevtoolsNumericProperty::Layout(DevtoolsLayoutProperty::MarginLeft);
            let mut row = DevtoolsPropertyRow::build(ctx).unwrap();
            let args = DevtoolsPropertyRowArgs {
                session: &session,
                property,
            };
            row.setup(ctx, (), (), args, args).unwrap();
            let draft = row.input.value_state();
            draft.set(spelling.to_owned());
            apply_valid_property_draft(spelling, &draft, &row.unit_index, &session, property)
                .unwrap();

            session
                .selection_state()
                .update(|selection| selection.as_mut().unwrap().bounds[0] += 1.0);

            assert_eq!(&*draft.get_ref(), spelling);
            session
                .set_layout_override(DevtoolsLayoutProperty::MarginLeft, 18.0)
                .unwrap();
            assert_eq!(
                &*draft.get_ref(),
                "18",
                "an actual property change still refreshes the input"
            );
            let next = devtools_selection(ElementId::new(8), "Rect", &[]);
            session.select_element(next);
            assert_eq!(
                &*draft.get_ref(),
                "",
                "a new selection retires the prior draft"
            );
        });
    }
}
