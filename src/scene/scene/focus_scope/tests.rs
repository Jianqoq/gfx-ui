use std::{cell::Cell, rc::Rc};

use super::*;
use crate::{
    interaction::flags::Interaction,
    layout::visibility::Visibility,
    scene::focus_scope::{FocusScopeInitialFocus, FocusScopeOptions, FocusScopeReturnFocus},
    semantics::{AutomationBounds, SemanticsHandle},
};

struct Fixture {
    scene: Scene,
    tree: LayoutTree,
    root: ElementId,
    outside: ElementId,
    other: ElementId,
    popup: ElementId,
    skipped: ElementId,
    first: ElementId,
    last: ElementId,
    nested: ElementId,
    nested_button: ElementId,
}

impl Fixture {
    fn new() -> Self {
        let mut tree = LayoutTree::new();
        let ids: Vec<_> = (0..9)
            .map(|_| tree.new_leaf(Default::default()).unwrap())
            .collect();
        let [
            root,
            outside,
            other,
            popup,
            skipped,
            first,
            last,
            nested,
            nested_button,
        ] = ids.try_into().unwrap();
        tree.set_children(root, &[outside, other, popup]).unwrap();
        tree.set_children(popup, &[skipped, first, last, nested])
            .unwrap();
        tree.set_children(nested, &[nested_button]).unwrap();
        let mut scene = Scene::default();
        for id in [
            root,
            outside,
            other,
            popup,
            skipped,
            first,
            last,
            nested,
            nested_button,
        ] {
            let mut interaction = Interaction::CLICKABLE | Interaction::FOCUSABLE;
            if [root, nested].contains(&id) {
                interaction = Interaction::NONE;
            } else if [popup, skipped].contains(&id) {
                interaction |= Interaction::SKIP_TAB;
            }
            scene.update(
                id,
                Rc::new(Cell::new(0)),
                Rc::new(Cell::new(interaction)),
                Visibility {
                    self_visible: Rc::new(Cell::new(true)).into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
            let semantics = SemanticsHandle::default();
            semantics.set_automation_id(format!("node-{}", id.as_u64()));
            scene.update_semantics(
                id,
                Some(semantics),
                AutomationBounds::new(0.0, 0.0, 20.0, 20.0),
            );
        }
        scene.set_focus_root(root);
        scene.set_focused_state(outside, false);
        Self {
            scene,
            tree,
            root,
            outside,
            other,
            popup,
            skipped,
            first,
            last,
            nested,
            nested_button,
        }
    }

    fn open(&mut self, options: FocusScopeOptions) {
        assert!(
            self.scene
                .activate_focus_scope_with_options(&self.tree, self.popup, options)
        );
        self.flush();
    }

    fn flush(&mut self) {
        self.scene.take_pending_focus_event(&self.tree);
    }

    fn set_enabled(&mut self, id: ElementId, enabled: bool) {
        let flags = &self.scene.flags.get(&id).unwrap().interaction_flags;
        let mut interaction = flags.get();
        interaction.set_enabled(enabled);
        flags.set(interaction);
    }

    fn contains_semantics(&self, id: ElementId) -> bool {
        self.scene
            .automation_snapshot(&self.tree, self.root)
            .unwrap()
            .unique_node_by_automation_id(&format!("node-{}", id.as_u64()))
            .is_some()
    }
}

fn nonmodal() -> FocusScopeOptions {
    FocusScopeOptions {
        trap_focus: false,
        restrict_focus_requests: false,
        block_background_pointer: false,
        isolate_semantics: false,
        ..Default::default()
    }
}

#[test]
fn automatic_entry_skips_programmatic_only_nodes_and_falls_back_to_popup() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert!(!f.scene.focus_visible);
    assert_ne!(f.scene.focused_component, Some(f.skipped));
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    for id in [f.first, f.last, f.nested_button] {
        f.set_enabled(id, false);
    }
    f.open(FocusScopeOptions::default());
    assert_eq!(f.scene.focused_component, Some(f.popup));
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.popup));
}

