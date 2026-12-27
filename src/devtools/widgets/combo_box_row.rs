use std::time::Duration;

use gfx_ui::{
    Brush, Color, MotionPolicy,
    build::{BuildContext, ElementSetup, Widget},
    elements::{Icon, IconDrawList, Rect, Text},
    layout::StyleExt,
    lib::taffy::Display,
    macros::component,
    prelude::{align_center, flex_row, pct, px},
    props::BorderRadius,
    rendering::backend::kurbo::Rect as KurboRect,
    text::TextAlign,
    var::{CheckedDerivedCell, Derived, DerivedCell, State, StateCell},
};

use crate::devtools::widgets::{control::ControlAvailability, option_palette::OptionPalette};

mod interaction;
mod visual;

use interaction::install_option_feedback;
use visual::{ComboBoxRowVisual, bind_option_visual, bind_selected_draws, bind_visual_brushes};

const DEFAULT_ROW_TRANSITION: MotionPolicy = MotionPolicy::Animated(Duration::from_millis(100));

fn secondary_presentation(secondary: Option<&str>) -> (String, Display) {
    match secondary {
        Some(secondary) => (secondary.to_owned(), Display::Flex),
        None => (String::new(), Display::None),
    }
}

/// Geometry used by the standard option rows created by
/// [`ComboBox::options`](crate::devtools::widgets::combo_box::ComboBox::options).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComboBoxRowStyle {
    pub min_width: f32,
    pub height: f32,
    pub horizontal_padding: f32,
    pub border_radius: f32,
    pub indicator_size: f32,
    pub gap: f32,
    pub font_size: f32,
    pub secondary_font_size: f32,
}

impl Default for ComboBoxRowStyle {
    fn default() -> Self {
        Self {
            min_width: 268.0,
            height: 38.0,
            horizontal_padding: 10.0,
            border_radius: 6.0,
            indicator_size: 16.0,
            gap: 8.0,
            font_size: 14.0,
            secondary_font_size: 12.0,
        }
    }
}

/// Visible content and optional reactive availability for one standard option.
pub struct ComboBoxRowModel<'a> {
    pub label: &'a str,
    pub secondary: Option<&'a str>,
    pub secondary_state: Option<&'a State<String>>,
    pub enabled: Option<&'a StateCell<bool>>,
}

impl<'a> ComboBoxRowModel<'a> {
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            secondary: None,
            secondary_state: None,
            enabled: None,
        }
    }

    #[cfg(test)]
    pub const fn secondary(mut self, secondary: &'a str) -> Self {
        self.secondary = Some(secondary);
        self.secondary_state = None;
        self
    }

    #[cfg(test)]
    pub const fn enabled(mut self, enabled: &'a StateCell<bool>) -> Self {
        self.enabled = Some(enabled);
        self
    }
}

impl<'a> From<&'a str> for ComboBoxRowModel<'a> {
    fn from(label: &'a str) -> Self {
        Self::new(label)
    }
}

/// Reactive selection state and visual-feedback policy supplied by the owning ComboBox.
#[derive(Clone)]
pub struct ComboBoxRowEvents {
    pub highlighted: DerivedCell<bool>,
    pub selected: DerivedCell<bool>,
    pub hover: Option<MotionPolicy>,
    pub press: Option<MotionPolicy>,
}

impl ComboBoxRowEvents {
    pub fn new(highlighted: DerivedCell<bool>, selected: DerivedCell<bool>) -> Self {
        Self {
            highlighted,
            selected,
            hover: Some(DEFAULT_ROW_TRANSITION),
            press: Some(DEFAULT_ROW_TRANSITION),
        }
    }
}

/// Product-ready ComboBox option with highlighted, selected, pressed, and disabled visuals.
#[component(hierarchy: background { label, secondary, selected_icon },
    initialize: initialize_checked,
)]
pub struct ComboBoxRow {
    #[child]
    background: Rect,
    #[child]
    label: Text,
    #[child]
    secondary: Text,
    #[child]
    selected_icon: Icon,

