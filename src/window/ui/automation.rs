use crate::input::{ModifiersState, MouseButton};
use crate::{
    accessibility::{AccessibilityAction, AccessibilityActionKind},
    build::Widget,
    ids::ElementId,
    interaction::{
        component_event::{
            AccessibilityFocusRequested, Activated, ActivationSource, Clicked, ScrollBy,
            SetValueRequested, ValueActionSource,
        },
        flags::Interaction,
    },
    scene::scene::{SceneEvent, drain_interaction_requests, handle_event},
    semantics::{AutomationBounds, AutomationSnapshot},
    utils::async_executor::AsyncExecutor,
};

use super::UI;

pub(crate) enum AutomationScrollPlan {
    Visible,
    Scroll {
        controllers: Vec<ElementId>,
        delta_x: f32,
        delta_y: f32,
    },
    Unavailable,
}

impl<W: Widget> UI<W> {
    pub(crate) fn automation_snapshot(&self) -> crate::errors::Result<AutomationSnapshot> {
        self.scene.check_reactive_errors()?;
        let Some(root) = self.root_widget.as_ref() else {
            return Ok(AutomationSnapshot {
                idle: !self.automation_frame_pending(),
                ..AutomationSnapshot::default()
            });
        };
        let mut snapshot = self.scene.automation_snapshot(&self.tree, root.id())?;
        snapshot.idle = !self.automation_frame_pending();
        Ok(snapshot)
    }

    pub(crate) fn automation_frame_pending(&self) -> bool {
        self.scene.frame_callbacks.has_pending()
            || frame_sources_pending(
                self.redraw_signal.get(),
                self.has_running_animations(),
                self.root_widget
                    .as_ref()
                    .is_some_and(|root| !self.global_pos.contains_key(&root.id())),
            )
    }

