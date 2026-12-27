use super::*;
use gfx_ui::{rendering::backend::kurbo::Point, testing::with_build_context};

#[derive(Default)]
struct RecordedScopeContext {
    activated: Vec<(ElementId, DismissScopeOptions)>,
    deactivated: Vec<ElementId>,
}

impl DismissScopeContext for RecordedScopeContext {
    fn activate_scope(&mut self, root: ElementId, options: DismissScopeOptions) {
        self.activated.push((root, options));
    }

    fn deactivate_scope(&mut self, root: ElementId) {
        self.deactivated.push(root);
    }
}

#[test]
fn portal_size_does_not_expand_ancestor_scroll_extent() {
    for attached in [false, true] {
        with_build_context(|ctx| {
            let mut host = Rect::build(ctx).unwrap();
            host.width(px(160.0)).height(px(32.0));
            let mut popover = Popover::<Rect, Rect>::build(ctx).unwrap();
            popover
                .setup_popover_styles(PopoverStyleArgs::default())
                .unwrap();
            popover
                .root
                .width(px(40.0))
                .height(px(24.0))
                .margin_left(px(100.0));
            popover.trigger.width(px(40.0)).height(px(24.0));
            popover.content.width(px(276.0)).height(px(298.0));
            if attached {
                popover.attach_panel_to_trigger(ctx).unwrap();
            }
            ctx.tree.set_children(host.id(), &[popover.id()]).unwrap();
            let mut closed = None;
            for open in [false, true, false, true] {
                if open {
                    popover.controller().open();
                } else {
                    popover.controller().close();
                }
                host.before_compute_layout(ctx, true).unwrap();
                popover.before_compute_layout(ctx, true).unwrap();
                ctx.compute_layout(host.id(), (160.0, 32.0)).unwrap();
                let extent = ctx.tree.content_size(host.id()).unwrap();
                assert_eq!(extent, *closed.get_or_insert(extent));
                if open {
                    let panel = ctx.tree.layout(popover.panel.id()).unwrap();
                    assert_eq!((panel.size.width, panel.size.height), (276.0, 298.0));
                }
            }
        });
    }
}

#[test]
fn controller_toggles_shared_open_state() {
    let open = StateCell::new(false);
    let controller = PopoverController {
        open: open.clone(),
        anchor: Rc::new(Cell::new(None)),
    };

    controller.open();
    assert!(controller.is_open());
    controller.toggle();
    assert!(!open.get_val());
    controller.close();
    assert!(!controller.is_open());
}

#[test]
fn resolved_placement_starts_at_the_configured_preference() {
    with_build_context(|context| {
        let mut popover = Popover::<Rect, Rect>::build(context).unwrap();
        popover
            .setup_popover_styles(PopoverStyleArgs {
                placement: PopoverPlacement::RightEnd,
                ..PopoverStyleArgs::default()
            })
            .unwrap();

        assert_eq!(
            popover.resolved_placement().get_val(),
            PopoverPlacement::RightEnd
        );
    });
}

#[test]
fn rejected_configuration_and_window_anchor_preserve_accepted_state() {
    with_build_context(|ctx| {
        let mut popover = Popover::<Rect, Rect>::build(ctx).unwrap();
        let initial = popover.style.get();
        assert!(
            popover
                .setup_popover_styles(PopoverStyleArgs {
                    gap: f32::NAN,
                    ..initial
                })
                .is_err()
        );
        assert_eq!(popover.style.get(), initial);
        let controller = popover.controller();
        assert!(controller.open_at(f32::NAN, 20.0).is_err());
        assert!(!controller.is_open());
        controller.open_at(10.0, 20.0).unwrap();
        assert!(controller.open_at(30.0, f32::INFINITY).is_err());
        assert!(matches!(
            controller.anchor.get(),
            Some(PopoverAnchor::WindowPoint((10.0, 20.0)))
        ));
    });
}