#[test]
fn pointer_keyboard_and_semantic_boundaries_are_independent() {
    for trap_focus in [false, true] {
        for restrict_focus_requests in [false, true] {
            for block_background_pointer in [false, true] {
                for isolate_semantics in [false, true] {
                    let mut f = Fixture::new();
                    f.open(FocusScopeOptions {
                        trap_focus,
                        restrict_focus_requests,
                        block_background_pointer,
                        isolate_semantics,
                        ..Default::default()
                    });
                    assert_eq!(
                        f.scene
                            .accepts_interaction(&f.tree, f.outside, Interaction::CLICKABLE),
                        !block_background_pointer
                    );
                    assert_eq!(
                        f.scene
                            .request_focus_with_visibility(&f.tree, f.other, true),
                        !restrict_focus_requests
                    );
                    assert_eq!(f.contains_semantics(f.outside), !isolate_semantics);
                    assert!(f.contains_semantics(f.first));
                    assert_eq!(
                        f.scene.command_route(&f.tree, Some(f.outside)),
                        Some(if trap_focus {
                            (f.popup, f.popup)
                        } else {
                            (f.outside, f.root)
                        })
                    );
                }
            }
        }
    }
}

#[test]
fn nonmodal_entry_and_escape_do_not_retire_a_background_pointer_gesture() {
    let mut f = Fixture::new();
    let generation = f.scene.pointer_scope_generation;
    f.scene.hovered_components.insert(f.outside);
    f.open(nonmodal());
    assert_eq!(f.scene.pointer_scope_generation, generation);
    assert!(f.scene.hovered_components.contains(&f.outside));
    assert_eq!(
        f.scene.escape_dismiss_event(&f.tree),
        Some(SceneEvent::DismissRequested(DismissRequested {
            id: f.popup,
            source: DismissSource::Escape
        }))
    );
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.pointer_scope_generation, generation);
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn preserving_initial_focus_does_not_grant_new_external_focus_requests() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Preserve,
        ..Default::default()
    });
    assert_eq!(f.scene.focused_component, Some(f.outside));
    assert_eq!(f.scene.take_unavailable_focus_event(&f.tree), None);
    assert!(
        !f.scene
            .request_focus_with_visibility(&f.tree, f.outside, true)
    );
    assert!(
        !f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.other));
    assert_eq!(f.scene.take_unavailable_focus_event(&f.tree), None);
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
    f.scene.set_focused_state(f.outside, true);
    assert!(matches!(
        f.scene.take_unavailable_focus_event(&f.tree),
        Some(SceneEvent::Blurred(_))
    ));
}

#[test]
fn explicit_entry_and_return_focus_validate_the_live_hierarchy() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Target(f.last),
        return_focus: FocusScopeReturnFocus::Target(f.other),
        ..Default::default()
    });
    assert_eq!(f.scene.focused_component, Some(f.last));
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.other));
    f.set_enabled(f.last, false);
    f.open(FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Target(f.last),
        ..Default::default()
    });
    assert_eq!(f.scene.focused_component, Some(f.first));
}

#[test]
fn suppressing_return_focus_leaves_current_focus_until_content_unmounts() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        return_focus: FocusScopeReturnFocus::None,
        ..Default::default()
    });
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
    f.scene.remove_component(f.first);
    f.flush();
    assert_eq!(f.scene.focused_component, None);
}

#[test]
fn repeated_activation_updates_policy_without_refocusing_or_resetting_pointer_state() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    f.flush();
    let generation = f.scene.pointer_scope_generation;
    f.scene.hovered_components.insert(f.last);
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.last));
    assert_eq!(f.scene.pointer_scope_generation, generation);
    assert!(f.scene.hovered_components.contains(&f.last));
    assert!(
        f.scene
            .activate_focus_scope_with_options(&f.tree, f.popup, nonmodal())
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.last));
    assert_eq!(f.scene.pointer_scope_generation, generation + 1);
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.flush();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert_eq!(f.scene.pointer_scope_generation, generation + 2);
}

