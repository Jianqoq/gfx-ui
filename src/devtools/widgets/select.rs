use std::{rc::Rc, time::Duration};

use gfx_ui::{
    Brush, Color, MotionPolicy,
    build::{BuildContext, ElementSetup, Widget},
    elements::IconDrawList,
    layout::StyleExt,
    macros::component,
    prelude::{align_center, flex_row, pct, px},
    props::{BorderRadius, BorderWidths, RectShadow},
    rendering::backend::kurbo::Rect as KurboRect,
    semantics::SemanticRole,
    text::TextAlign,
    var::{CheckedDerivedCell, Derived, DerivedCell, State, StateCell, WatchHandle},
};

pub use crate::devtools::widgets::select_row::{
    SelectRow, SelectRowEvents, SelectRowModel, SelectRowStyle,
};
use crate::devtools::widgets::{
    dropdown::{
        Dropdown, DropdownButton, DropdownButtonModel, DropdownItemArgs, DropdownStyleArgs,
    },
    focus_ring::FocusRingStyle,
    icons::chevron::dropdown_chevron_draws,
    scroll_bar::ScrollBarStyle,
    visual_color::bind_palette_color,
};

mod behavior;
mod interaction;
mod standard;
mod theme;

pub use theme::SelectPalette;
pub(crate) use theme::bind_row_palette;
use theme::{SelectTriggerVisual, bind_trigger_brushes, bind_trigger_visual};

pub type SelectHandler = Rc<dyn Fn(usize, &str) -> anyhow::Result<()>>;

/// One statically owned Select option and the text/value used by selection behavior.
pub struct SelectItem<'a, Row: Widget + ElementSetup> {
    pub setup: DropdownItemArgs<'a, Row>,
    pub value: String,
    pub label: String,
    pub typeahead_text: String,
    presentation: Option<SelectItemPresentation>,
}

impl<'a, Row: Widget + ElementSetup> SelectItem<'a, Row> {
    pub fn new(
        value: impl Into<String>,
        label: impl Into<String>,
        setup: DropdownItemArgs<'a, Row>,
    ) -> Self {
        let label = label.into();
        Self {
            value: value.into(),
            typeahead_text: label.clone(),
            label,
            setup,
            presentation: None,
        }
    }

    pub(crate) fn with_presentation(mut self, presentation: SelectItemPresentation) -> Self {
        self.presentation = Some(presentation);
        self
    }
}

#[derive(Clone)]
pub(crate) struct SelectItemPresentation {
    pub(crate) highlighted: DerivedCell<bool>,
    pub(crate) selected: DerivedCell<bool>,
}

impl SelectItemPresentation {
    fn bind(
        &self,
        index: usize,
        highlighted: &StateCell<Option<usize>>,
        selected: &StateCell<Option<usize>>,
    ) {
        self.highlighted.clear_bindings();
        self.highlighted
            .bind_cell(highlighted, move |value| value == Some(index));
        self.selected.clear_bindings();
        self.selected
            .bind_cell(selected, move |value| value == Some(index));
    }
}

/// Complete geometry for the standard non-editable Select.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectStyle {
    pub max_height: Option<f32>,
    pub width: f32,
    pub trigger_height: f32,
    pub trigger_horizontal_padding: f32,
    pub trigger_gap: f32,
    pub trigger_border_width: f32,
    pub trigger_border_radius: f32,
    pub trigger_font_size: f32,
    pub trigger_icon_size: f32,
    pub panel_padding: f32,
    pub panel_border_width: f32,
    pub panel_border_radius: f32,
    pub shadow: RectShadow,
    pub scroll_bar: ScrollBarStyle,
    pub row: SelectRowStyle,
}

impl Default for SelectStyle {
    fn default() -> Self {
        Self {
            max_height: Some(280.0),
            width: 280.0,
            trigger_height: 40.0,
            trigger_horizontal_padding: 12.0,
            trigger_gap: 8.0,
            trigger_border_width: 1.0,
            trigger_border_radius: 9.0,
            trigger_font_size: 14.0,
            trigger_icon_size: 16.0,
            panel_padding: 5.0,
            panel_border_width: 1.0,
            panel_border_radius: 9.0,
            shadow: RectShadow::new(0.0, 6.0, 18.0).radius(9.0),
            scroll_bar: ScrollBarStyle::default(),
            row: SelectRowStyle::default(),
        }
    }
}

/// Reactive selection, availability, and placeholder content.
pub struct SelectModel<'a> {
    pub selected: Option<&'a StateCell<Option<usize>>>,
    pub enabled: Option<&'a StateCell<bool>>,
    pub placeholder: &'a str,
}

