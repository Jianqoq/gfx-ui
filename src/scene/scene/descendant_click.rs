use super::{Scene, SceneEvent, event_dispatch::handle_event_inner};
use crate::{
    build::Widget,
    core::id::ElementId,
    interaction::{
        component_event::{Activated, ActivationSource, Clicked},
        flags::Interaction,
    },
    layout::LayoutTree,
    ui::UI,
    utils::async_executor::AsyncExecutor,
};
use smallvec::SmallVec;

const INDEPENDENT_INPUT: Interaction = Interaction(
    Interaction::ACTIVATABLE.0
        | Interaction::FOCUSABLE.0
        | Interaction::FOCUS_PRESERVING.0
        | Interaction::DRAGGABLE.0,
);

#[derive(Debug, Clone, Copy)]
pub(super) struct ClickOrigin {
    pub(super) receiver: ElementId,
    leaf: ElementId,
}

fn local_parent(tree: &LayoutTree, id: ElementId) -> Option<ElementId> {
    if tree.is_window_layout_root(id) {
        return None;
    }
    tree.node(id).ok()?.parent().map(|parent| parent.id())
}

fn branch_below(
    tree: &LayoutTree,
    leaf: ElementId,
    receiver: ElementId,
) -> impl Iterator<Item = ElementId> + '_ {
    std::iter::successors(Some(leaf), move |&id| local_parent(tree, id))
        .take_while(move |&id| id != receiver)
}

impl Scene {
    pub(super) fn descendant_click_origin(
        &self,
        tree: &LayoutTree,
        leaf: ElementId,
    ) -> Option<ClickOrigin> {
        self.descendant_click_receiver(tree, leaf)
            .map(|receiver| ClickOrigin { receiver, leaf })
    }

    fn descendant_click_receiver(&self, tree: &LayoutTree, leaf: ElementId) -> Option<ElementId> {
        for current in std::iter::successors(Some(leaf), |&id| local_parent(tree, id)) {
            let flags = self.flags.get(&current)?.interaction_flags.get();
            if flags.contains(Interaction::DESCENDANT_CLICK_ACTIVATION) {
                return (self.accepts_interaction(tree, current, Interaction::ACTIVATABLE)
                    && self.node_is_live_available(tree, leaf)
                    && self.is_in_active_pointer_scope(tree, leaf))
                .then_some(current);
            }
            if flags.contains(INDEPENDENT_INPUT) {
                break;
            }
        }
        None
    }

    fn descendant_click_target(
        &self,
        tree: &LayoutTree,
        receiver: ElementId,
        [pressed, released]: [ElementId; 2],
    ) -> Option<ElementId> {
        if self.descendant_click_receiver(tree, pressed) != Some(receiver) {
            return None;
        }
        if pressed == released {
            return Some(pressed);
        }
        if self.descendant_click_receiver(tree, released) != Some(receiver) {
            return None;
        }

        // Both hit paths reach the opted-in receiver. Walk the shared suffix towards the leaves.
        let pressed_path: SmallVec<[ElementId; 8]> =
            branch_below(tree, pressed, receiver).collect();
        let released_path: SmallVec<[ElementId; 8]> =
            branch_below(tree, released, receiver).collect();
        let common = pressed_path
            .iter()
            .rev()
            .zip(released_path.iter().rev())
            .take_while(|(a, b)| a == b)
            .last()
            .map_or(receiver, |(&id, _)| id);
        Some(common)
    }

    pub(super) fn complete_descendant_click(
        &self,
        tree: &LayoutTree,
        origin: ClickOrigin,
        released_leaf: ElementId,
        mut clicked: Clicked,
        source: ActivationSource,
    ) -> Option<SceneEvent> {
        let pointer_hits = [origin.leaf, released_leaf];
        clicked.id = self.descendant_click_target(tree, origin.receiver, pointer_hits)?;
        Some(SceneEvent::DescendantClick {
            clicked,
            activation: Activated {
                id: origin.receiver,
                source,
            },
            scope_generation: self.pointer_scope_generation,
            pointer_hits,
        })
    }
}

