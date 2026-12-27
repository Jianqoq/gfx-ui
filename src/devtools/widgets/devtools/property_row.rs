use std::{cell::Cell, rc::Rc};

use super::theme::{ACCENT, CODE_FONT, CONTROL_BORDER, TEXT, TEXT_DIM, TEXT_MUTED, UI_FONT};
use crate::devtools::widgets::{
    input::{Input, InputCandidateFilter, InputChangeHandler, InputEventArgs, InputSubmitHandler},
    select::{Select, SelectEvents, SelectModel, SelectPalette, SelectRowStyle, SelectStyle},
};
use gfx_ui::{
    Color,
    build::{BuildContext, ElementSetup, Widget},
    devtools::{
        DevtoolsLayoutProperty, DevtoolsLayoutReading, DevtoolsLayoutUnit, DevtoolsLayoutValue,
        DevtoolsOverrideError, DevtoolsSession, DevtoolsStyleProperty, DevtoolsTraceKey,
    },
    elements::{Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, justify_space_between, pct, px},
    text::TextAlign,
    var::{DerivedCell, State, StateCell, WatchHandle},
};

#[component(hierarchy: root { label controls { input unit_select unit_label } })]
pub(super) struct DevtoolsPropertyRow {
    #[child]
    root: Rect,
    #[child]
    label: Text,
    #[child]
    input: Input,
    #[child]
    controls: Rect,
    #[child]
    unit_select: Select,
    #[child]
    unit_label: Text,

    #[default(StateCell::new(None))]
    unit_index: StateCell<Option<usize>>,
    #[default(StateCell::new(false))]
    input_enabled: StateCell<bool>,
    #[default(DerivedCell::new(CONTROL_BORDER))]
    input_border: DerivedCell<Color>,
    #[default(None)]
    selection_watch: Option<WatchHandle>,
}

#[derive(Clone, Copy)]
pub(super) struct DevtoolsPropertyRowArgs<'a> {
    pub(super) session: &'a DevtoolsSession,
    pub(super) property: DevtoolsNumericProperty,
}

#[derive(Clone, Copy)]
pub(super) enum DevtoolsNumericProperty {
    Layout(DevtoolsLayoutProperty),
    Style(DevtoolsStyleProperty),
}

impl DevtoolsNumericProperty {
    fn label(self) -> &'static str {
        match self {
            Self::Layout(property) => property.label(),
            Self::Style(property) => property.label(),
        }
    }

    fn supported_units(self) -> &'static [DevtoolsLayoutUnit] {
        const UNITLESS: &[DevtoolsLayoutUnit] = &[DevtoolsLayoutUnit::Unitless];
        match self {
            Self::Layout(property) => property.supported_units(),
            Self::Style(_) => UNITLESS,
        }
    }

    fn fixed_unit_label(self) -> &'static str {
        match self {
            Self::Layout(property) => property.supported_units()[0].label(),
            Self::Style(property) => property.unit_label(),
        }
    }

    fn allows_negative(self) -> bool {
        match self {
            Self::Layout(property) => property.allows_negative(),
            Self::Style(property) => property.allows_negative(),
        }
    }

    fn requires_integer(self) -> bool {
        matches!(self, Self::Layout(property) if property.requires_integer())
    }

    fn reading(self, session: &DevtoolsSession) -> Option<DevtoolsLayoutReading> {
        match self {
            Self::Layout(property) => session.layout_reading(property),
            Self::Style(property) => session.style_value(property).map(|value| {
                DevtoolsLayoutReading::Authored(DevtoolsLayoutValue::new(
                    value,
                    DevtoolsLayoutUnit::Unitless,
                ))
            }),
        }
    }

    fn selection_reading(
        self,
        session: &DevtoolsSession,
    ) -> Option<(DevtoolsTraceKey, Option<DevtoolsLayoutReading>)> {
        let key = session.selection_state().get_ref().as_ref()?.trace_key();
        Some((key, self.reading(session)))
    }

    fn set(
        self,
        session: &DevtoolsSession,
        value: DevtoolsLayoutValue,
    ) -> Result<(), gfx_ui::devtools::DevtoolsOverrideError> {
        match self {
            Self::Layout(property) => session.set_layout_override_value(property, value),
            Self::Style(property) if value.unit == DevtoolsLayoutUnit::Unitless => {
                session.set_style_override(property, value.value)
            }
            Self::Style(_) => Err(gfx_ui::devtools::DevtoolsOverrideError::UnsupportedUnit),
        }
    }
}

