//! Platform-neutral accessibility actions and semantic-tree conversion.
//!
//! Native adapters consume immutable semantic snapshots rather than borrowing the live widget
//! tree. Native accessibility APIs may call providers from a different thread; actions are sent
//! back to the UI thread through [`AccessibilityAction`].

mod tree;

pub(crate) use tree::AccessibilityTree;

use accesskit::{Action, ActionData, ActionRequest};

use crate::semantics::{AutomationNodeId, AutomationValue};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AccessibilityAction {
    pub target: AutomationNodeId,
    pub kind: AccessibilityActionKind,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AccessibilityActionKind {
    Focus,
    Activate,
    Expand,
    Collapse,
    SetValue(AutomationValue),
}

impl AccessibilityActionKind {
    pub(crate) fn is_available(&self, node: &crate::semantics::AutomationNode) -> bool {
        // ARIA-disabled spans retain focus capability; semantic disabling only blocks mutations.
        if node.disabled && !matches!(self, Self::Focus) {
            return false;
        }
        match self {
            Self::Focus => node.focusable,
            Self::Activate => node.invokable,
            Self::Expand => node.expandable && node.expanded == Some(false),
            Self::Collapse => node.expandable && node.expanded == Some(true),
            Self::SetValue(_) => node.value_settable,
        }
    }
}

pub(crate) fn action_from_request(request: ActionRequest) -> Option<AccessibilityAction> {
    let kind = match (request.action, request.data) {
        (Action::Focus, _) => AccessibilityActionKind::Focus,
        (Action::Click, _) => AccessibilityActionKind::Activate,
        (Action::Expand, _) => AccessibilityActionKind::Expand,
        (Action::Collapse, _) => AccessibilityActionKind::Collapse,
        (Action::SetValue, Some(ActionData::Value(value))) => {
            AccessibilityActionKind::SetValue(value.to_string().into())
        }
        (Action::SetValue, Some(ActionData::NumericValue(value))) if value.is_finite() => {
            AccessibilityActionKind::SetValue(value.into())
        }
        _ => return None,
    };
    Some(AccessibilityAction {
        target: AutomationNodeId(request.target_node.0),
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{NodeId, TreeId};

    fn request(action: Action, data: Option<ActionData>) -> ActionRequest {
        ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data,
        }
    }

    #[test]
    fn native_actions_share_one_platform_neutral_mapping() {
        for (action, kind) in [
            (Action::Focus, AccessibilityActionKind::Focus),
            (Action::Click, AccessibilityActionKind::Activate),
            (Action::Expand, AccessibilityActionKind::Expand),
            (Action::Collapse, AccessibilityActionKind::Collapse),
        ] {
            assert_eq!(
                action_from_request(request(action, None)),
                Some(AccessibilityAction {
                    target: AutomationNodeId(42),
                    kind,
                })
            );
        }
        assert_eq!(
            action_from_request(request(
                Action::SetValue,
                Some(ActionData::NumericValue(0.75))
            )),
            Some(AccessibilityAction {
                target: AutomationNodeId(42),
                kind: AccessibilityActionKind::SetValue(AutomationValue::Number(0.75)),
            })
        );
        assert_eq!(
            action_from_request(request(
                Action::SetValue,
                Some(ActionData::Value("hello".into()))
            )),
            Some(AccessibilityAction {
                target: AutomationNodeId(42),
                kind: AccessibilityActionKind::SetValue(AutomationValue::Text("hello".into())),
            })
        );
        assert!(action_from_request(request(Action::SetValue, None)).is_none());
        assert!(
            action_from_request(request(
                Action::SetValue,
                Some(ActionData::NumericValue(f64::NAN))
            ))
            .is_none()
        );
        assert!(action_from_request(request(Action::SetTextSelection, None)).is_none());
    }
    #[test]
    fn aria_disabled_focusable_controls_accept_native_focus_but_no_mutation_actions() {
        use crate::{
            build::Widget,
            elements::Rect,
            layout::StyleExt,
            prelude::*,
            testing::{semantic_snapshot, with_build_context},
        };
        with_build_context(|ctx| {
            let mut control = Rect::build(ctx).unwrap();
            control
                .width(px(16.0))
                .height(px(16.0))
                .semantic_disabled(true);
            control.on_focused(ctx, |_| Ok(()));
            control.on_activated(ctx, |_| Ok(()));
            let snapshot = semantic_snapshot(control.as_mut(), ctx, (100.0, 100.0)).unwrap();
            let node = &snapshot.nodes[0];
            assert!(node.disabled);
            assert!(node.focusable);
            assert!(AccessibilityActionKind::Focus.is_available(node));
            for kind in [
                AccessibilityActionKind::Activate,
                AccessibilityActionKind::Expand,
                AccessibilityActionKind::Collapse,
                AccessibilityActionKind::SetValue(1.0.into()),
            ] {
                assert!(!kind.is_available(node));
            }
            control.set_enabled(false);
            let disabled = semantic_snapshot(control.as_mut(), ctx, (100.0, 100.0)).unwrap();
            assert!(!AccessibilityActionKind::Focus.is_available(&disabled.nodes[0]));
        });
    }
}
