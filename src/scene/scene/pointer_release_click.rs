//! A recognized release gesture can supply the primary click its hit never received.
use super::{
    Scene, SceneEvent,
    event_dispatch::{dispatch_activation, handle_event_inner},
    pointer_buttons::ButtonTransition,
};
use crate::{
    build::Widget,
    ids::ElementId,
    input::MouseButton,
    interaction::{
        PointerButtonChange, PointerDevice,
        component_event::{Activated, ActivationSource, Clicked},
        flags::Interaction,
    },
    layout::LayoutTree,
    ui::UI,
    utils::async_executor::AsyncExecutor,
};

pub(super) struct ReleaseClick {
    clicked: Clicked,
    activation: Activated,
    hit: ElementId,
    device: PointerDevice,
    scope_generation: u64,
}

impl ReleaseClick {
    pub(super) fn new(release: &ButtonTransition, target: ElementId) -> Option<Self> {
        let PointerButtonChange::Released { button, .. } = release.change else {
            return None;
        };
        let (x, y) = release.position;
        Some(Self {
            clicked: Clicked {
                id: target,
                x,
                y,
                // The synthesized click is primary even if a different button ended the gesture.
                button: MouseButton::Left,
                modifiers: release.modifiers,
            },
            activation: Activated {
                id: target,
                source: ActivationSource::Pointer {
                    x,
                    y,
                    button,
                    modifiers: release.modifiers,
                },
            },
            hit: release.target?,
            device: release.device?,
            scope_generation: release.scope_generation,
        })
    }

    fn is_current(&self, scene: &Scene, tree: &LayoutTree) -> bool {
        self.scope_generation == scene.pointer_scope_generation
            && scene.accepts_interaction(tree, self.clicked.id, Interaction::ACTIVATABLE)
            && scene.node_is_live_available(tree, self.hit)
            && (self.hit == self.clicked.id
                || tree
                    .node(self.hit)
                    .is_ok_and(|node| node.ancestors().any(|node| node.id() == self.clicked.id)))
    }

    pub(super) fn dispatch<W: Widget>(
        self,
        ui: &mut UI<W>,
        async_executor: &AsyncExecutor,
    ) -> anyhow::Result<()> {
        if self.is_current(ui.scene(), ui.tree()) {
            handle_event_inner(ui, &SceneEvent::Clicked(self.clicked), async_executor)?;
            // Click handlers can remove the hit, disable the receiver, or open a new modal.
            if self.is_current(ui.scene(), ui.tree()) {
                dispatch_activation(ui, self.activation, Some(self.device), async_executor)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        core::event::NO_BUBBLE, input::ModifiersState, interaction::mouse_handler::MouseEvent,
        layout::visibility::Visibility,
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn only_a_current_post_dispatch_release_can_request_one_click_on_its_hit_branch() {
        let mut tree = LayoutTree::new();
        let root = tree.new_leaf(Default::default()).unwrap();
        let target = tree.new_leaf(Default::default()).unwrap();
        let hit = tree.new_leaf(Default::default()).unwrap();
        let sibling = tree.new_leaf(Default::default()).unwrap();
        tree.set_children(root, &[target, sibling]).unwrap();
        tree.set_children(target, &[hit]).unwrap();

        let mut scene = Scene::default();
        scene.set_focus_root(root);
        for id in [root, target, hit, sibling] {
            scene.update(
                id,
                Rc::new(Cell::new(NO_BUBBLE)),
                Rc::new(Cell::new(Interaction::ACTIVATABLE)),
                Visibility {
                    self_visible: Rc::new(Cell::new(true)).into(),
                    parent_visible: Rc::new(Cell::new(true)),
                },
            );
        }
        let early = scene
            .pointer_release_observers
            .get_or_insert_with(Default::default)
            .register(root, move |event| {
                assert!(!event.request_release_click(target));
                Ok(())
            });
        early.handle().set_enabled(true);
        let expected = Rc::new(Cell::new(true));
        let allowed = expected.clone();
        let normal = scene.pointer_button_observers.register(root, move |event| {
            assert!(!event.request_release_click(sibling));
            let released = matches!(event.change, PointerButtonChange::Released { .. });
            assert_eq!(
                event.request_release_click(target),
                released && allowed.get()
            );
            assert!(!event.request_release_click(root));
            Ok(())
        });
        normal.handle().set_enabled(true);

        let button = MouseButton::Right;
        let modifiers = ModifiersState::SHIFT;
        scene.record_pointer_input(&MouseEvent::Up { button }, modifiers, PointerDevice::Pen);
        scene.set_mouse_position((20., 30.));
        let release = PointerButtonChange::Released { button, last: true };
        for change in [
            PointerButtonChange::Pressed {
                button,
                first: true,
            },
            release,
        ] {
            scene.queue_button_transition(change, Some(hit), Some(PointerDevice::Pen));
        }
        scene.notify_pointer_releases(&tree).unwrap();
        let mut clicks = scene.dispatchable_pointer_releases(&tree).unwrap();
        assert_eq!(clicks.len(), 1);
        let click = clicks.pop().unwrap();
        assert!(click.is_current(&scene, &tree));
        assert_eq!(click.clicked.id, target);
        assert_eq!(click.clicked.button, MouseButton::Left);
        assert_eq!(click.device, PointerDevice::Pen);
        assert_eq!(
            click.activation.source,
            ActivationSource::Pointer {
                x: 20.,
                y: 30.,
                button,
                modifiers
            }
        );

        expected.set(false);
        scene.queue_button_transition(release, Some(hit), Some(PointerDevice::Pen));
        scene.advance_pointer_scope_generation();
        assert!(!click.is_current(&scene, &tree));
        assert!(
            scene
                .dispatchable_pointer_releases(&tree)
                .unwrap()
                .is_empty()
        );
        scene.queue_button_transition(release, Some(hit), Some(PointerDevice::Pen));
        scene.notify_pointer_buttons(&tree).unwrap();
        assert!(
            scene
                .dispatchable_pointer_releases(&tree)
                .unwrap()
                .is_empty()
        );
    }
}
