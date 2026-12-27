use gfx_ui::{
    build::{BuildContext, ElementSetup, Widget},
    elements::{Icon, IconDrawList, Rect, Text},
    input::CursorIcon,
    layout::StyleExt,
    macros::component,
    prelude::px,
    semantics::SemanticRole,
    text::{TextOverflow, TextWrap},
    var::{Derived, State, StateCell},
};

use crate::devtools::widgets::{
    control::ControlAvailability,
    focus_ring::{FocusRingBinding, FocusRingStyle},
};

/// Default dropdown trigger: label on the left, chevron [`Icon`] on the right.
#[component(
    hierarchy: bg {
        label
        icon
        focus_ring
    },
    )]
pub struct DropdownButton {
    #[child]
    pub bg: Rect,
    #[child]
    pub label: Text,
    #[child]
    pub icon: Icon,
    #[child]
    pub focus_ring: Rect,

    #[default(Derived::new(String::new()))]
    pub current_label: Derived<String>,
    #[default(ControlAvailability::default())]
    availability: ControlAvailability,
    #[default(FocusRingBinding::default())]
    focus_ring_binding: FocusRingBinding,
}

/// Reactive label/icon model and optional availability for the default dropdown trigger.
pub struct DropdownButtonModel<'a> {
    pub bind_selected: &'a dyn Fn(&Derived<String>),
    pub draws: &'a State<IconDrawList>,
    pub enabled: Option<&'a StateCell<bool>>,
}

impl<'a> DropdownButtonModel<'a> {
    pub const fn new(
        bind_selected: &'a dyn Fn(&Derived<String>),
        draws: &'a State<IconDrawList>,
    ) -> Self {
        Self {
            bind_selected,
            draws,
            enabled: None,
        }
    }

    pub const fn enabled(mut self, enabled: &'a StateCell<bool>) -> Self {
        self.enabled = Some(enabled);
        self
    }
}

impl DropdownButton {
    pub(crate) fn enabled_state(&self) -> &StateCell<bool> {
        self.availability.state()
    }

    /// Initialize a trigger whose owning composite publishes its own stable name and value.
    pub(crate) fn setup_composite_model(&mut self, model: DropdownButtonModel<'_>) {
        self.apply_model(model, false);
    }

    pub fn focus_ring_style(&mut self, style: FocusRingStyle) -> &mut Self {
        self.focus_ring_binding
            .set_style(self.focus_ring.as_mut(), style);
        self
    }

    fn apply_model(&mut self, model: DropdownButtonModel<'_>, publish_label_semantics: bool) {
        self.current_label.clear_bindings();
        (model.bind_selected)(&self.current_label);
        self.bg.semantic_role(SemanticRole::ComboBox);
        if publish_label_semantics {
            self.bg
                .accessible_name(&self.current_label)
                .semantic_value(&self.current_label);
        }
        self.label.text(&self.current_label);
        self.icon.draws(model.draws);
        self.availability
            .bind(model.enabled, self.bg.interaction_handle());
        let enabled = self.availability.state().clone();
        self.focus_ring_binding
            .bind_enabled(self.focus_ring.as_mut(), &enabled);
    }
}

impl ElementSetup for DropdownButton {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = DropdownButtonModel<'a>;
    type EventArgs<'a> = ();

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        // A trigger's label owns the flexible space. Long copy may contract and clip, while the
        // trailing affordance must retain its authored size and inset instead of being squeezed
        // into an unreadable sliver by flex layout.
        self.label
            .min_width(px(0.0))
            .flex_grow(1.0)
            .flex_shrink(1.0);
        self.label.wrap(TextWrap::None);
        self.label.overflow(TextOverflow::Clip);
        self.icon.flex_shrink(0.0);
        Ok(())
    }

    fn setup_model(self: &mut Box<Self>, model: Self::ModelArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.apply_model(model, true);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.bg.cursor_icon(CursorIcon::Pointer);
        self.focus_ring_binding.attach(ctx, self.bg.as_mut());
        Ok(())
    }
}

#[cfg(test)]
fn set_label(output: &Derived<String>, label: &str) {
    // Static authored content needs no retained source subscription. Clearing first also makes
    // model reconfiguration detach a formerly reactive label.
    output.clear_bindings();
    output.set(label.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::icons::chevron::dropdown_chevron_draws;
    use gfx_ui::{
        Color,
        layout::StyleExt,
        prelude::{align_center, flex_row, px},
        rendering::backend::kurbo::Rect as KurboRect,
        testing::{semantic_snapshot, with_build_context},
    };

    #[test]
    fn model_opts_into_reactive_availability() {
        let bind = |_: &Derived<String>| {};
        let draws = State::new(IconDrawList::default());
        let enabled = StateCell::new(false);

        let default_model = DropdownButtonModel::new(&bind, &draws);
        assert!(default_model.enabled.is_none());

        let bound_model = DropdownButtonModel::new(&bind, &draws).enabled(&enabled);
        assert!(std::ptr::eq(
            bound_model.enabled.expect("enabled binding"),
            &enabled
        ));
    }

    // Static labels are assigned after clearing any previous reactive source, retaining no
    // stale subscription for the trigger lifetime.
    #[test]
    fn static_label_detaches_a_previous_source() {
        let source = State::new("Reactive".to_owned());
        let output = Derived::new(String::new());
        output.bind_state(&source, Clone::clone);

        set_label(&output, "Static");
        source.set("Stale".to_owned());

        assert_eq!(&*output.get(), "Static");
    }

    #[test]
    fn narrow_trigger_shrinks_the_label_without_clipping_its_fixed_icon() {
        with_build_context(|context| {
            let mut button = DropdownButton::build(context).unwrap();
            button.setup_styles(()).unwrap();
            button
                .bg
                .width(px(96.0))
                .height(px(32.0))
                .flex_direction(flex_row())
                .align_items(align_center())
                .gap(px(6.0))
                .pad_left(px(8.0))
                .pad_right(px(8.0));
            button
                .label
                .font_size(12.0)
                .line_height(16.0)
                .text("A deliberately long dropdown label".to_owned());
            button
                .icon
                .width(px(14.0))
                .height(px(14.0))
                .view_box(KurboRect::new(0.0, 0.0, 16.0, 16.0))
                .draws(dropdown_chevron_draws(Color::rgb(0, 0, 0), false));

            semantic_snapshot(button.as_mut(), context, (96.0, 32.0)).unwrap();

            let background = button.bg.get_base().world_bounds();
            let label = button.label.get_base().world_bounds();
            let icon = button.icon.get_base().world_bounds();
            let available_label_width = background.width() - 8.0 - 8.0 - 6.0 - 14.0;
            assert!(
                (icon.width() - 14.0).abs() <= f64::EPSILON
                    && (icon.height() - 14.0).abs() <= f64::EPSILON
                    && icon.x0 >= background.x0
                    && icon.x1 <= background.x1
                    && label.width() <= available_label_width
                    && label.x1 <= icon.x0 - 6.0,
                "narrow DropdownButton must shrink its label and preserve its fixed icon: trigger={background:?}, label={label:?}, icon={icon:?}, label capacity={available_label_width}px",
            );
        });
    }
}