    #[default(ControlAvailability::default())]
    availability: ControlAvailability,
    #[default(DerivedCell::new(false))]
    highlighted: DerivedCell<bool>,
    #[default(DerivedCell::new(false))]
    selected: DerivedCell<bool>,
    #[default(StateCell::new(false))]
    hover_owns_visual: StateCell<bool>,
    #[default(StateCell::new(0.0))]
    hover_progress: StateCell<f32>,
    #[default(StateCell::new(0.0))]
    press_progress: StateCell<f32>,
    #[default(DerivedCell::new(OptionPalette::default()))]
    palette: DerivedCell<OptionPalette>,
    #[default(CheckedDerivedCell::new(ComboBoxRowVisual::default(), build_ctx.error_reporter()))]
    visual: CheckedDerivedCell<ComboBoxRowVisual>,
    #[default(DerivedCell::new(Display::None))]
    secondary_display: DerivedCell<Display>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    background_brush: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    foreground_brush: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    secondary_brush: Derived<Brush>,
    #[default(Derived::new(IconDrawList::default()))]
    selected_draws: Derived<IconDrawList>,
}

impl ComboBoxRow {
    fn initialize_checked(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let visual = self.visual.clone();
        // Reactive computation ownership ends with the node, even if the widget box is retained.
        ctx.on_unmount(self.id(), move |_| {
            visual.clear_bindings();
            Ok(())
        })?;
        Ok(())
    }

    /// Bind the primary option label to application-owned live font metrics.
    #[cfg(test)]
    pub fn bind_label_weight(
        &mut self,
        weight: &DerivedCell<gfx_ui::text::TextWeight>,
    ) -> &mut Self {
        self.label.weight(weight);
        self
    }

    pub fn bind_palette(&mut self, palette: &DerivedCell<OptionPalette>) -> &mut Self {
        self.palette.clear_bindings();
        self.palette
            .bind_cell(palette.as_state(), std::convert::identity);
        self.bind_visuals();
        self
    }

    fn bind_visuals(&mut self) {
        bind_option_visual(
            &self.visual,
            &self.palette,
            self.availability.state(),
            &self.highlighted,
            &self.hover_owns_visual,
            &self.hover_progress,
            &self.press_progress,
        );
        bind_visual_brushes(
            &self.visual,
            &self.background_brush,
            &self.foreground_brush,
            &self.secondary_brush,
        );
        bind_selected_draws(&self.selected_draws, &self.visual, &self.selected);
    }

    fn bind_secondary_display(output: &DerivedCell<Display>, secondary: &State<String>) {
        output.clear_bindings();
        output.bind_state(secondary, |secondary| {
            if secondary.get_ref().is_empty() {
                Display::None
            } else {
                Display::Flex
            }
        });
    }
}

impl ElementSetup for ComboBoxRow {
    type StyleArgs<'a> = ComboBoxRowStyle;
    type ThemeArgs<'a> = DerivedCell<OptionPalette>;
    type ModelArgs<'a> = ComboBoxRowModel<'a>;
    type EventArgs<'a> = ComboBoxRowEvents;

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.background
            .width(pct(100.0))
            .min_width(px(style.min_width))
            .height(px(style.height))
            .flex_shrink(0.0)
            .flex_direction(flex_row())
            .align_items(align_center())
            .gap(px(style.gap))
            .pad_left(px(style.horizontal_padding))
            .pad_right(px(style.horizontal_padding))
            .border_radius(BorderRadius::all(style.border_radius));
        self.label
            .flex_grow(1.0)
            .font_size(style.font_size)
            .align(TextAlign::Left);
        self.secondary
            .font_size(style.secondary_font_size)
            .align(TextAlign::Right);
        self.selected_icon
            .width(px(style.indicator_size))
            .height(px(style.indicator_size));
        self.selected_icon
            .view_box(KurboRect::new(0.0, 0.0, 16.0, 16.0));
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.label.text(model.label.to_string());
        self.secondary_display.clear_bindings();
        if let Some(secondary) = model.secondary_state {
            self.secondary.text(secondary);
            Self::bind_secondary_display(&self.secondary_display, secondary);
            self.secondary.display(&self.secondary_display);
        } else {
            let (secondary, display) = secondary_presentation(model.secondary);
            self.secondary_display.set(display);
            self.secondary.text(secondary).display(display);
        }
        self.background.accessible_name(model.label);
        self.availability
            .bind(model.enabled, self.background.interaction_handle());
        self.bind_visuals();
        Ok(())
    }

    fn setup_theme(
        self: &mut Box<Self>,
        palette: Self::ThemeArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.bind_palette(&palette);
        self.background.color(&self.background_brush);
        self.label.color(&self.foreground_brush);
        self.secondary.color(&self.secondary_brush);
        self.selected_icon.draws(&self.selected_draws);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let ComboBoxRowEvents {
            highlighted,
            selected,
            hover,
            press,
        } = events;
        retain_presentation_sources(
            &mut self.highlighted,
            &mut self.selected,
            highlighted,
            selected,
        );
        self.bind_visuals();
        install_option_feedback(
            ctx,
            &mut self.background,
            self.availability.state(),
            &self.highlighted,
            &self.hover_owns_visual,
            &self.hover_progress,
            &self.press_progress,
            hover,
            press,
        );
        Ok(())
    }
}