    pub(crate) fn focus_automation_element(
        &mut self,
        id: ElementId,
        focus_visible: bool,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<bool> {
        if !self
            .scene
            .request_focus_with_visibility(&self.tree, id, focus_visible)
        {
            return Ok(false);
        }
        drain_interaction_requests(self, async_executor)?;
        Ok(self.scene.is_focused(id))
    }

    pub(crate) fn automation_pointer_target(
        &self,
        position: (f32, f32),
    ) -> crate::errors::Result<Option<ElementId>> {
        let Some(root) = self.root_widget.as_deref() else {
            return Ok(None);
        };
        self.scene.interaction_target_at(
            &self.tree,
            root,
            position,
            Interaction::PRESSABLE
                | Interaction::CLICKABLE
                | Interaction::ACTIVATABLE
                | Interaction::DRAGGABLE,
        )
    }

    pub(crate) fn handle_accessibility_action(
        &mut self,
        action: AccessibilityAction,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<()> {
        let id = ElementId::new(action.target.as_u64());
        let snapshot = self.automation_snapshot()?;
        let Some(node) = snapshot.node(action.target) else {
            return Ok(());
        };
        if !action.kind.is_available(node) {
            return Ok(());
        }
        match action.kind {
            AccessibilityActionKind::Focus => {
                if self
                    .event_hooks
                    .on_accessibility_focus_requested
                    .contains_key(&id)
                {
                    handle_event(
                        self,
                        &SceneEvent::AccessibilityFocusRequested(AccessibilityFocusRequested {
                            id,
                        }),
                        async_executor,
                    )?;
                } else {
                    self.focus_automation_element(id, true, async_executor)?;
                }
            }
            AccessibilityActionKind::Activate => {
                if let Some(policy) = self.scene.accessibility_activation_focus(id) {
                    let Some(target) = policy.read() else {
                        return Ok(());
                    };
                    let target_node = crate::semantics::AutomationNodeId(target.as_u64());
                    if !snapshot
                        .node(target_node)
                        .is_some_and(|n| n.visible && n.focusable)
                    {
                        return Ok(());
                    }
                    if !self.scene.is_focused(target) {
                        // One focus attempt, not a recursive forwarded activation. A focus callback
                        // can redirect input; it cannot make us repeatedly steal it back.
                        self.focus_automation_element(target, false, async_executor)?;
                        let current = self.automation_snapshot()?;
                        if self
                            .scene
                            .accessibility_activation_focus(id)
                            .and_then(|p| p.read())
                            != Some(target)
                        {
                            return Ok(());
                        }
                        let Some(node) = current
                            .node(action.target)
                            .filter(|n| n.invokable && !n.disabled)
                        else {
                            return Ok(());
                        };
                        return self.invoke_accessibility_node(id, node.bounds, async_executor);
                    }
                }
                self.invoke_accessibility_node(id, node.bounds, async_executor)?;
            }
            AccessibilityActionKind::Expand => {
                self.invoke_accessibility_node(id, node.bounds, async_executor)?;
            }
            AccessibilityActionKind::Collapse => {
                self.invoke_accessibility_node(id, node.bounds, async_executor)?;
            }
            AccessibilityActionKind::SetValue(value) => {
                handle_event(
                    self,
                    &SceneEvent::SetValueRequested(SetValueRequested {
                        id,
                        value,
                        source: ValueActionSource::Accessibility,
                    }),
                    async_executor,
                )?;
            }
        }
        Ok(())
    }

    fn invoke_accessibility_node(
        &mut self,
        id: ElementId,
        bounds: AutomationBounds,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<()> {
        let event = accessibility_invocation_event(
            id,
            bounds,
            self.scene
                .accepts_interaction(&self.tree, id, Interaction::CLICKABLE),
            self.scene
                .accepts_interaction(&self.tree, id, Interaction::ACTIVATABLE),
        )?;
        if let Some(event) = event {
            handle_event(self, &event, async_executor)?;
        }
        Ok(())
    }

    pub(crate) fn automation_scroll_plan(
        &self,
        id: ElementId,
        bounds: AutomationBounds,
    ) -> crate::errors::Result<AutomationScrollPlan> {
        let Some(center) = bounds.center() else {
            return Ok(AutomationScrollPlan::Unavailable);
        };
        // Reveal follows the same physical scroll route as wheel/remainder dispatch. A portal's
        // layout parent is an ownership relation, not a viewport containing its painted content.
        let mut ancestor =
            self.scene
                .next_scroll_target(&self.tree, id, Interaction::SEMANTIC_SCROLLABLE, true);
        while let Some(container) = ancestor {
            let controllers = if self.scene.accepts_interaction(
                &self.tree,
                container,
                Interaction::SEMANTIC_SCROLLABLE,
            ) {
                vec![container]
            } else {
                self.tree
                    .children(container)?
                    .into_iter()
                    .filter(|child| {
                        self.scene.accepts_interaction(
                            &self.tree,
                            *child,
                            Interaction::SEMANTIC_SCROLLABLE,
                        )
                    })
                    .collect()
            };
            if !controllers.is_empty() {
                let Some(viewport) = self.automation_layout_bounds(container)? else {
                    return Ok(AutomationScrollPlan::Unavailable);
                };
                if viewport.center().is_none() {
                    return Ok(AutomationScrollPlan::Unavailable);
                }
                if let Some((delta_x, delta_y)) = scroll_delta(viewport, center) {
                    return Ok(AutomationScrollPlan::Scroll {
                        controllers,
                        delta_x,
                        delta_y,
                    });
                }
            }
            ancestor = self.scene.next_scroll_target(
                &self.tree,
                container,
                Interaction::SEMANTIC_SCROLLABLE,
                true,
            );
        }

        let (width, height) = self.window.inner_size()?;
        let window = AutomationBounds::new(0.0, 0.0, width, height);
        Ok(if scroll_delta(window, center).is_none() {
            AutomationScrollPlan::Visible
        } else {
            AutomationScrollPlan::Unavailable
        })
    }

    pub(crate) fn dispatch_automation_scroll(
        &mut self,
        controllers: &[ElementId],
        delta_x: f32,
        delta_y: f32,
        async_executor: &AsyncExecutor,
    ) -> crate::errors::Result<()> {
        let Some(first) = controllers.first().copied() else {
            return Ok(());
        };
        let mut remaining = ScrollBy {
            id: first,
            delta_x,
            delta_y,
        };
        for id in controllers {
            remaining.id = *id;
            remaining = self.handle_scroll_by(remaining, async_executor)?;
            if remaining.delta_x == 0.0 && remaining.delta_y == 0.0 {
                break;
            }
        }
        let mut from = first;
        while remaining.delta_x != 0.0 || remaining.delta_y != 0.0 {
            let Some(id) = self.scene.next_scroll_target(
                &self.tree,
                from,
                Interaction::SEMANTIC_SCROLLABLE,
                false,
            ) else {
                break;
            };
            remaining.id = id;
            remaining = self.handle_scroll_by(remaining, async_executor)?;
            from = id;
        }
        Ok(())
    }

    fn automation_layout_bounds(
        &self,
        id: ElementId,
    ) -> crate::errors::Result<Option<AutomationBounds>> {
        let Some((x, y)) = self.global_pos.get(&id).copied() else {
            return Ok(None);
        };
        let (width, height) = self.tree.size(id)?;
        Ok(Some(AutomationBounds::new(x, y, width, height)))
    }
}

/// Mirror primary pointer release semantics without manufacturing mouse-down state. Native
/// accessibility invocation must reach both legacy click handlers and semantic activation handlers
/// when a control explicitly registered both contracts.
/// A coordinate-free semantic action needs no painted bounds. A legacy click requires an actual
/// center, so invalid/empty bounds reject the complete invocation before either callback runs.
fn accessibility_invocation_event(
    id: ElementId,
    bounds: AutomationBounds,
    clickable: bool,
    activatable: bool,
) -> anyhow::Result<Option<SceneEvent>> {
    let clicked = || -> anyhow::Result<SceneEvent> {
        let (x, y) = bounds.center().ok_or_else(|| {
            anyhow::anyhow!("accessibility click requires finite, nonempty control bounds")
        })?;
        Ok(SceneEvent::Clicked(Clicked {
            id,
            x,
            y,
            button: MouseButton::Left,
            modifiers: ModifiersState::empty(),
        }))
    };
    let activated = || {
        SceneEvent::Activated(Activated {
            id,
            source: ActivationSource::Accessibility,
        })
    };
    Ok(match (clickable, activatable) {
        (true, true) => Some(SceneEvent::MultiEvent(vec![clicked()?, activated()])),
        (true, false) => Some(clicked()?),
        (false, true) => Some(activated()),
        (false, false) => None,
    })
}

/// Automation drives frames outside native `RedrawRequested`, so its idle predicate must include
/// every continuous frame source that it is expected to settle. In particular, a completed frame
/// clears the redraw bit even when an animation still needs future frames.
fn frame_sources_pending(
    redraw_requested: bool,
    animations_running: bool,
    root_layout_missing: bool,
) -> bool {
    redraw_requested || animations_running || root_layout_missing
}

fn scroll_delta(viewport: AutomationBounds, point: (f32, f32)) -> Option<(f32, f32)> {
    let right = viewport.x + viewport.width;
    let bottom = viewport.y + viewport.height;
    if !(viewport.x.is_finite()
        && viewport.y.is_finite()
        && right.is_finite()
        && bottom.is_finite()
        && viewport.width > 0.0
        && viewport.height > 0.0)
    {
        return None;
    }
    // ScrollBy deltas are exact content-space movement requests. Keep the destination one logical
    // pixel inside the half-open right/bottom hit bounds; stopping on the edge would make a
    // successful scroll impossible to compose with an immediate center-point click.
    // ScrollBar paints at pixel-aligned offsets. Move at least one logical pixel (or one complete
    // subpixel viewport extent) so a target barely outside the leading edge cannot leave repeated
    // semantic attempts visually stagnant.
    let inset_x = viewport.width.min(1.0);
    let inset_y = viewport.height.min(1.0);
    let delta_x = if point.0 < viewport.x {
        (viewport.x - point.0).max(inset_x)
    } else if point.0 >= right {
        right - inset_x - point.0
    } else {
        0.0
    };
    let delta_y = if point.1 < viewport.y {
        (viewport.y - point.1).max(inset_y)
    } else if point.1 >= bottom {
        bottom - inset_y - point.1
    } else {
        0.0
    };
    (delta_x != 0.0 || delta_y != 0.0).then_some((delta_x, delta_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_animation_prevents_automation_idle_after_redraw_is_consumed() {
        assert!(frame_sources_pending(false, true, false));
        assert!(frame_sources_pending(true, false, false));
        assert!(frame_sources_pending(false, false, true));
        assert!(!frame_sources_pending(false, false, false));
    }

    #[test]
    fn scroll_delta_moves_inside_pixel_aligned_viewport_hit_bounds() {
        let viewport = AutomationBounds::new(10.0, 20.0, 100.0, 80.0);
        assert_eq!(scroll_delta(viewport, (50.0, 50.0)), None);
        assert_eq!(scroll_delta(viewport, (10.0, 20.0)), None);
        assert_eq!(scroll_delta(viewport, (50.0, 100.0)), Some((0.0, -1.0)));
        assert_eq!(scroll_delta(viewport, (110.0, 50.0)), Some((-1.0, 0.0)));
        assert_eq!(scroll_delta(viewport, (50.0, 120.0)), Some((0.0, -21.0)));
        assert_eq!(scroll_delta(viewport, (0.0, 10.0)), Some((10.0, 10.0)));
        assert_eq!(
            scroll_delta(viewport, (9.9, 19.9)),
            Some((1.0, 1.0)),
            "a subpixel leading-edge miss must still advance the pixel-aligned scroll offset"
        );
        assert_eq!(
            scroll_delta(viewport, (50.0, 2_500.0)),
            Some((0.0, -2_401.0))
        );
        assert_eq!(
            scroll_delta(AutomationBounds::new(0.0, 0.0, f32::NAN, 10.0), (1.0, 1.0)),
            None
        );
        assert_eq!(
            scroll_delta(AutomationBounds::new(0.0, 0.0, 0.5, 0.5), (0.5, 0.25)),
            Some((-0.5, 0.0))
        );
    }

    #[test]
    fn native_invocation_preserves_legacy_and_semantic_callback_contracts() {
        let id = ElementId::new(7);
        let bounds = AutomationBounds::new(2.0, 3.0, 2.0, 2.0);
        assert!(matches!(
            accessibility_invocation_event(id, bounds, true, false).unwrap(),
            Some(SceneEvent::Clicked(Clicked { id: event_id, .. })) if event_id == id
        ));
        assert!(matches!(
            accessibility_invocation_event(id, bounds, false, true).unwrap(),
            Some(SceneEvent::Activated(Activated { id: event_id, .. })) if event_id == id
        ));
        let Some(SceneEvent::MultiEvent(events)) =
            accessibility_invocation_event(id, bounds, true, true).unwrap()
        else {
            panic!("both invocation contracts must be dispatched together");
        };
        assert!(matches!(
            events.as_slice(),
            [SceneEvent::Clicked(_), SceneEvent::Activated(_)]
        ));
        assert!(
            accessibility_invocation_event(id, bounds, false, false)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn coordinate_free_accessibility_activation_does_not_fabricate_a_click_point() {
        let id = ElementId::new(7);
        for bounds in [
            AutomationBounds::default(),
            AutomationBounds::new(10.0, 20.0, 0.0, 30.0),
            AutomationBounds::new(f32::NAN, 20.0, 40.0, 30.0),
        ] {
            assert!(matches!(
                accessibility_invocation_event(id, bounds, false, true).unwrap(),
                Some(SceneEvent::Activated(Activated {
                    source: ActivationSource::Accessibility,
                    ..
                }))
            ));
            assert!(accessibility_invocation_event(id, bounds, true, false).is_err());
            assert!(accessibility_invocation_event(id, bounds, true, true).is_err());
            assert!(
                accessibility_invocation_event(id, bounds, false, false)
                    .unwrap()
                    .is_none()
            );
        }
        let event = accessibility_invocation_event(
            id,
            AutomationBounds::new(-1.0, -1.0, 2.0, 2.0),
            true,
            true,
        )
        .unwrap();
        assert!(
            matches!(event, Some(SceneEvent::MultiEvent(events)) if matches!(events[0], SceneEvent::Clicked(Clicked { x: 0.0, y: 0.0, .. })))
        );
    }
}