impl<'a> SelectModel<'a> {
    pub const fn selected(mut self, selected: &'a StateCell<Option<usize>>) -> Self {
        self.selected = Some(selected);
        self
    }

    pub const fn enabled(mut self, enabled: &'a StateCell<bool>) -> Self {
        self.enabled = Some(enabled);
        self
    }

    pub const fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }
}

impl Default for SelectModel<'_> {
    fn default() -> Self {
        Self {
            selected: None,
            enabled: None,
            placeholder: "Select an option",
        }
    }
}

/// Options, selection callback, popup motion, and trigger feedback policy.
pub struct SelectEvents<'a, Row: Widget + ElementSetup> {
    pub items: Vec<SelectItem<'a, Row>>,
    pub on_select: Option<SelectHandler>,
    pub transition: MotionPolicy,
    pub hover: Option<MotionPolicy>,
    pub press: Option<MotionPolicy>,
    pub typeahead_timeout: Duration,
    /// Window-edge padding `(top, bottom, left, right)`. Top/bottom also define the trigger gap.
    pub pads: (f32, f32, f32, f32),
    pub show_below: bool,
}

impl<'a, Row: Widget + ElementSetup> SelectEvents<'a, Row> {
    pub fn new(items: Vec<SelectItem<'a, Row>>) -> Self {
        let feedback = Some(MotionPolicy::Animated(Duration::from_millis(120)));
        Self {
            items,
            on_select: None,
            transition: crate::devtools::widgets::popup_motion::DEFAULT_TRANSITION,
            hover: feedback,
            press: feedback,
            typeahead_timeout: Duration::from_millis(750),
            pads: (8.0, 8.0, 8.0, 8.0),
            show_below: true,
        }
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(usize, &str) -> anyhow::Result<()> + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

/// A product-ready non-editable single-selection control.
///
/// Focus remains on the trigger while the popup is open. Arrow and typeahead navigation publish an
/// active descendant, and Enter/Space commits the highlighted option without moving Tab focus into
/// the portal listbox.
#[component(
    hierarchy: dropdown,
    initialize: initialize_checked,
)]
pub struct Select<Row = SelectRow>
where
    Row: Widget + ElementSetup + StyleExt + 'static,
{
    #[child]
    dropdown: Dropdown<DropdownButton, Row>,

    #[default(StateCell::new(None))]
    highlighted: StateCell<Option<usize>>,
    #[default(StateCell::new(None))]
    selected: StateCell<Option<usize>>,
    #[default(Derived::new("Select an option".to_string()))]
    display_label: Derived<String>,
    #[default(Derived::new(String::new()))]
    semantic_value: Derived<String>,
    #[default(DerivedCell::new(false))]
    has_selection: DerivedCell<bool>,
    #[default(State::new("Select an option".to_string()))]
    placeholder: State<String>,
    #[default(StateCell::new(false))]
    focused: StateCell<bool>,
    #[default(StateCell::new(0.0))]
    hover_progress: StateCell<f32>,
    #[default(StateCell::new(0.0))]
    press_progress: StateCell<f32>,
    #[default(DerivedCell::new(SelectPalette::default()))]
    palette: DerivedCell<SelectPalette>,
    #[default(CheckedDerivedCell::new(SelectTriggerVisual::default(), build_ctx.error_reporter()))]
    trigger_visual: CheckedDerivedCell<SelectTriggerVisual>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    trigger_background: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    trigger_border: Derived<Brush>,
    #[default(Derived::new(Brush::Solid(Color::TRANSPARENT)))]
    trigger_foreground: Derived<Brush>,
    #[default(Derived::new(IconDrawList::default()))]
    chevron_draws: Derived<IconDrawList>,
    #[default(DerivedCell::new(SelectPalette::default().surface))]
    surface_color: DerivedCell<Color>,
    #[default(DerivedCell::new(SelectPalette::default().surface_border))]
    surface_border_color: DerivedCell<Color>,
    #[default(DerivedCell::new(SelectPalette::default().shadow))]
    surface_shadow_color: DerivedCell<Color>,
    #[default(DerivedCell::new(SelectPalette::default().scrollbar_thumb))]
    scrollbar_thumb_color: DerivedCell<Color>,
    #[default(SelectRowStyle::default())]
    standard_row_style: SelectRowStyle,
    #[default(RectShadow::new(0.0, 6.0, 18.0).radius(9.0))]
    surface_shadow: RectShadow,
    #[default(WatchHandle::default())]
    enabled_watch: WatchHandle,
    #[default(WatchHandle::default())]
    typeahead_watch: WatchHandle,
}

