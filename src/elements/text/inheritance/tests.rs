//! Real Text resolution, layout dirtiness, dynamic ownership and authored-property precedence.
#[path = "align_tests.rs"]
mod align_tests;
#[path = "line_height_tests.rs"]
mod line_height_tests;
use super::*;
use crate::{
    elements::Rect,
    lib::taffy::AvailableSpace,
    testing::with_build_context,
    var::{State, StateCell},
};
fn frame(text: &mut Text, ctx: &mut BuildContext) {
    text.before_compute_layout(ctx, true).unwrap();
    ctx.tree
        .compute_layout(
            text.id(),
            taffy::Size {
                width: AvailableSpace::MaxContent,
                height: AvailableSpace::MaxContent,
            },
        )
        .unwrap();
}
fn style(size: f32, height: f32) -> State<TextStyle> {
    State::new(TextStyle {
        font_size: Some(size),
        line_height: Some(height.into()),
        ..Default::default()
    })
}
#[test]
fn nested_defaults_merge_per_property_and_track_live_sources() {
    with_build_context(|ctx| {
        let outer = Rect::build(ctx).unwrap();
        let inner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        text.text("Inherited text".to_owned());
        ctx.tree.add_child(outer.id(), inner.id()).unwrap();
        ctx.tree.add_child(inner.id(), text.id()).unwrap();
        let a = style(14.0, 20.0);
        a.update(|s| {
            s.family = Some(Family::Monospace);
            s.weight = Some(TextWeight::MEDIUM);
            s.color = Some(Brush::Solid(Color::BLACK));
        });
        let b = State::new(TextStyle {
            line_height: Some(25.0.into()),
            ..Default::default()
        });
        ctx.provide_text_style(outer.id(), &a).unwrap();
        ctx.provide_text_style(inner.id(), &b).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 14.0);
        assert_eq!(text.get_line_height(), 25.0);
        assert_eq!(text.props.attr.family, Family::Monospace);
        assert_eq!(text.props.attr.weight.get(), TextWeight::MEDIUM);
        assert_eq!(*text.props.attr.color.get(), Brush::Solid(Color::BLACK));
        a.update(|s| s.font_size = Some(18.0));
        b.update(|s| s.line_height = None);
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 18.0);
        assert_eq!(text.get_line_height(), 20.0);
    });
}
#[test]
fn authored_values_including_default_values_override_inherited_updates_until_cleared() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let defaults = style(14.0, 20.0);
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        let explicit = StateCell::new(16.0);
        text.font_size(&explicit)
            .line_height(24.0)
            .family(Family::Serif)
            .weight(TextWeight::BOLD)
            .color(Color::WHITE);
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 16.0);
        assert_eq!(text.get_line_height(), 24.0);
        defaults.update(|s| {
            s.font_size = Some(12.0);
            s.line_height = Some(18.0.into());
            s.family = Some(Family::Monospace);
            s.weight = Some(TextWeight::MEDIUM);
            s.color = Some(Brush::Solid(Color::BLACK));
        });
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 16.0);
        assert_eq!(text.props.attr.family, Family::Serif);
        assert_eq!(text.props.attr.weight.get(), TextWeight::BOLD);
        explicit.set(17.0);
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 17.0);
        text.inherit_text_style();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 12.0);
        assert_eq!(text.get_line_height(), 18.0);
        assert_eq!(text.props.attr.family, Family::Monospace);
        assert_eq!(*text.props.attr.color.get(), Brush::Solid(Color::BLACK));
        explicit.set(30.0);
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 12.0);
    });
}
#[test]
fn color_only_and_unchanged_frames_preserve_text_measurement() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.text("A stable shaped paragraph".to_owned());
        let defaults = style(14.0, 20.0);
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        frame(&mut text, ctx);
        let size = ctx.tree.node(text.id()).unwrap().size();
        defaults.update(|s| s.color = Some(Brush::Solid(Color::BLACK)));
        text.before_compute_layout(ctx, true).unwrap();
        assert!(
            !ctx.tree.node(text.id()).unwrap().is_dirty(),
            "a paint-only change invalidated text measurement"
        );
        assert_eq!(ctx.tree.node(text.id()).unwrap().size(), size);
        assert_eq!(*text.props.attr.color.get(), Brush::Solid(Color::BLACK));
        text.before_compute_layout(ctx, true).unwrap();
        assert!(!ctx.tree.node(text.id()).unwrap().is_dirty());
        defaults.update(|s| s.font_size = Some(18.0));
        text.before_compute_layout(ctx, true).unwrap();
        assert!(ctx.tree.node(text.id()).unwrap().is_dirty());
    });
}
#[test]
fn reparenting_and_scope_rebinding_detach_obsolete_sources_and_restore_window_defaults() {
    with_build_context(|ctx| {
        let a = Rect::build(ctx).unwrap();
        let b = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(a.id(), text.id()).unwrap();
        let first = style(14.0, 20.0);
        let second = style(22.0, 30.0);
        ctx.provide_text_style(a.id(), &first).unwrap();
        ctx.provide_text_style(b.id(), &second).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 14.0);
        ctx.tree.remove_child(a.id(), text.id()).unwrap();
        ctx.tree.add_child(b.id(), text.id()).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 22.0);
        let replacement = style(19.0, 28.0);
        ctx.provide_text_style(b.id(), &replacement).unwrap();
        frame(&mut text, ctx);
        first.update(|s| s.font_size = Some(40.0));
        second.update(|s| s.font_size = Some(50.0));
        assert!(!text.props.base.is_dirty(Text::INHERITED_DIRTY));
        assert_eq!(text.get_font_size(), 19.0);
        ctx.tree.remove_child(b.id(), text.id()).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 16.0);
        assert_eq!(text.get_line_height(), 24.0);
        assert_eq!(text.props.attr.family, ctx.default_font);
    });
}
#[test]
fn removed_owner_and_retained_text_release_subscriptions_and_candidate_scopes() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let defaults = style(14.0, 20.0);
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        frame(&mut text, ctx);
        assert_eq!(
            text.inheritance
                .subscriptions
                .as_ref()
                .unwrap()
                .borrow()
                .len(),
            1
        );
        ctx.remove(text.id()).unwrap();
        assert!(
            text.inheritance
                .subscriptions
                .as_ref()
                .unwrap()
                .borrow()
                .is_empty()
        );
        text.props.base.remove_dirty(Text::INHERITED_DIRTY);
        defaults.update(|s| s.font_size = Some(25.0));
        assert!(!text.props.base.is_dirty(Text::INHERITED_DIRTY));
        ctx.remove(owner.id()).unwrap();
        assert!(!ctx.scene.text_styles.contains(owner.id()));
        assert!(ctx.provide_text_style(owner.id(), &defaults).is_err());
        let failed = ctx.construct(|ctx| -> crate::errors::Result<()> {
            let candidate = Rect::build(ctx)?;
            ctx.provide_text_style(candidate.id(), &defaults)?;
            Err(anyhow::anyhow!("reject style owner").into())
        });
        assert!(failed.is_err());
        assert!(!ctx.scene.text_styles.revision.get().has_scopes);
    });
}
#[test]
fn invalid_declarations_reject_rebinding_and_reactive_values_recover_without_old_fallback() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let defaults = style(14.0, 20.0);
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        frame(&mut text, ctx);
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                ctx.provide_text_style(owner.id(), &style(invalid, 20.0))
                    .is_err()
            );
        }
        defaults.update(|s| s.font_size = Some(15.0));
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 15.0);
        defaults.update(|s| s.line_height = Some(f32::NAN.into()));
        assert!(text.before_compute_layout(ctx, true).is_err());
        assert!(text.props.base.is_dirty(Text::INHERITED_DIRTY));
        defaults.update(|s| s.line_height = Some(21.0.into()));
        frame(&mut text, ctx);
        assert_eq!(text.get_line_height(), 21.0);
    });
}
#[test]
fn plain_text_without_providers_allocates_no_subscription_lease_and_keeps_existing_defaults() {
    with_build_context(|ctx| {
        let mut text = Text::build(ctx).unwrap();
        text.text("Unscoped native text".to_owned());
        frame(&mut text, ctx);
        assert!(text.inheritance.subscriptions.is_none());
        assert_eq!(text.get_font_size(), 16.0);
        assert_eq!(text.get_line_height(), 24.0);
        assert_eq!(text.props.attr.family, ctx.default_font);
    });
}

