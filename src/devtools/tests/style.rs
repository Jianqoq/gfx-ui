use super::*;

#[test]
fn primitive_style_override_targets_the_exact_shared_id_trace() {
    with_build_context(|ctx| {
        let mut root = TraceRows::build(ctx).unwrap();
        root.root.get_base_mut().set_size(100.0, 40.0);
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        let tree = describe_tree(root.as_ref(), ctx.tree, window_id).unwrap();
        let component = tree.elements[0].selection.clone();
        let primitive = tree.elements[1].selection.clone();
        let component_key = component.trace_key();
        assert_eq!(component.element_id, primitive.element_id);
        assert_eq!(component.trace_ordinal, 0);
        assert_eq!(primitive.trace_ordinal, 1);
        assert_eq!(
            session.set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5),
            Err(DevtoolsOverrideError::NoSelection)
        );

        session.select(component);
        assert_eq!(
            session.set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5),
            Err(DevtoolsOverrideError::UnsupportedProperty)
        );

        session.select(primitive);
        session
            .set_style_override(DevtoolsStyleProperty::RectRadiusTopLeft, 12.0)
            .unwrap();
        let mut target = DevtoolsTargetState {
            session: session.clone(),
            window_id,
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        };
        target.apply_style_overrides(root.as_mut()).unwrap();

        assert_eq!(
            root.root
                .devtools_style_snapshot()
                .value(DevtoolsStyleProperty::RectRadiusTopLeft),
            Some(12.0)
        );
        assert_eq!(
            root.rows[0]
                .devtools_style_snapshot()
                .value(DevtoolsStyleProperty::RectRadiusTopLeft),
            Some(0.0)
        );
        assert!(!root.root.contains_point((0.0, 0.0)).unwrap());

        session.inner.style_overrides.borrow_mut().insert(
            component_key,
            Rc::new(StyleOverrideEntry {
                values: FxHashMap::from_iter([(DevtoolsStyleProperty::RectOpacity, 0.25)]),
                clear_pending: false,
            }),
        );
        target.apply_style_overrides(root.as_mut()).unwrap();
        assert!(
            !session
                .inner
                .style_overrides
                .borrow()
                .contains_key(&component_key)
        );
    });
}

#[test]
fn text_style_override_preserves_and_restores_the_latest_state_binding() {
    with_build_context(|ctx| {
        let font_size = StateCell::new(14.0);
        let mut text = ElementText::build(ctx).unwrap();
        text.font_size(&font_size);
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        let selection = describe_tree(text.as_ref(), ctx.tree, window_id)
            .unwrap()
            .elements[0]
            .selection
            .clone();
        session.select(selection);
        session
            .set_style_override(DevtoolsStyleProperty::TextFontSize, 22.0)
            .unwrap();
        let mut target = DevtoolsTargetState {
            session: session.clone(),
            window_id,
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        };

        target.apply_style_overrides(text.as_mut()).unwrap();
        assert_eq!(text.get_font_size(), 22.0);
        font_size.set(18.0);
        assert_eq!(font_size.get_val(), 18.0);
        assert_eq!(text.get_font_size(), 22.0);

        assert!(session.clear_selected_overrides());
        session
            .set_style_override(DevtoolsStyleProperty::TextFontSize, 20.0)
            .unwrap();
        target.apply_style_overrides(text.as_mut()).unwrap();
        assert_eq!(text.get_font_size(), 20.0);

        assert!(session.clear_selected_overrides());
        target.apply_style_overrides(text.as_mut()).unwrap();
        assert_eq!(text.get_font_size(), 18.0);
        assert!(session.inner.style_overrides.borrow().is_empty());

        target
            .refresh_inspection_tree(text.as_mut(), ctx.tree)
            .unwrap();
        font_size.set(19.0);
        target
            .refresh_inspection_tree(text.as_mut(), ctx.tree)
            .unwrap();
        assert_eq!(
            session.style_value(DevtoolsStyleProperty::TextFontSize),
            Some(19.0)
        );
        assert_eq!(
            session.tree_state().get_ref().as_ref().unwrap().elements[0]
                .selection
                .style
                .value(DevtoolsStyleProperty::TextFontSize),
            Some(19.0),
            "the reusable tree row must not retain the pre-selection style snapshot"
        );
    });
}

#[test]
fn detaching_restores_authored_layout_and_primitive_style_then_discards_overrides() {
    with_build_context(|ctx| {
        let mut root = ElementRect::build(ctx).unwrap();
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        let selected = describe_tree(root.as_ref(), ctx.tree, window_id)
            .unwrap()
            .elements[0]
            .selection
            .clone();
        let element_id = selected.element_id;
        session.select(selected);
        session
            .set_layout_override(DevtoolsLayoutProperty::Width, 240.0)
            .unwrap();
        session
            .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.25)
            .unwrap();
        let mut target = DevtoolsTargetState {
            session: session.clone(),
            window_id,
            consumed_primary_press: false,
            tree_generation: None,
            trace_structure: None,
            style_override_work: Vec::new(),
        };

        target.restore_authored_layout(ctx.tree).unwrap();
        target.apply_layout_overrides(ctx.tree).unwrap();
        target.apply_style_overrides(root.as_mut()).unwrap();
        assert_eq!(
            ctx.tree.taffy_style(element_id).unwrap().size.width,
            Dimension::length(240.0)
        );
        assert_eq!(
            root.devtools_style_snapshot()
                .value(DevtoolsStyleProperty::RectOpacity),
            Some(0.25)
        );

        target.detach(root.as_mut(), ctx.tree).unwrap();

        assert_eq!(
            ctx.tree.taffy_style(element_id).unwrap().size.width,
            Dimension::auto()
        );
        assert_eq!(
            root.devtools_style_snapshot()
                .value(DevtoolsStyleProperty::RectOpacity),
            Some(1.0)
        );
        assert!(session.inner.overrides.borrow().is_empty());
        assert!(session.inner.style_overrides.borrow().is_empty());
        assert!(session.selection_state().get_ref().is_none());
    });
}
