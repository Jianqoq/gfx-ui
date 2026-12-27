//! A physical viewport root must escape its logical owner's scene basis as well as its layout.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    hit_test::result::BoxHitTestResult,
    layout::StyleExt,
    lib::peniko::kurbo::Affine,
    macros::component,
    prelude::*,
    testing::{settled_semantic_snapshot, with_build_context},
};

#[component(hierarchy:root { owner { surface { target } } })]
struct Host {
    #[child]
    root: Rect,
    #[child]
    #[view_transform]
    owner: Rect,
    #[child]
    #[portal]
    #[view_transform]
    surface: Rect,
    #[child]
    target: Rect,
}
#[test]
fn physical_root_scene_escapes_owner_origin_and_singular_view_transform() {
    with_build_context(|ctx| {
        let mut host = Host::build(ctx).unwrap();
        host.root.width(px(300.)).height(px(200.));
        host.owner
            .position(absolute())
            .inset_left(px(35.))
            .inset_top(px(45.))
            .width(px(80.))
            .height(px(60.))
            .clip_children(true);
        host.surface
            .position(absolute())
            .width(px(60.))
            .height(px(30.));
        host.target
            .width(px(20.))
            .height(px(10.))
            .automation_id("physical-target");
        host.target.interaction_handle().set_focus_target(true);
        ctx.set_window_layout_root(host.surface.as_ref(), true)
            .unwrap();
        let own = Affine::translate((11., 7.));
        host.surface.translate(own);
        for inherited in [
            Affine::IDENTITY,
            Affine::translate((17., 23.)) * Affine::rotate(0.4) * Affine::scale(1.5),
            Affine::scale_non_uniform(0., 1.),
        ] {
            host.owner.translate(inherited);
            let snapshot = settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
            assert_eq!(host.surface.get_base().world_transform(), own);
            assert_eq!(host.target.get_base().world_transform(), own);
            assert_eq!(
                ctx.tree.parent(host.surface.id()).unwrap(),
                Some(host.owner.id())
            );
            let bounds = snapshot
                .unique_node_by_automation_id("physical-target")
                .unwrap()
                .bounds;
            assert_eq!(
                (bounds.x, bounds.y, bounds.width, bounds.height),
                (11., 7., 20., 10.)
            );
            assert!(
                snapshot
                    .unique_node_by_automation_id("physical-target")
                    .unwrap()
                    .focusable
            );
            let mut hit = BoxHitTestResult::default();
            assert!(host.hit_test_portals(&mut hit, (16., 12.)).unwrap());
            assert_eq!(hit.entries().first().unwrap().target, host.target.id());
            for id in [host.surface.id(), host.owner.id(), host.id()] {
                assert!(
                    hit.entries().iter().any(|entry| entry.target == id),
                    "physical scene projection lost logical event ancestry"
                );
            }
        }
    });
}

#[test]
fn toggling_physical_membership_restores_owner_space_without_replacing_widgets() {
    with_build_context(|ctx| {
        let mut host = Host::build(ctx).unwrap();
        host.root.width(px(300.)).height(px(200.));
        host.owner
            .position(absolute())
            .inset_left(px(35.))
            .inset_top(px(45.))
            .width(px(80.))
            .height(px(60.));
        host.surface
            .position(absolute())
            .width(px(60.))
            .height(px(30.))
            .translate(Affine::translate((11., 7.)));
        host.target.width(px(20.)).height(px(10.));
        let id = host.surface.id();
        for physical in [false, true, false, true] {
            ctx.set_window_layout_root(host.surface.as_ref(), physical)
                .unwrap();
            settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
            assert_eq!(host.surface.id(), id);
            assert_eq!(
                host.surface.get_base().get_global_pos(),
                if physical { (11., 7.) } else { (46., 52.) }
            );
        }
    });
}

#[test]
fn css_hidden_logical_owner_keeps_physical_geometry_but_native_visibility_still_hides_it() {
    with_build_context(|ctx| {
        let mut host = Host::build(ctx).unwrap();
        host.root.width(px(300.)).height(px(200.));
        host.owner
            .width(px(80.))
            .height(px(60.))
            .display(gfx_ui::lib::taffy::Display::None)
            .automation_id("logical-owner");
        host.surface
            .position(absolute())
            .width(px(60.))
            .height(px(30.))
            .translate(Affine::translate((11., 7.)));
        host.target
            .width(px(20.))
            .height(px(10.))
            .automation_id("physical-target");
        host.target.interaction_handle().set_focus_target(true);
        ctx.set_window_layout_root(host.surface.as_ref(), true)
            .unwrap();
        let snapshot = settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        let target = snapshot
            .unique_node_by_automation_id("physical-target")
            .unwrap();
        assert_eq!(
            (target.bounds.x, target.bounds.y, target.bounds.height),
            (11., 7., 10.)
        );
        let mut hit = BoxHitTestResult::default();
        assert!(host.hit_test_portals(&mut hit, (16., 12.)).unwrap());
        host.owner.visible(false);
        let snapshot = settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        assert!(
            !snapshot
                .nodes
                .iter()
                .any(
                    |node| node.automation_id.as_deref() == Some("physical-target")
                        && node.bounds.height > 0.
                )
        );
        assert!(
            !host
                .hit_test_portals(&mut BoxHitTestResult::default(), (16., 12.))
                .unwrap()
        );
    });
}

use gfx_ui::motion::{Motion, MotionProps, visual};