impl<Row> Select<Row>
where
    Row: Widget + ElementSetup + StyleExt + 'static,
{
    fn initialize_checked(&mut self, ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        let trigger_visual = self.trigger_visual.clone();
        // Reactive computation ownership ends with the node, even if the widget box is retained.
        ctx.on_unmount(self.id(), move |_| {
            trigger_visual.clear_bindings();
            Ok(())
        })?;
        Ok(())
    }

    fn bind_palette_outputs(&mut self) {
        bind_trigger_visual(
            &self.trigger_visual,
            &self.palette,
            self.dropdown.trigger.enabled_state(),
            &self.focused,
            &self.has_selection,
            &self.hover_progress,
            &self.press_progress,
        );
        bind_trigger_brushes(
            &self.trigger_visual,
            &self.trigger_background,
            &self.trigger_border,
            &self.trigger_foreground,
        );
        self.bind_chevron();
        bind_palette_color(&self.surface_color, &self.palette, |palette| {
            palette.surface
        });
        bind_palette_color(&self.surface_border_color, &self.palette, |palette| {
            palette.surface_border
        });
        bind_palette_color(&self.surface_shadow_color, &self.palette, |palette| {
            palette.shadow
        });
        bind_palette_color(&self.scrollbar_thumb_color, &self.palette, |palette| {
            palette.scrollbar_thumb
        });
    }

    fn bind_chevron(&self) {
        self.chevron_draws.clear_bindings();
        self.chevron_draws.bind_cell(self.palette.as_state(), {
            let open = self.dropdown.show.clone();
            let enabled = self.dropdown.trigger.enabled_state().clone();
            move |palette| {
                dropdown_chevron_draws(
                    Brush::Solid(if enabled.get_val() {
                        palette.trigger_icon
                    } else {
                        palette.trigger_foreground_disabled
                    }),
                    open.get_val(),
                )
            }
        });
        self.chevron_draws.bind_cell(&self.dropdown.show, {
            let palette = self.palette.clone();
            let enabled = self.dropdown.trigger.enabled_state().clone();
            move |open| {
                let palette = palette.get_val();
                dropdown_chevron_draws(
                    Brush::Solid(if enabled.get_val() {
                        palette.trigger_icon
                    } else {
                        palette.trigger_foreground_disabled
                    }),
                    open,
                )
            }
        });
        self.chevron_draws
            .bind_cell(self.dropdown.trigger.enabled_state(), {
                let palette = self.palette.clone();
                let open = self.dropdown.show.clone();
                move |enabled| {
                    let palette = palette.get_val();
                    dropdown_chevron_draws(
                        Brush::Solid(if enabled {
                            palette.trigger_icon
                        } else {
                            palette.trigger_foreground_disabled
                        }),
                        open.get_val(),
                    )
                }
            });
    }
}

