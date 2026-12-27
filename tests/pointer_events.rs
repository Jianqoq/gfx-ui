//! Pointer targeting must remain independent of keyboard availability.
use gfx_ui::{
    build::Widget,
    elements::{DynChildren, Rect},
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    prelude::*,
    testing::{semantic_snapshot, with_build_context},
};
#[test]
fn disabled_dynamic_roots_do_not_reenable_their_children_for_pointer_hits() {
    with_build_context(|ctx| {
        let mut root = DynChildren::build(ctx).unwrap();
        root.width(px(100.)).height(px(100.));
        root.handle()
            .push_with::<Rect, _>(|child, ctx| {
                child.width(px(40.)).height(px(40.));
                child.on_activated(ctx, |_| Ok(()));
                Ok(())
            })
            .unwrap();
        for _ in 0..4 {
            semantic_snapshot(root.as_mut(), ctx, (100., 100.)).unwrap();
        }
        let mut hits = BoxHitTestResult::new();
        assert!(root.hit_test(&mut hits, (20., 20.), None).unwrap());
        root.set_enabled(false);
        let mut hits = BoxHitTestResult::new();
        assert!(
            !root.hit_test(&mut hits, (20., 20.), None).unwrap(),
            "A disabled root still targets its native child"
        );
        assert!(hits.is_empty());
    });
}