#[test]
fn editable_composite_can_reparent_the_panel_under_its_trigger() {
    // Root-cause regression: active-descendant targets are discarded unless the popup option
    // is a real semantic descendant of the focused editable trigger.
    with_build_context(|context| {
        let mut popover = Popover::<Rect, Rect>::build(context).unwrap();
        assert_eq!(
            context.tree.children(popover.root.id()).unwrap(),
            vec![popover.trigger.id(), popover.panel.id()]
        );

        popover.attach_panel_to_trigger(context).unwrap();

        assert_eq!(
            context.tree.children(popover.root.id()).unwrap(),
            vec![popover.trigger.id()]
        );
        assert_eq!(
            context.tree.children(popover.trigger.id()).unwrap(),
            vec![popover.panel.id()]
        );
    });
}

#[test]
fn collision_flip_updates_the_resolved_placement_state() {
    let resolved_placement = StateCell::new(PopoverPlacement::BottomStart);
    let binding = PopoverPositionBinding {
        root: ElementId::new(1),
        trigger: ElementId::new(2),
        panel: ElementId::new(3),
        panel_size: StateCell::new((0.0, 0.0)),
        transform: StateCell::new(Affine::IDENTITY),
        resolved_placement: resolved_placement.clone(),
        resolved_origin: StateCell::new((0.0, 0.0)),
        effective_visible: Rc::new(Cell::new(true)),
        style: Rc::new(Cell::new(PopoverStyleArgs {
            placement: PopoverPlacement::BottomStart,
            ..PopoverStyleArgs::default()
        })),
        open: StateCell::new(true),
        anchor: Rc::new(Cell::new(None)),
    };
    let resolved = resolve_position(
        (100.0, 170.0),
        (40.0, 20.0),
        (120.0, 80.0),
        (300.0, 220.0),
        binding.style.get(),
    )
    .unwrap();

    binding
        .commit_resolved_position((0.0, 0.0), resolved)
        .unwrap();

    assert_eq!(resolved_placement.get_val(), PopoverPlacement::TopStart);
    assert_eq!(binding.resolved_origin.get_val(), resolved.origin);
    let next = position::ResolvedPosition {
        origin: (80.25, 60.5),
        placement: PopoverPlacement::LeftStart,
    };
    let observations = Rc::new(Cell::new(0));
    let _observe = binding.resolved_placement.watch({
        let origin = binding.resolved_origin.clone();
        let transform = binding.transform.clone();
        let observations = observations.clone();
        move |_| {
            assert_eq!(origin.get_val(), next.origin);
            assert_eq!(transform.get_val().as_coeffs()[4..], [69.25, 51.5]);
            observations.set(observations.get() + 1);
        }
    });
    binding.commit_resolved_position((11.0, 9.0), next).unwrap();
    assert_eq!(observations.get(), 1);
    assert_eq!(binding.resolved_origin.get_val(), next.origin);
    assert_eq!(binding.transform.get_val().as_coeffs()[4..], [69.25, 51.5]);
    assert!(
        binding
            .commit_resolved_position((f64::NAN, 9.0), resolved)
            .is_err()
    );
    assert_eq!(binding.resolved_origin.get_val(), next.origin);
    assert_eq!(binding.transform.get_val().as_coeffs()[4..], [69.25, 51.5]);
}

#[test]
fn trigger_modes_separate_default_controlled_and_position_only_ownership() {
    // Root-cause regression: follow-anchor overlays need a structural trigger for placement,
    // but installing ordinary Popover activation on that anchor creates a second focus and
    // semantic target inside the owning control.
    assert_eq!(
        PopoverTriggerMode::Toggle.policy(),
        PopoverTriggerPolicy {
            installs_activation: true,
            exposes_expanded: true,
            excludes_from_semantics: false,
        }
    );
    assert_eq!(
        PopoverTriggerMode::Controlled.policy(),
        PopoverTriggerPolicy {
            installs_activation: false,
            exposes_expanded: true,
            excludes_from_semantics: false,
        }
    );
    assert_eq!(
        PopoverTriggerMode::Manual.policy(),
        PopoverTriggerPolicy {
            installs_activation: false,
            exposes_expanded: false,
            excludes_from_semantics: true,
        }
    );
}