#[test]
fn nested_nonmodal_retains_outer_trap_and_pointer_domain_but_owns_escape() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    let generation = f.scene.pointer_scope_generation;
    assert!(
        f.scene
            .activate_focus_scope_with_options(&f.tree, f.nested, nonmodal())
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    assert_eq!(f.scene.active_focus_scope_root(&f.tree), Some(f.popup));
    assert!(
        !f.scene
            .request_focus_with_visibility(&f.tree, f.outside, true)
    );
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    f.flush();
    assert_eq!(f.scene.pointer_scope_generation, generation);
    assert_eq!(
        f.scene.escape_dismiss_event(&f.tree),
        Some(SceneEvent::DismissRequested(DismissRequested {
            id: f.nested,
            source: DismissSource::Escape
        }))
    );
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
}

#[test]
fn an_outer_dismiss_scope_cannot_consume_escape_before_a_nested_focus_scope() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(f.scene.activate_dismiss_scope(
        &f.tree,
        f.popup,
        crate::scene::event_ctx::DismissScopeOptions {
            restore_focus: false,
            ..Default::default()
        }
    ));
    assert!(
        f.scene
            .activate_focus_scope_with_options(&f.tree, f.nested, nonmodal())
    );
    f.flush();
    assert_eq!(
        f.scene.escape_dismiss_event(&f.tree),
        Some(SceneEvent::DismissRequested(DismissRequested {
            id: f.nested,
            source: DismissSource::Escape
        }))
    );
}

#[test]
fn removing_an_unrelated_scope_does_not_overwrite_the_current_scopes_return_target() {
    let mut f = Fixture::new();
    f.open(nonmodal());
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.flush();
    // The second surface is a sibling and was opened from an external owner, not the first popup.
    f.tree
        .set_children(f.root, &[f.outside, f.other, f.popup, f.nested])
        .unwrap();
    f.tree
        .set_children(f.popup, &[f.skipped, f.first, f.last])
        .unwrap();
    assert!(
        f.scene
            .activate_focus_scope_with_options(&f.tree, f.nested, nonmodal())
    );
    f.flush();
    assert!(f.scene.deactivate_focus_scope(f.popup));
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.other));
}

#[test]
fn removing_an_outer_scope_transfers_its_suppressed_return_policy_to_its_dependent() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        return_focus: FocusScopeReturnFocus::None,
        ..Default::default()
    });
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert!(f.scene.deactivate_focus_scope(f.popup));
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
}

#[test]
fn explicit_initial_focus_respects_the_active_trap_not_an_untrapped_popup_box() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Target(f.other),
        ..nonmodal()
    });
    assert_eq!(f.scene.focused_component, Some(f.other));
}

#[test]
fn a_nested_scope_committed_before_its_ancestor_does_not_capture_a_cyclic_return_chain() {
    let mut f = Fixture::new();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions::default()
    ));
    f.flush();
    f.open(FocusScopeOptions::default());
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn enabling_request_containment_enters_the_scope_even_when_tab_was_already_trapped() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions {
        restrict_focus_requests: false,
        ..Default::default()
    });
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.flush();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
}

#[test]
fn pointer_passthrough_does_not_bypass_an_independent_focus_restriction() {
    for restrict_focus_requests in [true, false] {
        let mut f = Fixture::new();
        f.open(FocusScopeOptions {
            block_background_pointer: false,
            restrict_focus_requests,
            ..Default::default()
        });
        f.scene.handle_pointer_down(
            crate::input::MouseButton::Left,
            crate::input::ModifiersState::empty(),
            &f.tree,
            &[f.outside],
        );
        assert_eq!(
            f.scene.focused_component,
            Some(if restrict_focus_requests {
                f.first
            } else {
                f.outside
            })
        );
        assert_eq!(f.scene.take_unavailable_focus_event(&f.tree), None);
    }
}

