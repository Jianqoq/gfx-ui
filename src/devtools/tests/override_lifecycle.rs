use super::*;
use std::cell::RefCell;

#[test]
fn clearing_layout_before_another_edit_discards_all_previous_properties() {
    for enum_edit in [false, true] {
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        let mut tree = LayoutTree::new();
        let id = tree.new_leaf(Style::default()).unwrap();
        session.select(selection(window_id, id));
        let mut target =
            DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
        session
            .set_layout_override(DevtoolsLayoutProperty::Padding, 12.0)
            .unwrap();
        session
            .set_layout_override(DevtoolsLayoutProperty::Width, 200.0)
            .unwrap();
        target.apply_layout_overrides(&mut tree).unwrap();

        assert!(session.clear_selected_overrides());
        if enum_edit {
            session
                .set_layout_enum_override(DevtoolsLayoutEnumProperty::Display, 1)
                .unwrap();
        } else {
            session
                .set_layout_override(DevtoolsLayoutProperty::Width, 100.0)
                .unwrap();
        }
        target.restore_authored_layout(&mut tree).unwrap();
        target.apply_layout_overrides(&mut tree).unwrap();

        let style = tree.taffy_style(id).unwrap();
        assert_eq!(style.padding.left, LengthPercentage::length(0.0));
        assert_eq!(
            style.size.width,
            if enum_edit {
                Dimension::auto()
            } else {
                Dimension::length(100.0)
            }
        );
    }
}

#[test]
fn clearing_style_before_another_edit_replaces_the_primitive_layer() {
    for initially_applied in [false, true] {
        with_build_context(|ctx| {
            let mut rect = ElementRect::build(ctx).unwrap();
            let session = DevtoolsSession::new();
            let window_id = PlatformWindowId::next().unwrap();
            session.select(
                describe_tree(rect.as_ref(), ctx.tree, window_id)
                    .unwrap()
                    .elements[0]
                    .selection
                    .clone(),
            );
            let mut target =
                DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
            session
                .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.25)
                .unwrap();
            session
                .set_style_override(DevtoolsStyleProperty::RectRadiusTopLeft, 12.0)
                .unwrap();
            if initially_applied {
                target.apply_style_overrides(rect.as_mut()).unwrap();
            }

            assert!(session.clear_selected_overrides());
            session
                .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5)
                .unwrap();
            target.apply_style_overrides(rect.as_mut()).unwrap();

            let style = rect.devtools_style_snapshot();
            assert_eq!(style.value(DevtoolsStyleProperty::RectOpacity), Some(0.5));
            assert_eq!(
                style.value(DevtoolsStyleProperty::RectRadiusTopLeft),
                Some(0.0)
            );
        });
    }
}

#[test]
fn style_setter_callbacks_can_add_an_edit_for_the_next_frame() {
    with_build_context(|ctx| {
        let mut widget = StyleCallbackWidget::build(ctx).unwrap();
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        session.select(
            describe_tree(widget.as_ref(), ctx.tree, window_id)
                .unwrap()
                .elements[0]
                .selection
                .clone(),
        );
        let mut target =
            DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
        session
            .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5)
            .unwrap();
        widget.on_set = Some(Box::new({
            let session = session.clone();
            move || {
                session
                    .set_style_override(DevtoolsStyleProperty::RectRadiusTopLeft, 12.0)
                    .unwrap()
            }
        }));

        target.apply_style_overrides(widget.as_mut()).unwrap();
        target.apply_style_overrides(widget.as_mut()).unwrap();

        let style = widget.devtools_style_snapshot();
        assert_eq!(style.value(DevtoolsStyleProperty::RectOpacity), Some(0.5));
        assert_eq!(
            style.value(DevtoolsStyleProperty::RectRadiusTopLeft),
            Some(12.0)
        );
    });
}

#[test]
fn style_setter_callbacks_can_clear_then_replace_the_pending_edits() {
    with_build_context(|ctx| {
        let mut widget = StyleCallbackWidget::build(ctx).unwrap();
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        session.select(
            describe_tree(widget.as_ref(), ctx.tree, window_id)
                .unwrap()
                .elements[0]
                .selection
                .clone(),
        );
        let mut target =
            DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
        session
            .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5)
            .unwrap();
        session
            .set_style_override(DevtoolsStyleProperty::RectRadiusTopLeft, 12.0)
            .unwrap();
        widget.on_set = Some(Box::new({
            let session = session.clone();
            move || {
                assert!(session.clear_selected_overrides());
                session
                    .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.75)
                    .unwrap();
            }
        }));

        target.apply_style_overrides(widget.as_mut()).unwrap();
        target.apply_style_overrides(widget.as_mut()).unwrap();

        let style = widget.devtools_style_snapshot();
        assert_eq!(style.value(DevtoolsStyleProperty::RectOpacity), Some(0.75));
        assert_eq!(
            style.value(DevtoolsStyleProperty::RectRadiusTopLeft),
            Some(0.0)
        );
    });
}

