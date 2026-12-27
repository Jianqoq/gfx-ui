mod sequence;

use super::Scene;
use crate::{
    build::Widget,
    ids::ElementId,
    input::ModifiersState,
    interaction::touch::TouchInput,
    interaction::{TouchContact, TouchPhase, WindowTouch, flags::Interaction},
    layout::LayoutTree,
};
pub(super) use sequence::TouchSequence;
use std::time::Duration;

#[derive(Default)]
pub(super) struct PrimaryTouch {
    active: Option<Contact>,
    claimed_release: bool,
}
struct Contact {
    id: u32,
    gesture: Gesture,
}
struct Gesture {
    target: Option<ElementId>,
    position: (f32, f32),
    modifiers: ModifiersState,
    claim: TouchContact,
    sample_time: Option<Duration>,
}
impl Gesture {
    fn event<'a>(&'a self, tree: &'a LayoutTree, phase: TouchPhase) -> WindowTouch<'a> {
        WindowTouch::new(
            phase,
            self.position,
            self.modifiers,
            self.target,
            &self.claim,
            tree,
            self.sample_time.filter(|_| phase != TouchPhase::Cancelled),
        )
    }
}

impl Scene {
    pub(crate) fn primary_touch_at<W: Widget>(
        &mut self,
        tree: &LayoutTree,
        root: Option<&W>,
        input: TouchInput,
    ) -> crate::errors::Result<()> {
        let TouchInput {
            id,
            phase,
            position,
            modifiers,
            sample_time,
        } = input;
        if phase == TouchPhase::Started {
            self.cancel_primary_touch(tree)?;
            self.primary_touch.claimed_release = false;
            if self
                .touch_observers
                .as_ref()
                .is_none_or(|observers| observers.is_empty())
            {
                return Ok(());
            }
            self.primary_touch.active = Some(Contact {
                id,
                gesture: Gesture {
                    target: self.touch_target(tree, root, position)?,
                    position,
                    modifiers,
                    claim: TouchContact::new(),
                    sample_time,
                },
            });
        }
        let Some(active) = self
            .primary_touch
            .active
            .as_mut()
            .filter(|active| active.id == id)
        else {
            return Ok(());
        };
        if phase != TouchPhase::Cancelled {
            active.gesture.position = position;
        }
        active.gesture.modifiers = modifiers;
        active.gesture.sample_time = sample_time;
        match phase {
            TouchPhase::Started | TouchPhase::Moved => {
                self.notify_primary_touch(tree, self.primary_touch.active.as_ref().unwrap(), phase)
            }
            TouchPhase::Ended | TouchPhase::Cancelled => self.finish_primary_touch(tree, phase),
        }
    }

    pub(crate) fn cancel_primary_touch(&mut self, tree: &LayoutTree) -> crate::errors::Result<()> {
        self.finish_primary_touch(tree, TouchPhase::Cancelled)
    }

    fn finish_primary_touch(
        &mut self,
        tree: &LayoutTree,
        phase: TouchPhase,
    ) -> crate::errors::Result<()> {
        let Some(active) = self.primary_touch.active.take() else {
            return Ok(());
        };
        self.primary_touch.claimed_release = active.gesture.claim.end();
        self.notify_primary_touch(tree, &active, phase)
    }

    pub(crate) fn suppress_promoted_touch_click(&self) -> bool {
        self.primary_touch.claimed_release
            || self.touch_sequence.suppresses_click()
            || self
                .primary_touch
                .active
                .as_ref()
                .is_some_and(|active| active.gesture.claim.is_claimed())
    }

    fn notify_primary_touch(
        &self,
        tree: &LayoutTree,
        active: &Contact,
        phase: TouchPhase,
    ) -> crate::errors::Result<()> {
        if let Some(observers) = self.touch_observers.as_ref() {
            // Live owners must see the terminal event even if a new modal or disabled scope
            // already hid their target. Their publisher still validates eligibility when opening.
            observers.notify(active.gesture.event(tree, phase), |owner| {
                tree.node(owner).is_ok()
            })?;
        }
        Ok(())
    }

    fn touch_target<W: Widget>(
        &self,
        tree: &LayoutTree,
        root: Option<&W>,
        position: (f32, f32),
    ) -> crate::errors::Result<Option<ElementId>> {
        if let Some(root) = root {
            self.interaction_target_at(
                tree,
                root,
                position,
                Interaction::MOUSE_MOVE
                    | Interaction::PRESSABLE
                    | Interaction::ACTIVATABLE
                    | Interaction::CLICKABLE
                    | Interaction::DRAGGABLE
                    | Interaction::SCROLLABLE,
            )
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{elements::Rect, testing::with_build_context};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn raw_touch_keeps_identity_retires_on_cancel_and_scopes_its_promoted_click() {
        with_build_context(|ctx| {
            let region = Rect::build(ctx).unwrap();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let received = seen.clone();
            ctx.touch_observer(region.id(), move |event| {
                received.borrow_mut().push((
                    event.phase,
                    event.position,
                    event.contact(),
                    event.sample_time(),
                ));
                Ok(())
            })
            .unwrap()
            .set_enabled(true);
            let modifiers = ModifiersState::empty();
            let send = |ctx: &mut crate::build::BuildContext, id, phase, point| {
                ctx.scene
                    .primary_touch_at::<Rect>(
                        ctx.tree,
                        None,
                        TouchInput {
                            id,
                            phase,
                            position: point,
                            modifiers,
                            sample_time: Some(Duration::from_millis(point.0 as u64)),
                        },
                    )
                    .unwrap();
            };
            send(ctx, 7, TouchPhase::Started, (30., 40.));
            send(ctx, 8, TouchPhase::Moved, (1., 2.));
            send(ctx, 7, TouchPhase::Moved, (32., 41.));
            assert!(!ctx.scene.suppress_promoted_touch_click());
            let first = seen.borrow()[0].2.clone();
            assert!(first.claim());
            assert!(ctx.scene.suppress_promoted_touch_click());
            send(ctx, 8, TouchPhase::Cancelled, (0., 0.));
            send(ctx, 7, TouchPhase::Ended, (33., 42.));
            assert!(ctx.scene.suppress_promoted_touch_click());
            assert!(!first.claim());
            send(ctx, 8, TouchPhase::Started, (5., 6.));
            assert!(!ctx.scene.suppress_promoted_touch_click());
            send(ctx, 8, TouchPhase::Cancelled, (0., 0.));
            assert!(!seen.borrow()[3].2.claim());
            assert_eq!(
                seen.borrow()
                    .iter()
                    .map(|(phase, point, _, _)| (*phase, *point))
                    .collect::<Vec<_>>(),
                [
                    (TouchPhase::Started, (30., 40.)),
                    (TouchPhase::Moved, (32., 41.)),
                    (TouchPhase::Ended, (33., 42.)),
                    (TouchPhase::Started, (5., 6.)),
                    (TouchPhase::Cancelled, (5., 6.)),
                ]
            );
            assert_eq!(
                seen.borrow()
                    .iter()
                    .map(|event| event.3.map(|time| time.as_millis()))
                    .collect::<Vec<_>>(),
                [Some(30), Some(32), Some(33), Some(5), None]
            );
        });
    }
}