impl ElementSetup for DevtoolsPropertyRow {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = DevtoolsPropertyRowArgs<'a>;
    type EventArgs<'a> = DevtoolsPropertyRowArgs<'a>;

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
        self.controls
            .width(px(174.0))
            .height(px(28.0))
            .flex_direction(flex_row())
            .align_items(align_center())
            .gap(px(4.0));
        self.input.setup_styles(())?;
        self.input
            .width(px(116.0))
            .height(px(28.0))
            .min_width(px(0.0))
            .align_items(align_center())
            .pad_left(px(8.0))
            .pad_right(px(8.0));
        self.input.text.family(CODE_FONT).line_height(18.0);
        self.input
            .background(Color::WHITE)
            .border_color(CONTROL_BORDER)
            .border_width(1.0)
            .radius(4.0)
            .font_size(12.0);
        self.unit_select
            .setup_styles(compact_select_style(54.0, 72.0))?;
        self.unit_label
            .width(px(54.0))
            .font_size(11.0)
            .line_height(16.0)
            .family(UI_FONT)
            .pad_right(px(8.0))
            .align(TextAlign::Right);
        Ok(())
    }

    fn setup_model(
        self: &mut Box<Self>,
        args: DevtoolsPropertyRowArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.label.text(args.property.label().to_owned());
        self.input.setup_model(())?;
        self.input.bg.accessible_name(args.property.label());
        self.input.bind_enabled(&self.input_enabled);
        self.input_border.bind_cell(&self.input.focused, |focused| {
            if focused { ACCENT } else { CONTROL_BORDER }
        });
        let units = args.property.supported_units();
        let has_unit_menu = units.len() > 1;
        let fixed_unit = args.property.fixed_unit_label();
        self.unit_select.visible(has_unit_menu);
        self.unit_label
            .visible(!has_unit_menu && !fixed_unit.is_empty())
            .text(fixed_unit.to_owned());
        self.input
            .width(px(if fixed_unit.is_empty() { 174.0 } else { 116.0 }));
        let draft = self.input.value_state();
        let placeholder = self.input.placeholder.clone();
        let reading = args.property.selection_reading(args.session);
        let last_reading = Cell::new(reading);
        refresh_property(
            &draft,
            &placeholder,
            &self.input_enabled,
            &self.unit_index,
            reading.and_then(|(_, reading)| reading),
            args.property,
        );
        if matches!(args.property, DevtoolsNumericProperty::Style(_)) {
            self.root.visible(&self.input_enabled);
        }
        self.unit_select.setup_model(
            SelectModel::default()
                .selected(&self.unit_index)
                .enabled(&self.input_enabled)
                .placeholder(fixed_unit),
        )?;
        let input_enabled = self.input_enabled.clone();
        let unit_index = self.unit_index.clone();
        let watched_session = args.session.clone();
        self.selection_watch = Some(args.session.selection_state().watch(move || {
            let reading = args.property.selection_reading(&watched_session);
            // Bounds and other properties refresh independently. They must not take ownership of
            // an unchanged field's draft or its pending unit choice away from the editor.
            if last_reading.replace(reading) == reading {
                return;
            }
            refresh_property(
                &draft,
                &placeholder,
                &input_enabled,
                &unit_index,
                reading.and_then(|(_, reading)| reading),
                args.property,
            );
        }));
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.label.color(TEXT_MUTED);
        self.input.setup_theme(())?;
        self.input
            .text_color(TEXT)
            .placeholder_color(TEXT_DIM)
            .caret_color(ACCENT)
            .selection_color(Color::rgba(37, 99, 235, 0.18));
        self.input.bg.border_color(&self.input_border);
        self.unit_label.color(TEXT_DIM);
        self.unit_select.setup_theme(SelectPalette::light())?;
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: DevtoolsPropertyRowArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let allows_negative = args.property.allows_negative();
        let allows_decimal = !args.property.requires_integer();
        let candidate_filter: InputCandidateFilter =
            Rc::new(move |text| is_numeric_draft(text, allows_negative, allows_decimal));
        self.input.set_candidate_filter(Some(candidate_filter));

        let draft = self.input.value_state();
        let change_draft = draft.clone();
        let change_unit = self.unit_index.clone();
        let change_session = args.session.clone();
        let on_change: InputChangeHandler = Rc::new(move |text| {
            apply_valid_property_draft(
                text,
                &change_draft,
                &change_unit,
                &change_session,
                args.property,
            )
            .map_err(|error| error.to_string())?;
            Ok(())
        });
        let submit_draft = draft.clone();
        let submit_unit = self.unit_index.clone();
        let submit_session = args.session.clone();
        let on_submit: InputSubmitHandler = Rc::new(move |text| {
            commit_property(
                text,
                &submit_draft,
                &submit_unit,
                &submit_session,
                args.property,
            )
            .map_err(|error| error.to_string())?;
            Ok(())
        });
        self.input.setup_events(
            ctx,
            InputEventArgs {
                on_change: Some(on_change),
                on_submit: Some(on_submit),
            },
        )?;

        let blur_draft = draft.clone();
        let blur_unit = self.unit_index.clone();
        let blur_session = args.session.clone();
        self.input.bg.on_blurred(ctx, move |_| {
            let text = blur_draft.get_ref().clone();
            commit_property(&text, &blur_draft, &blur_unit, &blur_session, args.property)?;
            Ok(())
        });

        let options = self.unit_select.options();
        let items = args
            .property
            .supported_units()
            .iter()
            .map(|unit| options.item(unit.label()))
            .collect();
        let unit_draft = draft;
        let unit_index = self.unit_index.clone();
        let unit_session = args.session.clone();
        self.unit_select.setup_events(
            ctx,
            SelectEvents::new(items).on_select(move |index, _| {
                unit_index.set(Some(index));
                let text = unit_draft.get_ref().clone();
                apply_valid_property_draft(
                    &text,
                    &unit_draft,
                    &unit_index,
                    &unit_session,
                    args.property,
                )?;
                Ok(())
            }),
        )?;
        Ok(())
    }
}