use gfx_ui::{ids::ElementId, interaction::PointerEvents, macros::component};
#[component(hierarchy:root {below group {plain auto}})]
struct Static {
    #[child]
    root: Rect,
    #[child]
    below: Rect,
    #[child]
    group: Rect,
    #[child]
    plain: Rect,
    #[child]
    auto: Rect,
}
fn target(widget: &impl Widget, point: (f32, f32)) -> Option<ElementId> {
    let mut hits = BoxHitTestResult::new();
    let found = widget.hit_test(&mut hits, point, None).unwrap();
    if found {
        Some(hits.entries()[0].target)
    } else {
        assert!(hits.is_empty());
        None
    }
}
fn overlay(widget: &mut impl StyleExt) {
    widget
        .position(absolute())
        .inset_left(px(0.))
        .inset_top(px(0.))
        .width(px(60.))
        .height(px(60.));
}
#[test]
fn static_none_preserves_focus_and_auto_descendants_with_bubbling_ancestry() {
    with_build_context(|ctx| {
        let mut scene = Static::build(ctx).unwrap();
        scene.root.width(px(100.)).height(px(100.));
        overlay(scene.below.as_mut());
        overlay(scene.group.as_mut());
        overlay(scene.plain.as_mut());
        overlay(scene.auto.as_mut());
        scene.group.set_pointer_events(PointerEvents::None);
        scene.plain.on_activated(ctx, |_| Ok(()));
        scene.auto.on_activated(ctx, |_| Ok(()));
        scene.plain.automation_id("plain");
        scene.auto.automation_id("auto");
        let snapshot = semantic_snapshot(scene.as_mut(), ctx, (100., 100.)).unwrap();
        for name in ["plain", "auto"] {
            let n = snapshot.unique_node_by_automation_id(name).unwrap();
            assert!(!n.disabled && n.focusable && n.invokable);
        }
        assert_eq!(target(scene.as_ref(), (20., 20.)), Some(scene.below.id()));
        scene.auto.set_pointer_events(PointerEvents::Auto);
        let mut hits = BoxHitTestResult::new();
        assert!(scene.hit_test(&mut hits, (20., 20.), None).unwrap());
        assert_eq!(hits.entries()[0].target, scene.auto.id());
        assert!(
            hits.entries()
                .iter()
                .any(|entry| entry.target == scene.group.id()),
            "Pointer-inert ancestors must remain in the event path of an Auto child"
        );
        scene.group.set_enabled(false);
        assert_eq!(
            target(scene.as_ref(), (20., 20.)),
            Some(scene.below.id()),
            "Auto does not override actual root disability"
        );
        scene.group.set_enabled(true);
        scene.auto.set_pointer_events(PointerEvents::Inherit);
        assert_eq!(target(scene.as_ref(), (20., 20.)), Some(scene.below.id()));
    });
}
#[test]
fn direct_leaf_none_and_auto_resolve_without_changing_semantic_capabilities() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.width(px(40.)).height(px(40.));
        rect.on_activated(ctx, |_| Ok(()));
        rect.automation_id("leaf");
        rect.set_pointer_events(PointerEvents::None);
        let snapshot = semantic_snapshot(rect.as_mut(), ctx, (50., 50.)).unwrap();
        let n = snapshot.unique_node_by_automation_id("leaf").unwrap();
        assert!(!n.disabled && n.focusable && n.invokable);
        assert_eq!(target(rect.as_ref(), (20., 20.)), None);
        rect.set_pointer_events(PointerEvents::Auto);
        let mut hits = BoxHitTestResult::new();
        assert!(
            hits.with_pointer_events(PointerEvents::None, |hits| rect.hit_test(
                hits,
                (20., 20.),
                None
            ))
            .unwrap()
        );
        rect.set_enabled(false);
        assert_eq!(target(rect.as_ref(), (20., 20.)), None);
        rect.set_enabled(true);
        rect.visible(false);
        assert_eq!(target(rect.as_ref(), (20., 20.)), None);
    });
}
#[test]
fn runtime_children_inherit_and_override_pointer_policy_without_losing_identity() {
    use gfx_ui::var::StateCell;
    with_build_context(|ctx| {
        let mut root = DynChildren::build(ctx).unwrap();
        root.width(px(100.)).height(px(100.));
        root.set_pointer_events(PointerEvents::None);
        let id = StateCell::new(None);
        let handle = std::rc::Rc::new(std::cell::RefCell::new(None));
        let output = id.clone();
        let output_handle = handle.clone();
        root.handle()
            .push_with::<Rect, _>(move |child, ctx| {
                overlay(child.as_mut());
                child.set_pointer_events(PointerEvents::Auto);
                child.on_activated(ctx, |_| Ok(()));
                child.automation_id("runtime");
                output.set(Some(child.id()));
                *output_handle.borrow_mut() = Some(child.interaction_handle());
                Ok(())
            })
            .unwrap();
        for _ in 0..4 {
            semantic_snapshot(root.as_mut(), ctx, (100., 100.)).unwrap();
        }
        assert_eq!(target(root.as_ref(), (20., 20.)), id.get_val());
        handle
            .borrow()
            .as_ref()
            .unwrap()
            .set_pointer_events(PointerEvents::Inherit);
        assert_eq!(target(root.as_ref(), (20., 20.)), None);
        handle
            .borrow()
            .as_ref()
            .unwrap()
            .set_pointer_events(PointerEvents::Auto);
        assert_eq!(target(root.as_ref(), (20., 20.)), id.get_val());
        let snapshot = semantic_snapshot(root.as_mut(), ctx, (100., 100.)).unwrap();
        let node = snapshot.unique_node_by_automation_id("runtime").unwrap();
        assert!(!node.disabled && node.focusable && node.invokable);
        root.set_enabled(false);
        assert_eq!(target(root.as_ref(), (20., 20.)), None);
    });
}
#[component(hierarchy:root {surface {button}})]
struct Portal {
    #[child]
    root: Rect,
    #[child]
    #[portal]
    surface: Rect,
    #[child]
    button: Rect,
}
#[test]
fn physical_portals_reset_pointer_inheritance_but_keep_their_own_policy() {
    with_build_context(|ctx| {
        let mut scene = Portal::build(ctx).unwrap();
        scene.root.width(px(100.)).height(px(100.));
        scene.root.set_pointer_events(PointerEvents::None);
        overlay(scene.surface.as_mut());
        overlay(scene.button.as_mut());
        semantic_snapshot(scene.as_mut(), ctx, (100., 100.)).unwrap();
        let mut hits = BoxHitTestResult::new();
        assert!(
            hits.with_pointer_events(PointerEvents::None, |hits| scene
                .hit_test_portals(hits, (20., 20.)))
                .unwrap()
        );
        assert_eq!(hits.entries()[0].target, scene.button.id());
        scene.surface.set_pointer_events(PointerEvents::None);
        let mut hits = BoxHitTestResult::new();
        assert!(!scene.hit_test_portals(&mut hits, (20., 20.)).unwrap());
        assert!(hits.is_empty());
        scene.button.set_pointer_events(PointerEvents::Auto);
        let mut hits = BoxHitTestResult::new();
        assert!(scene.hit_test_portals(&mut hits, (20., 20.)).unwrap());
        assert_eq!(hits.entries()[0].target, scene.button.id());
    });
}
#[test]
fn pointer_scope_errors_restore_the_sibling_inheritance_domain() {
    let mut hits = BoxHitTestResult::new();
    let result: anyhow::Result<()> = hits.with_pointer_events(PointerEvents::None, |hits| {
        assert!(!hits.pointer_events_allow(PointerEvents::Inherit));
        hits.with_pointer_events(PointerEvents::Auto, |hits| {
            assert!(hits.pointer_events_allow(PointerEvents::Inherit));
        });
        assert!(!hits.pointer_events_allow(PointerEvents::Inherit));
        Err(anyhow::anyhow!("intentional hit failure"))
    });
    assert!(result.is_err());
    assert!(hits.pointer_events_allow(PointerEvents::Inherit));
    let cloned = hits.clone();
    assert!(cloned.pointer_events_allow(PointerEvents::Inherit));
}
#[test]
fn retained_pointer_handles_request_only_actual_changes_and_preserve_other_flags() {
    with_build_context(|ctx| {
        let mut rect = Rect::build(ctx).unwrap();
        rect.on_activated(ctx, |_| Ok(()));
        let handle = rect.interaction_handle();
        let redraw = rect.get_base().get_redraw_signal();
        let generation = ctx.tree.structure_generation();
        redraw.set(false);
        handle.set_pointer_events(PointerEvents::Inherit);
        assert!(!redraw.get());
        handle.set_pointer_events(PointerEvents::None);
        assert!(redraw.get());
        assert!(handle.is_enabled());
        assert_eq!(handle.pointer_events(), PointerEvents::None);
        assert_eq!(rect.pointer_events(), PointerEvents::None);
        redraw.set(false);
        handle.set_pointer_events(PointerEvents::None);
        assert!(!redraw.get());
        assert_eq!(ctx.tree.structure_generation(), generation);
        handle.set_enabled(false);
        handle.set_pointer_events(PointerEvents::Auto);
        assert!(!handle.is_enabled());
        assert_eq!(handle.pointer_events(), PointerEvents::Auto);
    });
}

