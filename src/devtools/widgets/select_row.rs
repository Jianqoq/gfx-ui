use std::time::Duration;

use gfx_ui::{
    Brush, Color, MotionPolicy,
    build::{BuildContext, ElementSetup, Widget},
    elements::{Icon, IconDrawList, Rect, Text},
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, pct, px},
    props::BorderRadius,
    rendering::backend::kurbo::Rect as KurboRect,
    text::TextAlign,
    var::{CheckedDerivedCell, Derived, DerivedCell, StateCell},
};

use crate::devtools::widgets::select::SelectPalette;

mod interaction;
mod visual;

use interaction::install_option_feedback;
use visual::{SelectRowVisual, bind_option_visual, bind_selected_draws, bind_visual_brushes};

const DEFAULT_ROW_TRANSITION: MotionPolicy = MotionPolicy::Animated(Duration::from_millis(100));

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectRowStyle {
    pub min_width: f32,
    pub height: f32,
    pub horizontal_padding: f32,
    pub border_radius: f32,
    pub indicator_size: f32,
    pub gap: f32,
    pub font_size: f32,
}

impl Default for SelectRowStyle {
    fn default() -> Self {
        Self {
            min_width: 268.0,
            height: 38.0,
            horizontal_padding: 10.0,
            border_radius: 6.0,
            indicator_size: 16.0,
            gap: 8.0,
            font_size: 14.0,
        }
    }
}

/// Reactive selection state and visual-feedback policy supplied by the owning Select.
#[derive(Clone)]
pub struct SelectRowEvents {
    pub highlighted: DerivedCell<bool>,
    pub selected: DerivedCell<bool>,
}

impl SelectRowEvents {
    pub fn new(highlighted: DerivedCell<bool>, selected: DerivedCell<bool>) -> Self {
        Self {
            highlighted,
            selected,
        }
    }
}

/// One option in the inspector unit or enum selector.
#[component(hierarchy: background { label, selected_icon },
    initialize: initialize_checked,
)]
pub struct SelectRow {
    #[child]
    background: Rect,
    #[child]
    label: Text,
    #[child]
    selected_icon: Icon,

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
    #[default(DerivedCell::new(SelectPalette::default()))]
    palette: DerivedCell<SelectPalette>,
    #[default(CheckedDerivedCell::new(SelectRowVisual::default(), build_ctx.error_reporter()))]
    visual: CheckedDerivedCell<SelectRowVisual>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    background_brush: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    foreground_brush: Derived<Brush>,
    #[default(Derived::new(IconDrawList::default()))]
    selected_draws: Derived<IconDrawList>,
}

impl SelectRow {
    fn initialize_checked(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let visual = self.visual.clone();
        // Reactive computation ownership ends with the node, even if the widget box is retained.
        ctx.on_unmount(self.id(), move |_| {
            visual.clear_bindings();
            Ok(())
        })?;
        Ok(())
    }

    fn bind_visuals(&mut self) {
        bind_option_visual(
            &self.visual,
            &self.palette,
            &self.highlighted,
            &self.hover_owns_visual,
            &self.hover_progress,
            &self.press_progress,
        );
        bind_visual_brushes(&self.visual, &self.background_brush, &self.foreground_brush);
        bind_selected_draws(&self.selected_draws, &self.visual, &self.selected);
    }
}

impl ElementSetup for SelectRow {
    type StyleArgs<'a> = SelectRowStyle;
    type ThemeArgs<'a> = DerivedCell<SelectPalette>;
    type ModelArgs<'a> = &'a str;
    type EventArgs<'a> = SelectRowEvents;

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
        self.selected_icon
            .width(px(style.indicator_size))
            .height(px(style.indicator_size));
        self.selected_icon
            .view_box(KurboRect::new(0.0, 0.0, 16.0, 16.0));
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.label.text(model.to_owned());
        self.background.accessible_name(model);
        Ok(())
    }

    fn setup_theme(
        self: &mut Box<Self>,
        palette: Self::ThemeArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.palette = palette;
        self.bind_visuals();
        self.background.color(&self.background_brush);
        self.label.color(&self.foreground_brush);
        self.selected_icon.draws(&self.selected_draws);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let SelectRowEvents {
            highlighted,
            selected,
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
            &self.highlighted,
            &self.hover_owns_visual,
            &self.hover_progress,
            &self.press_progress,
            DEFAULT_ROW_TRANSITION,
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

    use super::*;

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