#[test]
fn clearing_a_primitive_preserves_edits_added_by_its_clear_callback() {
    with_build_context(|ctx| {
        let mut widget = StyleCallbackWidget::build(ctx).unwrap();
        let session = DevtoolsSession::new();
        let window_id = PlatformWindowId::next().unwrap();
        session.select(
            describe_tree(widget.as_ref(), ctx.tree, window_id)
                .unwrap()
                .elements[0]
                .selection
                .clone(),
        );
        let mut target =
            DevtoolsTargetState::for_pointer_routing_test(session.clone(), window_id, false);
        session
            .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.5)
            .unwrap();
        target.apply_style_overrides(widget.as_mut()).unwrap();
        assert!(session.clear_selected_overrides());
        widget.on_clear = Some(Box::new({
            let session = session.clone();
            move || {
                session
                    .set_style_override(DevtoolsStyleProperty::RectOpacity, 0.75)
                    .unwrap()
            }
        }));

        target.apply_style_overrides(widget.as_mut()).unwrap();
        target.apply_style_overrides(widget.as_mut()).unwrap();

        assert_eq!(
            widget
                .devtools_style_snapshot()
                .value(DevtoolsStyleProperty::RectOpacity),
            Some(0.75)
        );
    });
}

#[test]
fn target_removal_observers_see_no_retired_selection_or_edit_owner() {
    let session = DevtoolsSession::new();
    let window_id = PlatformWindowId::next().unwrap();
    let selected = selection(window_id, ElementId::new(12));
    session.select(selected.clone());
    session.set_hovered(Some(selected));
    let result = Rc::new(RefCell::new(None));
    let _watch = session.hovered_state().watch({
        let session = session.clone();
        let result = result.clone();
        move || {
            *result.borrow_mut() =
                Some(session.set_layout_override(DevtoolsLayoutProperty::Width, 10.0));
        }
    });

    session.unregister_target(window_id);

    assert_eq!(
        *result.borrow(),
        Some(Err(DevtoolsOverrideError::NoSelection))
    );
    assert!(session.inner.overrides.borrow().is_empty());
}

#[derive(crate::macros::WidgetTrace)]
struct StyleCallbackWidget {
    #[widget_trace]
    root: Box<ElementRect>,
    on_set: Option<Box<dyn FnOnce()>>,
    on_clear: Option<Box<dyn FnOnce()>>,
}

impl Widget for StyleCallbackWidget {
    fn root(&self) -> &impl Widget {
        self.root.as_ref()
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self.root.as_mut()
    }
    fn build(ctx: &mut crate::build::BuildContext) -> crate::errors::Result<Box<Self>> {
        Ok(Box::new(Self {
            root: ElementRect::build(ctx)?,
            on_set: None,
            on_clear: None,
        }))
    }
    fn hit_test(
        &self,
        result: &mut crate::hit_test::result::BoxHitTestResult,
        pos: (f32, f32),
        clip: Option<&crate::interaction::spatial_index::ClipRegion>,
    ) -> crate::errors::Result<bool> {
        self.root.hit_test(result, pos, clip)
    }
    fn contains_point(&self, pos: (f32, f32)) -> crate::errors::Result<bool> {
        self.root.contains_point(pos)
    }
    fn before_compute_layout(
        &mut self,
        ctx: &mut crate::build::BuildContext,
        visible: bool,
    ) -> crate::errors::Result<bool> {
        self.root.before_compute_layout(ctx, visible)
    }
    fn after_compute_layout(
        &mut self,
        ctx: &mut crate::scene::scene_ctx::SceneCtx,
    ) -> crate::errors::Result<crate::build::SceneInfo> {
        self.root.after_compute_layout(ctx)
    }
    fn render(&mut self, ctx: &mut crate::core::RenderCtx<'_>) -> crate::build::Recording {
        self.root.render(ctx)
    }
    fn drop_widget(&mut self, ctx: &mut crate::build::BuildContext) -> crate::errors::Result<()> {
        self.root.drop_widget(ctx)
    }
    fn drop_events(&mut self, ctx: &mut crate::build::BuildContext) -> crate::errors::Result<()> {
        self.root.drop_events(ctx)
    }
    fn drop_animations(
        &mut self,
        ctx: &mut crate::build::BuildContext,
    ) -> crate::errors::Result<()> {
        self.root.drop_animations(ctx)
    }
    fn devtools_style_snapshot(&self) -> DevtoolsStyleSnapshot {
        self.root.devtools_style_snapshot()
    }
    fn set_devtools_style_override(
        &mut self,
        property: DevtoolsStyleProperty,
        value: f32,
    ) -> Result<(), DevtoolsOverrideError> {
        self.root.set_devtools_style_override(property, value)?;
        if let Some(callback) = self.on_set.take() {
            callback();
        }
        Ok(())
    }
    fn clear_devtools_style_overrides(&mut self) {
        self.root.clear_devtools_style_overrides();
        if let Some(callback) = self.on_clear.take() {
            callback();
        }
    }
}