impl<Row> ElementSetup for Select<Row>
where
    Row: Widget + ElementSetup + StyleExt + 'static,
{
    type StyleArgs<'a> = SelectStyle;
    type ThemeArgs<'a> = SelectPalette;
    type ModelArgs<'a> = SelectModel<'a>;
    type EventArgs<'a> = SelectEvents<'a, Row>;

    fn setup_styles(
        self: &mut Box<Self>,
        style: Self::StyleArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.dropdown.trigger.setup_styles(())?;
        self.dropdown
            .trigger
            .focus_ring_style(FocusRingStyle::default().radius(style.trigger_border_radius));
        self.dropdown
            .trigger
            .bg
            .width(px(style.width))
            .height(px(style.trigger_height))
            .flex_direction(flex_row())
            .align_items(align_center())
            .gap(px(style.trigger_gap))
            .pad_left(px(style.trigger_horizontal_padding))
            .pad_right(px(style.trigger_horizontal_padding))
            .border_widths(BorderWidths::all(style.trigger_border_width))
            .border_radius(BorderRadius::all(style.trigger_border_radius));
        self.dropdown
            .trigger
            .label
            .flex_grow(1.0)
            .font_size(style.trigger_font_size)
            .align(TextAlign::Left);
        self.dropdown
            .trigger
            .icon
            .width(px(style.trigger_icon_size))
            .height(px(style.trigger_icon_size))
            .view_box(KurboRect::new(0.0, 0.0, 16.0, 16.0));

        let mut row = style.row;
        // The row already fills the list's live content width. Retaining an authored pixel minimum
        // makes a later responsive panel contraction overflow and clip the trailing rounded edge.
        row.min_width = 0.0;
        self.standard_row_style = row;
        self.surface_shadow = style.shadow;
        self.dropdown.setup_styles(DropdownStyleArgs {
            max_height: style.max_height,
            scroll_bar: style.scroll_bar,
        })?;
        self.dropdown
            .bg
            .width(px(style.width))
            .pad_2sides(px(style.panel_padding), px(style.panel_padding))
            .border_widths(BorderWidths::all(style.panel_border_width))
            .border_radius(BorderRadius::all(style.panel_border_radius));
        self.dropdown.list_mut().width(pct(100.0));
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        if let Some(selected) = model.selected {
            self.selected = selected.clone();
        }
        self.placeholder.set(model.placeholder.to_string());
        self.display_label.set(self.placeholder.get_ref().clone());
        let display_label = self.display_label.clone();
        let bind_label = move |output: &Derived<String>| {
            output.clear_bindings();
            output.bind_state(display_label.as_state(), |value| value.clone());
        };
        let mut trigger_model =
            DropdownButtonModel::new(&bind_label, self.chevron_draws.as_state());
        if let Some(enabled) = model.enabled {
            trigger_model = trigger_model.enabled(enabled);
        }
        self.dropdown.trigger.setup_composite_model(trigger_model);
        self.dropdown
            .trigger
            .semantic_role(SemanticRole::ComboBox)
            .semantic_value(&self.semantic_value)
            .semantic_expandable(&self.dropdown.show);
        self.dropdown.bg.semantic_role(SemanticRole::ListBox);

        let open = self.dropdown.show.clone();
        self.enabled_watch = self.dropdown.trigger.enabled_state().watch(move |enabled| {
            if !enabled {
                open.set(false);
            }
        });
        Ok(())
    }

    fn setup_theme(
        self: &mut Box<Self>,
        palette: Self::ThemeArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.palette.clear_bindings();
        self.palette.set(palette);
        self.bind_palette_outputs();
        self.dropdown.trigger.setup_theme(())?;
        self.dropdown
            .trigger
            .bg
            .color(&self.trigger_background)
            .border_color(&self.trigger_border);
        self.dropdown.trigger.label.color(&self.trigger_foreground);
        self.dropdown
            .bg
            .color(&self.surface_color)
            .border_color(&self.surface_border_color)
            .shadow(self.surface_shadow, &self.surface_shadow_color);
        self.dropdown
            .bind_scroll_bar_color(self.scrollbar_thumb_color.as_state());
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        events: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        interaction::wire_select_events(self, ctx, events)
    }
}

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod tests {
    use gfx_ui::testing::with_build_context;

    use super::*;

    #[test]
    fn disabled_controller_cannot_reopen_the_popup() {
        let open = StateCell::new(true);
        let enabled = StateCell::new(false);
        let controller = SelectController {
            open: open.clone(),
            enabled: enabled.clone(),
            highlighted: StateCell::new(None),
            selected: StateCell::new(Some(2)),
        };

        controller.close();
        controller.open();
        assert!(!controller.is_open());

        enabled.set(true);
        controller.open();
        assert!(controller.is_open());
        assert_eq!(controller.highlighted_index(), Some(2));
    }

    #[test]
    fn default_model_is_unbound_and_has_product_facing_placeholder() {
        let model = SelectModel::default();
        assert!(model.selected.is_none());
        assert!(model.enabled.is_none());
        assert!(!model.placeholder.is_empty());
    }

    #[test]
    fn default_scrollbar_geometry_forms_a_rounded_thumb() {
        let style = SelectStyle::default();
        assert!(style.scroll_bar.resting_thickness > 0.0);
        assert!(style.scroll_bar.min_thumb >= style.scroll_bar.resting_thickness);
        assert_eq!(
            style.scroll_bar.border_radius,
            style.scroll_bar.resting_thickness / 2.0
        );
    }

    #[test]
    fn standard_rows_follow_a_runtime_panel_width_instead_of_freezing_the_authored_width() {
        with_build_context(|context| {
            let mut select = Select::<SelectRow>::build(context).unwrap();
            select
                .setup_styles(SelectStyle {
                    width: 164.0,
                    panel_padding: 4.0,
                    panel_border_width: 1.0,
                    ..SelectStyle::default()
                })
                .unwrap();

            assert_eq!(select.standard_row_style.min_width, 0.0);
        });
    }
}

#[cfg(test)]
#[derive(Clone)]
pub struct SelectController {
    open: StateCell<bool>,
    enabled: StateCell<bool>,
    highlighted: StateCell<Option<usize>>,
    selected: StateCell<Option<usize>>,
}

#[cfg(test)]
impl SelectController {
    pub fn open(&self) {
        if self.enabled.get_val() {
            self.highlighted.set(self.selected.get_val());
            self.open.set(true);
        }
    }

    pub fn close(&self) {
        self.open.set(false);
    }

    pub fn is_open(&self) -> bool {
        self.open.get_val()
    }

    pub fn highlighted_index(&self) -> Option<usize> {
        self.highlighted.get_val()
    }
}