#[test]
fn controller_preserves_an_explicit_window_anchor_until_opened_normally() {
    let anchor = Rc::new(Cell::new(None));
    let controller = PopoverController {
        open: StateCell::new(false),
        anchor: anchor.clone(),
    };

    controller.open_at(123.0, 45.0).unwrap();
    assert_eq!(
        anchor.get(),
        Some(PopoverAnchor::WindowPoint((123.0, 45.0)))
    );
    controller.open();
    assert_eq!(anchor.get(), None);
}

#[test]
fn controller_can_retain_a_live_external_anchor_across_viewport_changes() {
    let anchor = Rc::new(Cell::new(None));
    let controller = PopoverController {
        open: StateCell::new(false),
        anchor: anchor.clone(),
    };
    let element = ElementId::new(19);

    controller.open_at_element(element);

    assert_eq!(anchor.get(), Some(PopoverAnchor::Element(element)));
    assert!(controller.is_open());
}

#[test]
fn dismiss_handler_runs_before_close_and_can_reject_it() {
    let open = StateCell::new(true);
    let observed = Rc::new(Cell::new(false));
    let handler: PopoverDismissHandler = {
        let open = open.clone();
        let observed = observed.clone();
        Rc::new(move |_| {
            observed.set(open.get_val());
            anyhow::bail!("keep open")
        })
    };

    assert!(approve_dismiss(&open, Some(&handler), DismissSource::Escape).is_err());
    assert!(observed.get());
    assert!(open.get_val());
}

#[test]
fn ancestor_visibility_suspends_scope_without_closing_the_popover() {
    let open = StateCell::new(true);
    let root = ElementId::new(1);
    let binding = PopoverDismissBinding {
        root,
        open: open.clone(),
        args: PopoverEventArgs::default(),
    };
    let mut ctx = RecordedScopeContext::default();

    binding.sync_scope(&mut ctx, false);

    assert!(open.get_val());
    assert_eq!(ctx.deactivated, vec![root]);
    assert!(ctx.activated.is_empty());
}

#[test]
fn portal_position_uses_the_panels_actual_untransformed_origin() {
    // A portal remains in its owner's static layout tree even though it is painted at the
    // window front. Its layout origin therefore cannot be inferred from trigger ancestry.
    let transform = popover_transform_from_layout_snapshot((394.0, 157.0), (614.0, 372.0)).unwrap();

    assert_eq!(transform, Affine::translate((220.0, 215.0)));
    assert_eq!(
        Affine::translate((394.0, 157.0)) * transform * Point::ORIGIN,
        Point::new(614.0, 372.0)
    );
}

#[test]
fn repeated_layout_hooks_keep_an_existing_portal_translation_stable() {
    // EventCtx exposes the panel's static layout snapshot here; it does not fold the bound
    // portal affine into this coordinate. Re-applying the same resolved destination must not
    // accumulate another copy of the translation and force endless frame retries.
    let transform = popover_transform_from_layout_snapshot((606.0, 323.0), (606.0, 371.0)).unwrap();

    assert_eq!(transform, Affine::translate((0.0, 48.0)));
}

#[test]
fn resize_origin_does_not_feed_the_previous_portal_transform_back_into_layout() {
    let layout_origin = popover_panel_layout_origin((0.0, 1083.0), (0.0, -30.0));
    let transform = popover_transform_from_layout_snapshot(layout_origin, (1502.0, 617.0)).unwrap();

    assert_eq!(layout_origin, (0.0, 1053.0));
    assert_eq!(transform, Affine::translate((1502.0, -436.0)));
}

// Regression: flooring the neutral owner sum made portals drift at fractional logical
// coordinates, which are ordinary under DPI scaling and percentage-based layout.
#[test]
fn panel_layout_origin_preserves_fractional_geometry() {
    assert_eq!(
        popover_panel_layout_origin((10.25, 20.5), (1.5, -0.25)),
        (11.75, 20.25)
    );
}