#[cfg(test)]
impl DevtoolsPropertyRow {
    pub(super) fn is_available_for_test(&self) -> bool {
        self.input_enabled.get_val()
    }

    pub(super) fn commit_for_test(
        &self,
        session: &DevtoolsSession,
        property: DevtoolsNumericProperty,
        text: &str,
    ) {
        commit_property(
            text,
            &self.input.value_state(),
            &self.unit_index,
            session,
            property,
        )
        .unwrap();
    }
}

pub(super) fn compact_select_style(width: f32, max_height: f32) -> SelectStyle {
    SelectStyle {
        width,
        trigger_height: 28.0,
        trigger_horizontal_padding: 7.0,
        trigger_gap: 2.0,
        trigger_border_radius: 4.0,
        trigger_font_size: 11.0,
        trigger_icon_size: 12.0,
        panel_padding: 2.0,
        panel_border_radius: 5.0,
        max_height: Some(max_height),
        row: SelectRowStyle {
            min_width: 0.0,
            height: 30.0,
            horizontal_padding: 7.0,
            border_radius: 3.0,
            indicator_size: 12.0,
            gap: 4.0,
            font_size: 12.0,
            ..SelectRowStyle::default()
        },
        ..SelectStyle::default()
    }
}

fn is_numeric_draft(text: &str, allows_negative: bool, allows_decimal: bool) -> bool {
    if text.is_empty() {
        return true;
    }
    let text = if allows_negative {
        text.strip_prefix('-').unwrap_or(text)
    } else {
        text
    };
    if text.is_empty() {
        return allows_negative;
    }
    let mut decimal_seen = false;
    text.chars().all(|character| {
        if allows_decimal && character == '.' && !decimal_seen {
            decimal_seen = true;
            true
        } else {
            character.is_ascii_digit()
        }
    })
}