#[test]
fn feature_tracking_alignment_and_wrap_declarations_inherit_and_preserve_explicit_overrides() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let defaults = State::new(TextStyle {
            font_features: Some(FontFeatures::tabular_numbers()),
            letter_spacing: Some(-0.02),
            align: Some(TextAlign::Right),
            wrap: Some(TextWrap::None),
            ..Default::default()
        });
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        frame(&mut text, ctx);
        assert_eq!(
            text.props.attr.font_features,
            FontFeatures::tabular_numbers()
        );
        assert_eq!(text.props.attr.letter_spacing.get(), -0.02);
        assert_eq!(text.props.attr.align, Some(TextAlign::Right));
        assert_eq!(text.props.attr.wrap, TextWrap::None);
        text.font_features(FontFeatures::new())
            .letter_spacing(0.0)
            .align(TextAlign::Left)
            .wrap(TextWrap::Word);
        defaults.update(|s| {
            s.letter_spacing = Some(0.1);
            s.align = Some(TextAlign::Center);
            s.wrap = Some(TextWrap::Glyph);
        });
        frame(&mut text, ctx);
        assert_eq!(text.props.attr.font_features, FontFeatures::new());
        assert_eq!(text.props.attr.letter_spacing.get(), 0.0);
        assert_eq!(text.props.attr.align, Some(TextAlign::Left));
        assert_eq!(text.props.attr.wrap, TextWrap::Word);
        text.inherit_text_style();
        frame(&mut text, ctx);
        assert_eq!(
            text.props.attr.font_features,
            FontFeatures::tabular_numbers()
        );
        assert_eq!(text.props.attr.letter_spacing.get(), 0.1);
        assert_eq!(text.props.attr.align, Some(TextAlign::Center));
        assert_eq!(text.props.attr.wrap, TextWrap::Glyph);
    });
}
#[test]
fn inherited_style_changes_preserve_buffer_edits_and_scope_removal_restores_defaults() {
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        text.text("Property value".to_owned());
        let defaults = style(14.0, 20.0);
        ctx.provide_text_style(owner.id(), &defaults).unwrap();
        frame(&mut text, ctx);
        let attrs = text.props.attr.cosmic_attrs();
        text.get_buffer_mut().set_text(
            "Actual edited buffer",
            &attrs,
            cosmic_text::Shaping::Advanced,
            None,
        );
        text.mark_edited();
        defaults.update(|s| s.font_size = Some(18.0));
        frame(&mut text, ctx);
        assert_eq!(buffer_text(&text.get_buffer()), "Actual edited buffer");
        ctx.tree.remove_child(owner.id(), text.id()).unwrap();
        ctx.remove(owner.id()).unwrap();
        assert!(text.inheritance.registry_changed());
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 16.0);
        assert_eq!(text.get_line_height(), 24.0);
        assert_eq!(buffer_text(&text.get_buffer()), "Actual edited buffer");
        defaults.update(|s| s.font_size = Some(30.0));
        assert!(!text.props.base.is_dirty(Text::INHERITED_DIRTY));
    });
}

