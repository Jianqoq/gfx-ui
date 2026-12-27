//! Readable numeric values share the real native metadata owner, not the control's raw value.
use gfx_ui::{
    build::Widget,
    elements::Rect,
    layout::StyleExt,
    prelude::*,
    semantics::{
        AutomationValue, SemanticNumericRange, SemanticRole, SemanticText, SemanticsHandle,
    },
    testing::{settled_semantic_snapshot, with_build_context},
    var::{State, StateCell},
};
use std::{cell::Cell, rc::Rc};

#[test]
fn raw_numeric_value_and_readable_text_are_live_independent_immutable_snapshot_fields() {
    with_build_context(|ctx| {
        let mut slider = Rect::build(ctx).unwrap();
        let value = StateCell::new(25.0_f64);
        let text = State::new("25 start range".to_owned());
        slider
            .width(px(200.))
            .height(px(24.))
            .automation_id("numeric")
            .semantic_role(SemanticRole::Slider)
            .accessible_name("Price")
            .semantic_value(&value)
            .semantic_value_text(&text)
            .semantic_numeric_range(SemanticNumericRange::new(-10., 100.).unwrap());
        let first = settled_semantic_snapshot(slider.as_mut(), ctx, (300., 100.)).unwrap();
        let initial = first.unique_node_by_automation_id("numeric").unwrap();
        assert_eq!(initial.value, Some(AutomationValue::Number(25.)));
        assert_eq!(initial.value_text.as_deref(), Some("25 start range"));
        assert_eq!(initial.name.as_deref(), Some("Price"));
        assert!(!initial.value_settable);

        for readable in ["1\u{202f}234,5 début de plage", "٢٥ بداية النطاق", ""] {
            text.set(readable.to_owned());
            let next = settled_semantic_snapshot(slider.as_mut(), ctx, (300., 100.)).unwrap();
            let node = next.unique_node_by_automation_id("numeric").unwrap();
            assert_eq!(node.id, initial.id);
            assert_eq!(node.value_text.as_deref(), Some(readable));
            assert_eq!(node.value, Some(AutomationValue::Number(25.)));
            assert_eq!(node.numeric_range, initial.numeric_range);
        }
        value.set(30.);
        let next = settled_semantic_snapshot(slider.as_mut(), ctx, (300., 100.)).unwrap();
        let node = next.unique_node_by_automation_id("numeric").unwrap();
        assert_eq!(node.value, Some(AutomationValue::Number(30.)));
        assert_eq!(node.value_text.as_deref(), Some(""));
        assert_eq!(initial.value_text.as_deref(), Some("25 start range"));
        assert_eq!(initial.value, Some(AutomationValue::Number(25.)));

        slider.semantics_handle().clear_value_text();
        let cleared = settled_semantic_snapshot(slider.as_mut(), ctx, (300., 100.)).unwrap();
        let node = cleared.unique_node_by_automation_id("numeric").unwrap();
        assert_eq!(node.value_text, None);
        assert_eq!(node.value, Some(AutomationValue::Number(30.)));
        text.set("retired source".into());
        let retired = settled_semantic_snapshot(slider.as_mut(), ctx, (300., 100.)).unwrap();
        assert_eq!(
            retired
                .unique_node_by_automation_id("numeric")
                .unwrap()
                .value_text,
            None
        );
    });
}

#[test]
fn readable_value_alone_does_not_invent_a_role_numeric_value_domain_or_action() {
    with_build_context(|ctx| {
        let mut control = Rect::build(ctx).unwrap();
        control
            .width(px(100.))
            .height(px(24.))
            .semantic_value_text("25 start range");
        let snapshot = settled_semantic_snapshot(control.as_mut(), ctx, (200., 100.)).unwrap();
        assert_eq!(snapshot.nodes.len(), 1);
        let node = &snapshot.nodes[0];
        assert_eq!(node.role, SemanticRole::Generic);
        assert_eq!(node.value, None);
        assert_eq!(node.value_text.as_deref(), Some("25 start range"));
        assert_eq!(node.numeric_range, None);
        assert!(!node.value_settable && !node.focusable && !node.invokable && !node.clickable);
        control.semantics_handle().clear_value_text();
        assert!(
            settled_semantic_snapshot(control.as_mut(), ctx, (200., 100.))
                .unwrap()
                .nodes
                .is_empty()
        );
    });
}

#[test]
fn replacement_and_clear_release_old_sources_outside_borrows_and_keep_reentrant_updates() {
    struct Resource {
        metadata: SemanticsHandle,
        releases: Rc<Cell<u32>>,
    }
    impl Drop for Resource {
        fn drop(&mut self) {
            self.releases.set(self.releases.get() + 1);
            self.metadata.set_value_text("newer source from Drop");
        }
    }
    with_build_context(|ctx| {
        let mut control = Rect::build(ctx).unwrap();
        control
            .width(px(100.))
            .height(px(24.))
            .automation_id("value")
            .semantic_value(25.);
        let releases = Rc::new(Cell::new(0));
        for replace in [true, false] {
            let resource = Resource {
                metadata: control.semantics_handle(),
                releases: releases.clone(),
            };
            control.semantic_value_text(SemanticText::computed(move || {
                let _ = &resource;
                "old source".to_owned()
            }));
            if replace {
                control.semantic_value_text("outer replacement");
            } else {
                control.semantics_handle().clear_value_text();
            }
            let next = settled_semantic_snapshot(control.as_mut(), ctx, (200., 100.)).unwrap();
            assert_eq!(
                next.unique_node_by_automation_id("value")
                    .unwrap()
                    .value_text
                    .as_deref(),
                Some("newer source from Drop")
            );
        }
        assert_eq!(releases.get(), 2);
    });
}

#[test]
fn authored_value_text_conversion_can_read_and_update_its_owner_metadata() {
    struct Candidate {
        metadata: SemanticsHandle,
    }
    impl From<Candidate> for SemanticText {
        fn from(value: Candidate) -> Self {
            value.metadata.set_name("Converted source");
            "12 percent".into()
        }
    }
    with_build_context(|ctx| {
        let mut control = Rect::build(ctx).unwrap();
        control
            .width(px(100.))
            .height(px(24.))
            .automation_id("value")
            .semantic_value(12.);
        let candidate = Candidate {
            metadata: control.semantics_handle(),
        };
        control.semantic_value_text(candidate);
        let next = settled_semantic_snapshot(control.as_mut(), ctx, (200., 100.)).unwrap();
        let node = next.unique_node_by_automation_id("value").unwrap();
        assert_eq!(node.name.as_deref(), Some("Converted source"));
        assert_eq!(node.value_text.as_deref(), Some("12 percent"));
        assert_eq!(node.value, Some(AutomationValue::Number(12.)));
    });
}