#[component(hierarchy:root {external})]
struct Alias {
    #[child]
    root: Static,
    #[child]
    external: Rect,
}
#[test]
fn aliased_roots_share_policy_with_external_static_children() {
    with_build_context(|ctx| {
        let mut scene = Alias::build(ctx).unwrap();
        scene.root.root.width(px(100.)).height(px(100.));
        scene.root.set_pointer_events(PointerEvents::None);
        overlay(scene.root.below.as_mut());
        overlay(scene.root.group.as_mut());
        overlay(scene.root.plain.as_mut());
        overlay(scene.root.auto.as_mut());
        overlay(scene.external.as_mut());
        scene.external.set_pointer_events(PointerEvents::Auto);
        semantic_snapshot(scene.as_mut(), ctx, (100., 100.)).unwrap();
        assert_eq!(
            target(scene.as_ref(), (20., 20.)),
            Some(scene.external.id())
        );
        scene.external.set_pointer_events(PointerEvents::Inherit);
        assert_eq!(target(scene.as_ref(), (20., 20.)), None);
        scene.root.auto.set_pointer_events(PointerEvents::Auto);
        assert_eq!(
            target(scene.as_ref(), (20., 20.)),
            Some(scene.root.auto.id())
        );
    });
}
#[test]
fn pointer_overrides_do_not_bypass_an_actual_clip() {
    with_build_context(|ctx| {
        let mut scene = Static::build(ctx).unwrap();
        scene.root.width(px(100.)).height(px(100.));
        overlay(scene.below.as_mut());
        overlay(scene.group.as_mut());
        overlay(scene.plain.as_mut());
        overlay(scene.auto.as_mut());
        scene
            .group
            .width(px(20.))
            .height(px(20.))
            .clip_children(true);
        scene.group.set_pointer_events(PointerEvents::None);
        scene.auto.set_pointer_events(PointerEvents::Auto);
        semantic_snapshot(scene.as_mut(), ctx, (100., 100.)).unwrap();
        assert_eq!(target(scene.as_ref(), (10., 10.)), Some(scene.auto.id()));
        assert_eq!(target(scene.as_ref(), (40., 40.)), Some(scene.below.id()));
    });
}