#[test]
fn owned_derived_defaults_live_with_the_provider_and_rebinding_releases_the_old_producer() {
    struct Resource(Rc<Cell<bool>>);
    impl Drop for Resource {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    with_build_context(|ctx| {
        let owner = Rect::build(ctx).unwrap();
        let mut text = Text::build(ctx).unwrap();
        ctx.tree.add_child(owner.id(), text.id()).unwrap();
        let size = StateCell::new(14.0);
        let input = size.clone();
        let released = Rc::new(Cell::new(false));
        let resource = Resource(released.clone());
        let source = crate::var::Derived::computed_eq([size.dependency()], move || {
            let _ = &resource;
            TextStyle {
                font_size: Some(input.get_val()),
                ..Default::default()
            }
        });
        ctx.provide_text_style(owner.id(), source).unwrap();
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 14.0);
        assert!(!released.get());
        size.set(19.0);
        frame(&mut text, ctx);
        assert_eq!(text.get_font_size(), 19.0);
        ctx.provide_text_style(
            owner.id(),
            TextStyle {
                font_size: Some(15.0),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            released.get(),
            "a replaced provider retained an obsolete application producer"
        );
        frame(&mut text, ctx);
        size.set(25.0);
        assert!(!text.props.base.is_dirty(Text::INHERITED_DIRTY));
        assert_eq!(text.get_font_size(), 15.0);
        let closed = Rc::new(Cell::new(false));
        let resource = Resource(closed.clone());
        let input = size.clone();
        ctx.provide_text_style(
            owner.id(),
            crate::var::Derived::computed_eq([size.dependency()], move || {
                let _ = &resource;
                TextStyle {
                    font_size: Some(input.get_val()),
                    ..Default::default()
                }
            }),
        )
        .unwrap();
        frame(&mut text, ctx);
        ctx.tree.remove_child(owner.id(), text.id()).unwrap();
        ctx.remove(owner.id()).unwrap();
        assert!(
            closed.get(),
            "a retained Text cache owned a removed provider's application producer"
        );
    });
}
#[test]
fn inherited_baseline_fit_changes_only_paint_and_explicit_text_wins() {
    use crate::{
        macros::component,
        testing::semantic_snapshot,
        text::TextBaselineFit::{ContentOrigin, LayoutThenDevice},
    };
    #[component(hierarchy:root {label})]
    struct Fixture {
        #[child]
        root: Rect,
        #[child]
        label: Text,
    }
    with_build_context(|ctx| {
        let mut view = Fixture::build(ctx).unwrap();
        view.label.text("Avatar".to_owned());
        semantic_snapshot(view.as_mut(), ctx, (200., 100.)).unwrap();
        let before = view
            .label
            .with_prepared_layout(|p| (p.revision(), p.content_to_window()))
            .unwrap();
        ctx.provide_text_style(
            view.root.id(),
            TextStyle {
                baseline_fit: Some(LayoutThenDevice),
                ..Default::default()
            },
        )
        .unwrap();
        semantic_snapshot(view.as_mut(), ctx, (200., 100.)).unwrap();
        assert_eq!(view.label.props.attr.baseline_fit, LayoutThenDevice);
        assert_eq!(
            view.label
                .with_prepared_layout(|p| (p.revision(), p.content_to_window())),
            Some(before)
        );
        view.label.baseline_fit(ContentOrigin);
        semantic_snapshot(view.as_mut(), ctx, (200., 100.)).unwrap();
        assert_eq!(view.label.props.attr.baseline_fit, ContentOrigin);
        view.label.inherit_text_style();
        semantic_snapshot(view.as_mut(), ctx, (200., 100.)).unwrap();
        assert_eq!(view.label.props.attr.baseline_fit, LayoutThenDevice);
    });
}