fn apply_valid_property_draft(
    text: &str,
    draft: &State<String>,
    unit_index: &StateCell<Option<usize>>,
    session: &DevtoolsSession,
    property: DevtoolsNumericProperty,
) -> Result<(), DevtoolsOverrideError> {
    let Ok(value) = text.parse::<f32>() else {
        // Empty text and a trailing sign are valid intermediate Input drafts.
        return Ok(());
    };
    let unit = selected_unit(unit_index, property).ok_or(DevtoolsOverrideError::UnsupportedUnit)?;
    property.set(session, DevtoolsLayoutValue::new(value, unit))?;
    // A synchronous selection refresh must not replace an in-progress spelling such as `12.`.
    draft.set_if_changed(text.to_owned());
    Ok(())
}

fn refresh_property(
    draft: &State<String>,
    placeholder: &State<String>,
    input_enabled: &StateCell<bool>,
    unit_index: &StateCell<Option<usize>>,
    reading: Option<DevtoolsLayoutReading>,
    property: DevtoolsNumericProperty,
) {
    let index = match reading {
        // Creating a numeric declaration from an automatic/empty one starts with the editor's
        // declared first unit. An existing value must match its exact unit instead.
        Some(DevtoolsLayoutReading::Automatic | DevtoolsLayoutReading::Empty) => Some(0),
        _ => reading
            .and_then(|reading| reading.value())
            .and_then(|value| {
                property
                    .supported_units()
                    .iter()
                    .position(|unit| *unit == value.unit)
            }),
    };
    input_enabled
        .set_if_changed(reading.is_some_and(|reading| reading.is_editable()) && index.is_some());
    unit_index.set_if_changed(index);
    let label = match reading {
        Some(DevtoolsLayoutReading::Automatic) => "auto",
        Some(DevtoolsLayoutReading::Empty) => "none",
        _ => "--",
    };
    // Keywords belong in the placeholder, not the numeric buffer: a user must be able to type
    // the first digit without selecting/removing a word rejected by the candidate filter.
    placeholder.set_if_changed(label.to_owned());
    draft.set_if_changed(numeric_draft(reading));
}

fn commit_property(
    text: &str,
    draft: &State<String>,
    unit_index: &StateCell<Option<usize>>,
    session: &DevtoolsSession,
    property: DevtoolsNumericProperty,
) -> Result<(), DevtoolsOverrideError> {
    let result = apply_valid_property_draft(text, draft, unit_index, session, property);
    draft.set_if_changed(numeric_draft(property.reading(session)));
    result
}

fn selected_unit(
    unit_index: &StateCell<Option<usize>>,
    property: DevtoolsNumericProperty,
) -> Option<DevtoolsLayoutUnit> {
    let index = unit_index.get_val()?;
    property.supported_units().get(index).copied()
}

fn numeric_draft(reading: Option<DevtoolsLayoutReading>) -> String {
    match reading {
        Some(DevtoolsLayoutReading::Authored(value)) => format_value(value.value),
        Some(DevtoolsLayoutReading::Computed(value)) => format_value(value),
        Some(
            DevtoolsLayoutReading::Automatic
            | DevtoolsLayoutReading::Empty
            | DevtoolsLayoutReading::Unrepresented,
        )
        | None => String::new(),
    }
}

fn format_value(value: f32) -> String {
    // An editable spelling must round-trip; rounding the display silently changes the next edit.
    value.to_string()
}

#[cfg(test)]
mod tests;
