#![expect(
    clippy::non_minimal_cfg,
    reason = "Empty cfg predicates and nested cfg_attr intentionally test constructor field presence"
)]

use crate::{build::Widget, elements::Rect, macros::component, testing::with_build_context};

#[component(hierarchy: root)]
struct ConditionalState {
    #[child]
    root: Rect,
    #[cfg(all())]
    #[default(7)]
    enabled: usize,
    #[default(enabled + 1)]
    dependent: usize,
    #[cfg_attr(all(), doc = "A field document is not an initializer attribute.")]
    #[default(11)]
    documented: usize,
    #[cfg(any())]
    #[default(missing_initializer())]
    disabled: MissingType,
    #[cfg_attr(all(), cfg(any()))]
    #[default(other_missing_initializer())]
    conditionally_disabled: OtherMissingType,
    #[cfg_attr(all(), cfg_attr(all(), cfg(any()), doc = "disabled"), doc = "nested")]
    #[default(nested_missing_initializer())]
    nested_disabled: NestedMissingType,
}

#[test]
fn default_state_initialization_matches_field_presence_and_declaration_order() {
    with_build_context(|ctx| {
        let before = crate::testing::layout_node_count(ctx);
        let mut widget = ConditionalState::build(ctx).unwrap();
        assert_eq!(widget.enabled, 7);
        assert_eq!(widget.dependent, 8);
        assert_eq!(widget.documented, 11);
        assert_eq!(crate::testing::layout_node_count(ctx), before + 1);
        widget.drop_widget(ctx).unwrap();
        assert_eq!(crate::testing::layout_node_count(ctx), before);
    });
}