#[test]
fn deferred_nested_entry_still_respects_the_enclosing_tab_boundary() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    f.flush();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions {
            initial_focus: FocusScopeInitialFocus::Preserve,
            ..Default::default()
        }
    ));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.last));
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert_eq!(f.scene.take_unavailable_focus_event(&f.tree), None);
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    f.scene.move_focus(&f.tree, f.root, true).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
}

#[test]
fn default_entry_skips_disabled_ancestors_even_before_visibility_cache_propagates() {
    let mut f = Fixture::new();
    f.set_enabled(f.nested, false);
    f.set_enabled(f.first, false);
    f.set_enabled(f.last, false);
    f.open(FocusScopeOptions::default());
    assert_eq!(f.scene.focused_component, Some(f.popup));
    f.scene.move_focus(&f.tree, f.root, false).unwrap();
    assert_eq!(f.scene.focused_component, Some(f.popup));
}

#[test]
fn suspending_an_exit_releases_all_boundaries_without_returning_focus_before_unmount() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    let generation = f.scene.pointer_scope_generation;
    assert!(!f.contains_semantics(f.outside));
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert_eq!(f.scene.active_focus_scope_root(&f.tree), None);
    assert_eq!(f.scene.modal_escape_dismiss_event(&f.tree), None);
    assert!(f.contains_semantics(f.outside));
    assert!(
        f.scene
            .accepts_interaction(&f.tree, f.outside, Interaction::CLICKABLE)
    );
    assert!(f.scene.pointer_scope_generation > generation);
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn an_exiting_nested_surface_hands_escape_and_semantics_to_its_parent_immediately() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    f.flush();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.nested, FocusScopeReturnFocus::Previous)
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    assert!(
        matches!(f.scene.modal_escape_dismiss_event(&f.tree), Some(SceneEvent::DismissRequested(DismissRequested { id, source: DismissSource::Escape })) if id == f.popup)
    );
    assert!(f.contains_semantics(f.first));
    assert!(!f.contains_semantics(f.outside));
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.last));
}

#[test]
fn suspension_is_idempotent_and_final_focus_can_be_suppressed_or_explicit() {
    for return_focus in [FocusScopeReturnFocus::None, FocusScopeReturnFocus::Previous] {
        let mut f = Fixture::new();
        f.open(FocusScopeOptions::default());
        assert!(f.scene.suspend_focus_scope(&f.tree, f.popup, return_focus));
        let generation = f.scene.pointer_scope_generation;
        assert!(f.scene.suspend_focus_scope(&f.tree, f.popup, return_focus));
        assert_eq!(f.scene.pointer_scope_generation, generation);
        assert!(
            f.scene
                .request_focus_with_visibility(&f.tree, f.other, true)
        );
        f.flush();
        assert!(f.scene.deactivate_focus_scope(f.popup));
        f.flush();
        assert_eq!(
            f.scene.focused_component,
            Some(if return_focus == FocusScopeReturnFocus::None {
                f.other
            } else {
                f.outside
            })
        );
    }
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Target(f.other))
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.other));
}

#[test]
fn reopening_an_exit_preserves_its_original_return_chain_and_reenters_if_necessary() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.flush();
    f.open(FocusScopeOptions::default());
    assert_eq!(f.scene.focused_component, Some(f.first));
    assert!(!f.contains_semantics(f.outside));
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn removing_an_exiting_parent_retains_the_dependent_child_return_chain() {
    let mut f = Fixture::new();
    f.open(FocusScopeOptions::default());
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions::default()
    ));
    f.flush();
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.nested, FocusScopeReturnFocus::Previous)
    );
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    assert!(f.scene.deactivate_focus_scope(f.popup));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.nested_button));
    assert!(f.scene.deactivate_focus_scope(f.nested));
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn suspending_a_missing_or_pointer_transparent_scope_does_not_retire_a_pointer_gesture() {
    let mut f = Fixture::new();
    let generation = f.scene.pointer_scope_generation;
    assert!(
        !f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::None)
    );
    f.open(nonmodal());
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::None)
    );
    assert_eq!(f.scene.pointer_scope_generation, generation);
}