// Closing paint stays present but never remains a selectable or focusable popup.
#[test]
fn animated_popup_exit_rejects_descendant_hits_and_semantic_activation() {
    use gfx_ui::{hit_test::result::BoxHitTestResult, testing::semantic_snapshot};
    with_build_context(|ctx| {
        let mut popover = Popover::<Rect, Rect>::build(ctx).unwrap();
        popover
            .setup_popover_styles(PopoverStyleArgs::default())
            .unwrap();
        popover.trigger.width(px(80.0)).height(px(24.0));
        popover
            .content
            .width(px(120.0))
            .height(px(80.0))
            .automation_id("option");
        popover.content.on_activated(ctx, |_| Ok(()));
        popover
            .setup_popover_events(
                ctx,
                PopoverEventArgs::default().transition(crate::devtools::widgets::popup_motion::DEFAULT_TRANSITION),
            )
            .unwrap();
        popover.open.set(true);
        semantic_snapshot(popover.as_mut(), ctx, (300.0, 220.0)).unwrap();
        popover.progress.set(0.5);
        popover.open.set(false);
        assert!(popover.presented.get_val());
        let snapshot = semantic_snapshot(popover.as_mut(), ctx, (300.0, 220.0)).unwrap();
        assert!(snapshot.unique_node_by_automation_id("option").is_none());
        let mut hits = BoxHitTestResult::new();
        popover.hit_test_portals(&mut hits, (50.0, 50.0)).unwrap();
        assert!(
            !hits
                .entries()
                .iter()
                .any(|hit| hit.target == popover.content.id())
        );
    });
}

#[test]
fn ordinary_popovers_and_explicit_instant_motion_close_synchronously_without_animation() {
    for transition in [
        None,
        Some(MotionPolicy::Instant),
        Some(MotionPolicy::Animated(std::time::Duration::ZERO)),
    ] {
        with_build_context(|ctx| {
            let mut popover = Popover::<Rect, Rect>::build(ctx).unwrap();
            popover
                .setup_popover_styles(PopoverStyleArgs::default())
                .unwrap();
            popover
                .setup_popover_events(
                    ctx,
                    PopoverEventArgs {
                        transition,
                        ..PopoverEventArgs::default()
                    },
                )
                .unwrap();
            assert!(
                ctx.motion_manager
                    .get_component_animations(&popover.panel.id())
                    .is_empty()
            );
            popover.controller().open();
            assert!(popover.panel.is_visible());
            popover.controller().close();
            assert!(!popover.panel.is_visible());
        });
    }
}

// A panel transform must apply to option geometry too. Scaling only its Rect clips rows
// while leaving glyphs at full size and makes motion and hit targets disagree.
#[test]
fn popup_scale_applies_to_content_without_changing_its_layout_size() {
    with_build_context(|ctx| {
        let mut popover = Popover::<Rect, Rect>::build(ctx).unwrap();
        popover
            .setup_popover_styles(PopoverStyleArgs::default())
            .unwrap();
        popover.content.width(px(120.0)).height(px(80.0));
        popover
            .setup_popover_events(
                ctx,
                PopoverEventArgs::default().transition(crate::devtools::widgets::popup_motion::DEFAULT_TRANSITION),
            )
            .unwrap();
        popover.open.set(true);
        popover.panel_size.set((120.0, 80.0));
        popover.progress.set(0.5);
        gfx_ui::testing::semantic_snapshot(popover.as_mut(), ctx, (300.0, 220.0)).unwrap();
        assert_eq!(popover.content.get_base().get_size(), (120.0, 80.0));
        let bounds = popover.content.get_base().world_bounds();
        assert!((bounds.height() - 72.0).abs() < 0.001, "{bounds:?}");
        let panel = popover.panel.get_base().world_bounds();
        assert!((panel.y0 - bounds.y0).abs() < 0.001);
        assert!((panel.y1 - bounds.y1).abs() < 0.001);
    });
}