/// Recheck the matched release after MouseUp hooks. A route from the real hit endpoints cannot
/// transfer to a replacement parent, bypass a modal, or skip the gesture's propagation gate.
pub(super) fn dispatch<W: Widget>(
    ui: &mut UI<W>,
    clicked: Clicked,
    activation: Activated,
    scope_generation: u64,
    pointer_hits: [ElementId; 2],
    async_executor: &AsyncExecutor,
) -> anyhow::Result<()> {
    if ui.scene().pointer_scope_generation != scope_generation
        || ui
            .scene()
            .descendant_click_target(ui.tree(), activation.id, pointer_hits)
            != Some(clicked.id)
    {
        return Ok(());
    }

    let route: SmallVec<[ElementId; 8]> = branch_below(ui.tree(), clicked.id, activation.id)
        .chain(std::iter::once(activation.id))
        .collect();
    let receiver_is_current = |ui: &UI<W>| {
        ui.scene().pointer_scope_generation == scope_generation
            && ui.scene().descendant_click_receiver(ui.tree(), clicked.id) == Some(activation.id)
    };

    let mut current = clicked.id;
    let mut stopped = ui.handle_clicked(clicked, async_executor)?;
    for parent in route.into_iter().skip(1) {
        if stopped || !receiver_is_current(ui) || local_parent(ui.tree(), current) != Some(parent) {
            return Ok(());
        }
        current = parent;
        stopped = ui.handle_clicked(
            Clicked {
                id: parent,
                ..clicked
            },
            async_executor,
        )?;
    }
    // stopPropagation at the receiver still allows the receiver's own activation.
    if receiver_is_current(ui) {
        handle_event_inner(ui, &SceneEvent::Activated(activation), async_executor)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::{ModifiersState, MouseButton},
        interaction::component_event::ActivationSource,
        layout::visibility::Visibility,
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn a_primary_click_can_route_to_an_opted_in_control_without_changing_raw_click_coordinates() {
        let mut tree = LayoutTree::new();
        let control = tree.new_leaf(Default::default()).unwrap();
        let child = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(control, &[child]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(control);
        let interaction = Rc::new(Cell::new(Interaction::ACTIVATABLE | Interaction::FOCUSABLE));
        for (id, flags) in [
            (control, interaction.clone()),
            (child, Rc::new(Cell::new(Interaction::CLICKABLE))),
        ] {
            scene.update(
                id,
                Rc::new(Cell::new(0)),
                flags,
                Visibility {
                    self_visible: Rc::new(Cell::new(true)).into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
        }
        for (button, opted_in, outside) in [
            (MouseButton::Left, false, false),
            (MouseButton::Left, true, false),
            (MouseButton::Right, true, false),
            (MouseButton::Left, true, true),
        ] {
            let mut flags = interaction.get();
            flags.set(Interaction::DESCENDANT_CLICK_ACTIVATION, opted_in);
            interaction.set(flags);
            scene.mouse_position = (4.0, 5.0);
            scene.handle_pointer_press(button, ModifiersState::empty(), &tree, &[child, control]);
            scene.mouse_position = (7.0, 8.0);
            let hit = if outside { &[][..] } else { &[child, control] };
            let released = scene.handle_pointer_release(button, ModifiersState::SHIFT, &tree, hit);
            if outside {
                assert!(matches!(released, SceneEvent::MouseUp(_)));
                continue;
            }
            let SceneEvent::MultiEvent(events) = released else {
                panic!("MouseUp and click expected")
            };
            assert!(matches!(events[0], SceneEvent::MouseUp(_)));
            if opted_in && button == MouseButton::Left {
                assert_eq!(scene.focused_component, Some(control));
                assert!(matches!(
                    events[1],
                    SceneEvent::DescendantClick {
                        clicked: Clicked { id, x: 4.0, y: 5.0, .. },
                        activation: Activated {
                            id: receiver,
                            source: ActivationSource::Pointer { x: 7.0, y: 8.0, modifiers: ModifiersState::SHIFT, .. },
                        },
                        ..
                    } if id == child && receiver == control
                ));
            } else {
                assert!(
                    matches!(events[1], SceneEvent::Clicked(Clicked { id, .. }) if id == child)
                );
            }
        }
    }

    #[test]
    fn crossed_primary_clicks_use_the_lowest_common_ancestor_inside_one_live_control() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let control = tree.new_leaf(Default::default()).unwrap();
        let inner = tree.new_leaf(Default::default()).unwrap();
        let press = tree.new_leaf(Default::default()).unwrap();
        let passive = tree.new_leaf(Default::default()).unwrap();
        let sibling = tree.new_leaf(Default::default()).unwrap();
        let root_content = tree.new_leaf(Default::default()).unwrap();
        let independent = tree.new_leaf(Default::default()).unwrap();
        let outside = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[control, outside]).unwrap();
        tree.set_children(control, &[inner, sibling, independent, root_content])
            .unwrap();
        tree.set_children(inner, &[press, passive]).unwrap();
        let mut scene = Scene::default();
        scene.set_focus_root(root);
        let control_flags = Interaction::ACTIVATABLE
            | Interaction::FOCUSABLE
            | Interaction::DESCENDANT_CLICK_ACTIVATION;
        for (id, flags) in [
            (root, Interaction::NONE),
            (control, control_flags),
            (inner, Interaction::CLICKABLE),
            (press, Interaction::CLICKABLE),
            (passive, Interaction::NONE),
            (sibling, Interaction::CLICKABLE),
            (root_content, Interaction::NONE),
            (independent, Interaction::CLICKABLE | Interaction::FOCUSABLE),
            (outside, control_flags),
        ] {
            scene.update(
                id,
                Rc::new(Cell::new(0)),
                Rc::new(Cell::new(flags)),
                Visibility {
                    self_visible: Rc::new(Cell::new(true)).into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
        }

        for (hit, expected_target) in [
            (&[passive, inner, control, root][..], Some(inner)),
            (&[sibling, control, root][..], Some(control)),
            (&[independent, control, root][..], None),
            (&[outside, root][..], None),
            (&[][..], None),
        ] {
            scene.handle_pointer_press(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                &[press, inner, control, root],
            );
            let release = scene.handle_pointer_release(
                MouseButton::Left,
                ModifiersState::empty(),
                &tree,
                hit,
            );
            let (mouse_up, route) = match release {
                SceneEvent::MouseUp(up) => (up, None),
                SceneEvent::MultiEvent(events) => match events.as_slice() {
                    [
                        SceneEvent::MouseUp(up),
                        SceneEvent::DescendantClick {
                            clicked,
                            activation,
                            pointer_hits,
                            ..
                        },
                    ] => {
                        assert_eq!(activation.id, control);
                        assert_eq!(*pointer_hits, [press, hit[0]]);
                        (*up, Some(clicked.id))
                    }
                    _ => panic!("unexpected composed release: {events:?}"),
                },
                _ => panic!("unexpected release: {release:?}"),
            };
            assert_eq!(mouse_up.id, press);
            assert!(!mouse_up.released_over_target);
            assert_eq!(route, expected_target);
        }

        // Both native press owners are still the control when an originally hit leaf is moved
        // elsewhere. The opted-in gesture must not fall back to activating by owner identity.
        scene.handle_pointer_press(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[root_content, control, root],
        );
        tree.set_children(control, &[inner, sibling, independent])
            .unwrap();
        tree.set_children(outside, &[root_content]).unwrap();
        let release = scene.handle_pointer_release(
            MouseButton::Left,
            ModifiersState::empty(),
            &tree,
            &[control, root],
        );
        assert!(
            matches!(release, SceneEvent::MouseUp(up) if up.id == control && up.released_over_target)
        );
    }
}