fn retain_presentation_sources(
    row_highlighted: &mut DerivedCell<bool>,
    row_selected: &mut DerivedCell<bool>,
    highlighted: DerivedCell<bool>,
    selected: DerivedCell<bool>,
) {
    // Move the complete derived owners into the row. Binding only to `as_state()` would retain
    // the current boolean but drop the upstream index watches with the temporary item descriptor.
    *row_highlighted = highlighted;
    *row_selected = selected;
}

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod tests {

    #[test]
    fn label_weight_survives_row_recycling_and_theme_changes() {
        use super::*;
        gfx_ui::testing::with_build_context(|ctx| {
            let mut row = ComboBoxRow::build(ctx).unwrap();
            row.setup_styles(ComboBoxRowStyle::default()).unwrap();
            let weight = DerivedCell::new(gfx_ui::text::TextWeight::MEDIUM);
            row.bind_label_weight(&weight);
            for (label, value) in [
                ("Cash", gfx_ui::text::TextWeight::BOLD),
                ("Margin", gfx_ui::text::TextWeight::NORMAL),
            ] {
                row.setup_model(ComboBoxRowModel::new(label)).unwrap();
                row.setup_theme(DerivedCell::new(OptionPalette::dark()))
                    .unwrap();
                weight.set(value);
                gfx_ui::testing::settled_semantic_snapshot(row.as_mut(), ctx, (280.0, 40.0))
                    .unwrap();
                assert_eq!(
                    row.label.get_buffer().lines[0]
                        .attrs_list()
                        .defaults()
                        .weight
                        .0,
                    value.0
                );
            }
        });
    }
    use super::*;

    #[test]
    fn model_preserves_secondary_text_and_reactive_availability() {
        let enabled = StateCell::new(false);
        let model = ComboBoxRowModel::new("AAPL")
            .secondary("Apple")
            .enabled(&enabled);
        assert_eq!(model.label, "AAPL");
        assert_eq!(model.secondary, Some("Apple"));
        assert!(model.secondary_state.is_none());
        assert!(std::ptr::eq(
            model.enabled.expect("enabled state"),
            &enabled
        ));
    }

    #[test]
    fn reactive_secondary_hides_empty_copy_and_reappears_with_a_reason() {
        let reason = State::new(String::new());
        let display = DerivedCell::new(Display::Flex);
        ComboBoxRow::bind_secondary_display(&display, &reason);
        assert_eq!(display.get_val(), Display::None);

        reason.set("Unavailable on this venue".to_owned());
        assert_eq!(display.get_val(), Display::Flex);
        reason.set(String::new());
        assert_eq!(display.get_val(), Display::None);
    }

    #[test]
    fn model_rebinding_restores_secondary_visibility_after_an_empty_row() {
        // Virtual controls reuse one physical row for different logical items. The model update
        // must therefore write both visibility endpoints instead of leaving Display::None from a
        // previous item. This regression fixes the pooled-row root cause, not a virtual-list
        // special case.
        assert_eq!(secondary_presentation(None), (String::new(), Display::None));
        assert_eq!(
            secondary_presentation(Some("NASDAQ")),
            ("NASDAQ".to_owned(), Display::Flex)
        );
    }

    #[test]
    fn transferred_presentation_keeps_its_upstream_bindings_alive() {
        let highlighted_index = StateCell::new(Some(0));
        let presentation_highlighted = DerivedCell::new(false);
        presentation_highlighted
            .bind_cell(&highlighted_index, |highlighted| highlighted == Some(0));
        let selected_index = StateCell::new(Some(1));
        let presentation_selected = DerivedCell::new(false);
        presentation_selected.bind_cell(&selected_index, |selected| selected == Some(1));
        let mut row_highlighted = DerivedCell::new(false);
        let mut row_selected = DerivedCell::new(false);

        retain_presentation_sources(
            &mut row_highlighted,
            &mut row_selected,
            presentation_highlighted,
            presentation_selected,
        );
        highlighted_index.set(Some(3));
        assert!(!row_highlighted.get_val());
        selected_index.set(Some(3));
        assert!(!row_selected.get_val());
        highlighted_index.set(Some(0));
        assert!(row_highlighted.get_val());
        selected_index.set(Some(1));
        assert!(row_selected.get_val());
    }
}
