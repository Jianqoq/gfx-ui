//! A widget's numeric ID is only meaningful together with its actual native window.
use crate::{build::Widget, elements::Rect, macros::component, testing::with_build_context};

#[test]
fn widget_validation_rejects_a_foreign_window_even_when_its_node_id_collides() {
    with_build_context(|ctx| {
        let local = Rect::build(ctx).unwrap();
        assert!(ctx.validate_widget_owner(local.as_ref()).is_ok());
        let generation = ctx.tree.structure_generation();
        let redraw = local.get_base().get_redraw_signal();
        redraw.set(false);
        with_build_context(|other| {
            let foreign = Rect::build(other).unwrap();
            assert_eq!(
                local.id(),
                foreign.id(),
                "exercise actual per-window ID reuse"
            );
            assert!(ctx.validate_widget_owner(foreign.as_ref()).is_err());
            assert!(other.validate_widget_owner(local.as_ref()).is_err());
            assert!(other.validate_widget_owner(foreign.as_ref()).is_ok());
        });
        assert_eq!(ctx.tree.structure_generation(), generation);
        assert!(
            !redraw.get(),
            "validation must not dirty the accepted window"
        );
    });
}

#[test]
fn a_retained_widget_cannot_validate_after_native_owner_removal() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        ctx.remove(owner.id()).unwrap();
        assert!(ctx.validate_widget_owner(owner.as_ref()).is_err());
    });
}

#[component(hierarchy:root)]
struct Alias {
    #[child]
    root: Rect,
}
#[test]
fn a_generated_root_alias_keeps_the_real_window_identity() {
    with_build_context(|ctx| {
        let alias = Alias::build(ctx).unwrap();
        assert_eq!(alias.id(), alias.root.id());
        ctx.validate_widget_owner(alias.as_ref()).unwrap();
    });
}