#[component(hierarchy:root { target })]
struct AliasedContent {
    #[child]
    root: Rect,
    #[child]
    target: Rect,
}
#[component(hierarchy:root { owner { surface } })]
struct AnimatedHost {
    #[child]
    root: Rect,
    #[child]
    #[view_transform]
    owner: Rect,
    #[child]
    #[portal]
    surface: Motion<AliasedContent>,
}
#[test]
fn a_root_alias_retains_its_own_motion_and_passes_it_to_external_children_once() {
    with_build_context(|ctx| {
        let mut host = AnimatedHost::build(ctx).unwrap();
        host.root.width(px(300.)).height(px(200.));
        host.owner
            .position(absolute())
            .inset_left(px(35.))
            .inset_top(px(45.))
            .width(px(80.))
            .height(px(60.))
            .translate(Affine::scale(0.));
        host.surface
            .view
            .root
            .position(absolute())
            .width(px(60.))
            .height(px(30.));
        host.surface.view.target.width(px(20.)).height(px(10.));
        host.surface
            .configure_motion(ctx, MotionProps::new().initial(visual().x(11.).y(7.)))
            .unwrap();
        ctx.set_window_layout_root(host.surface.as_ref(), true)
            .unwrap();
        settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        assert_eq!(
            host.surface.get_base().world_transform(),
            Affine::translate((11., 7.))
        );
        assert_eq!(
            host.surface.view.target.get_base().world_transform(),
            Affine::translate((11., 7.))
        );
    });
}

#[test]
fn a_direct_motion_root_enters_window_space_before_applying_its_own_values() {
    with_build_context(|ctx| {
        let mut root = Motion::<Rect>::build(ctx).unwrap();
        root.view.width(px(60.)).height(px(30.));
        root.configure_motion(ctx, MotionProps::new().initial(visual().x(11.).y(7.)))
            .unwrap();
        ctx.set_window_layout_root(root.as_ref(), true).unwrap();
        settled_semantic_snapshot(root.as_mut(), ctx, (300., 200.)).unwrap();
        assert_eq!(
            root.get_base().world_transform(),
            Affine::translate((11., 7.))
        );
    });
}

#[component(hierarchy:root { owner { surface { nested { target } } } })]
struct NestedHost {
    #[child]
    root: Rect,
    #[child]
    #[view_transform]
    owner: Rect,
    #[child]
    #[portal]
    #[view_transform]
    surface: Rect,
    #[child]
    #[portal]
    #[view_transform]
    nested: Rect,
    #[child]
    target: Rect,
}
#[test]
fn nested_window_roots_escape_each_other_but_keep_their_own_transforms() {
    with_build_context(|ctx| {
        let mut host = NestedHost::build(ctx).unwrap();
        host.root.width(px(300.)).height(px(200.));
        host.owner
            .width(px(80.))
            .height(px(60.))
            .translate(Affine::scale(0.));
        host.surface
            .position(absolute())
            .width(px(60.))
            .height(px(30.))
            .translate(Affine::translate((11., 7.)) * Affine::scale(0.));
        host.nested
            .position(absolute())
            .width(px(40.))
            .height(px(20.))
            .translate(Affine::translate((17., 23.)));
        host.target.width(px(20.)).height(px(10.));
        ctx.set_window_layout_root(host.surface.as_ref(), true)
            .unwrap();
        ctx.set_window_layout_root(host.nested.as_ref(), true)
            .unwrap();
        settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        assert!(
            !host
                .surface
                .get_base()
                .has_presentation_area(host.surface.id())
                .unwrap()
        );
        assert_eq!(
            host.nested.get_base().world_transform(),
            Affine::translate((17., 23.))
        );
        assert_eq!(
            host.target.get_base().world_transform(),
            Affine::translate((17., 23.))
        );
        assert!(
            host.hit_test_portals(&mut BoxHitTestResult::default(), (20., 27.))
                .unwrap()
        );
    });
}

#[test]
fn a_dynamic_motion_root_has_independent_geometry_and_retires_on_removal() {
    use gfx_ui::{elements::DynChildren, testing::layout_node_count};
    use std::{cell::Cell, rc::Rc};
    with_build_context(|ctx| {
        let mut host = DynChildren::build(ctx).unwrap();
        host.width(px(80.)).height(px(60.));
        host.surface_mut().translate(Affine::translate((35., 45.)));
        let nodes = layout_node_count(ctx);
        let native = Rc::new(Cell::new(None));
        let allocated = native.clone();
        let (child, _) = host
            .handle()
            .push_with::<Motion<Rect>, _>(move |child, ctx| {
                child
                    .view
                    .width(px(60.))
                    .height(px(30.))
                    .automation_id("runtime-window-root");
                child.configure_motion(ctx, MotionProps::new().initial(visual().x(11.).y(7.)))?;
                ctx.set_window_layout_root(child.as_ref(), true)?;
                allocated.set(Some(child.id()));
                Ok(())
            })
            .unwrap();
        let snapshot = settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        let bounds = snapshot
            .unique_node_by_automation_id("runtime-window-root")
            .unwrap()
            .bounds;
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (11., 7., 60., 30.)
        );
        assert!(ctx.tree.is_window_layout_root(native.get().unwrap()));
        host.handle().remove(child).unwrap();
        let snapshot = settled_semantic_snapshot(host.as_mut(), ctx, (300., 200.)).unwrap();
        assert!(
            !snapshot
                .nodes
                .iter()
                .any(|node| node.automation_id.as_deref() == Some("runtime-window-root"))
        );
        assert!(!ctx.tree.is_window_layout_root(native.get().unwrap()));
        assert_eq!(layout_node_count(ctx), nodes);
    });
}