#[test]
fn suspending_before_entry_dispatch_does_not_focus_the_exiting_surface() {
    let mut f = Fixture::new();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn suspension_preserves_an_explicit_focus_request_that_replaced_automatic_entry() {
    let mut f = Fixture::new();
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    assert!(f.scene.request_focus_with_visibility(&f.tree, f.last, true));
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.last));
}

#[test]
fn suspending_an_empty_scope_does_not_apply_its_pending_focus_clear() {
    let mut f = Fixture::new();
    for id in [f.popup, f.skipped, f.first, f.last, f.nested_button] {
        f.set_enabled(id, false);
    }
    // The scope owner must stay enabled; remove its focus capability instead.
    f.set_enabled(f.popup, true);
    f.scene.flags[&f.popup]
        .interaction_flags
        .set(Interaction::NONE);
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.popup,
        FocusScopeOptions::default()
    ));
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    f.flush();
    assert_eq!(f.scene.focused_component, Some(f.outside));
}

#[test]
fn reopening_a_suspended_preserve_scope_captures_the_current_owner_only() {
    let mut f = Fixture::new();
    let options = FocusScopeOptions {
        initial_focus: FocusScopeInitialFocus::Preserve,
        ..Default::default()
    };
    f.open(options);
    assert!(
        f.scene
            .suspend_focus_scope(&f.tree, f.popup, FocusScopeReturnFocus::Previous)
    );
    assert!(
        f.scene
            .request_focus_with_visibility(&f.tree, f.other, true)
    );
    f.flush();
    f.open(options);
    assert_eq!(f.scene.focused_component, Some(f.other));
    assert_eq!(f.scene.take_unavailable_focus_event(&f.tree), None);
    assert!(
        !f.scene
            .request_focus_with_visibility(&f.tree, f.outside, true)
    );
}

mod focus_out;

mod tab_order;

#[test]
fn modal_pointer_cutout_is_live_and_independent_of_focus_and_semantic_boundaries() {
    let mut f = Fixture::new();
    let mut options = FocusScopeOptions {
        pointer_passthrough: Some(f.outside),
        ..Default::default()
    };
    f.open(options);
    assert!(f.scene.is_in_active_pointer_scope(&f.tree, f.outside));
    assert!(!f.scene.is_in_active_pointer_scope(&f.tree, f.other));
    assert!(!f.contains_semantics(f.outside));
    assert!(!f.scene.focus_target_is_available(&f.tree, f.outside));
    f.set_enabled(f.outside, false);
    assert!(!f.scene.is_in_active_pointer_scope(&f.tree, f.outside));
    f.set_enabled(f.outside, true);
    let generation = f.scene.pointer_scope_generation;
    options.pointer_passthrough = Some(f.other);
    f.open(options);
    assert_ne!(f.scene.pointer_scope_generation, generation);
    assert!(!f.scene.is_in_active_pointer_scope(&f.tree, f.outside));
    assert!(f.scene.is_in_active_pointer_scope(&f.tree, f.other));
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions {
            pointer_passthrough: Some(f.outside),
            ..Default::default()
        }
    ));
    assert!(
        !f.scene.is_in_active_pointer_scope(&f.tree, f.outside),
        "a nested cutout cannot escape its structural modal parent"
    );
    assert!(f.scene.activate_focus_scope_with_options(
        &f.tree,
        f.nested,
        FocusScopeOptions {
            pointer_passthrough: Some(f.first),
            ..Default::default()
        }
    ));
    assert!(f.scene.is_in_active_pointer_scope(&f.tree, f.first));
}

mod pointer_capture;

mod provenance;
