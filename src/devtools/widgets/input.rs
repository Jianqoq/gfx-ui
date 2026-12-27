use gfx_ui::{
    Brush, Color,
    app::SceneCtx,
    build::{BuildContext, Clippable, ElementSetup, SceneInfo, Widget},
    core::RenderCtx,
    elements::{Rect, ScrollBarX, ScrollBarY, Text, TextSelectionHandle},
    hit_test::result::BoxHitTestResult,
    input::CursorIcon,
    interaction::{
        edge_auto_scroll::{EdgeAutoScroll, EdgeAutoScrollOptions, EdgeScrollAxis},
        spatial_index::ClipRegion,
    },
    layout::StyleExt,
    lib::{cosmic_text::Buffer, peniko::kurbo::Affine, taffy},
    prelude::{pct, px},
    props::{BorderRadius, BorderWidths, RectProps},
    semantics::SemanticRole,
    text::TextWrap,
    var::{Derived, DerivedCell, State, StateCell, WatchHandle},
};
#[cfg(test)]
use gfx_ui::{elements::TextSelection, lib::cosmic_text::Cursor};
use std::rc::Rc;

mod commands;
mod edit_controller;
mod editor;
mod history;
mod interaction;
mod password;
#[cfg(test)]
mod password_tests;
mod selection_drag;

pub use commands::InputCommands;
use edit_controller::EditController;

use editor::{buffer_to_string, derive_display_brush, derive_display_text, sync_display_buffer};

/// UI-thread validation/change callback shared by Input-based components.
pub type InputChangeHandler = Rc<dyn Fn(&str) -> Result<(), String>>;
/// UI-thread submission callback shared by Input-based components.
pub type InputSubmitHandler = Rc<dyn Fn(&str) -> Result<(), String>>;
pub(crate) type InputCandidateFilter = Rc<dyn Fn(&str) -> bool>;

/// Cross-axis alignment shared by product components that use Input as a single-line field.
pub(crate) const fn single_line_input_alignment() -> taffy::AlignItems {
    taffy::AlignItems::SAFE_CENTER
}

/// Editable single-line text input.
#[derive(gfx_ui::macros::WidgetTrace)]
pub struct Input {
    #[widget_trace]
    pub bg: std::boxed::Box<Rect>,
    #[widget_trace]
    content_viewport: std::boxed::Box<Rect>,
    #[widget_trace]
    pub text: std::boxed::Box<Text>,
    #[widget_trace]
    pub scroll_v: std::boxed::Box<ScrollBarY>,
    #[widget_trace]
    pub scroll_h: std::boxed::Box<ScrollBarX>,
    caret_props: RectProps,

    pub value: State<String>,
    buffer: State<Buffer>,
    pub placeholder: State<String>,
    pub placeholder_color: State<Brush>,
    pub text_color: State<Brush>,
    pub caret_color: State<Brush>,
    pub selection_color: State<Brush>,
    pub focused: StateCell<bool>,
    selection: TextSelectionHandle,
    buffer_dirty: StateCell<bool>,
    pub validation_error: State<Option<String>>,

    caret_pos: StateCell<Option<(f32, f32, f32, f32)>>,
    _using_placeholder: DerivedCell<bool>,
    display_value: Derived<String>,
    display_text: Derived<String>,
    display_color: Derived<Brush>,
    display_buffer_binding: Option<WatchHandle>,
    edit_controller: EditController,
    commands: InputCommands,
    _edit_bindings: Vec<WatchHandle>,
    edit_enabled_binding: WatchHandle,
    interaction_enabled_binding: WatchHandle,
    selection_auto_scroll: EdgeAutoScroll,

    /// IME 组合中但尚未提交的候选文字
    pub preedit: State<Option<String>>,
}
impl StyleExt for Input {
    fn style_mut(&mut self) -> &mut gfx_ui::layout::Style {
        self.bg.style_mut()
    }
    fn style(&self) -> &gfx_ui::layout::Style {
        self.bg.style()
    }
}
impl Widget for Input {
    fn root(&self) -> &impl Widget {
        self.bg.as_ref()
    }
    fn root_mut(&mut self) -> &mut impl Widget {
        self.bg.as_mut()
    }

    fn bind_interaction_transform(&mut self, transform: &StateCell<Affine>) {
        self.bg.bind_interaction_transform(transform);
        self.content_viewport.bind_interaction_transform(transform);
        self.text.bind_interaction_transform(transform);
        self.scroll_v.bind_interaction_transform(transform);
        self.scroll_h.bind_interaction_transform(transform);
    }
    fn set_enabled(&self, enabled: bool) {
        self.bg.set_enabled(enabled);
        if !enabled {
            self.selection_auto_scroll.cancel();
        }
        // Input-owned commands can also be invoked from an external Button or menu after focus
        // moves away. Keep their public availability aligned with the component contract so a
        // disabled editor cannot still be mutated through that direct command path.
        self.edit_controller.set_enabled(enabled);
    }
    fn build(build_ctx: &mut BuildContext) -> gfx_ui::errors::Result<std::boxed::Box<Self>> {
        build_ctx.construct(|build_ctx| {
            let mut text = Text::build(build_ctx)?;
            text.wrap(TextWrap::None);
            text.flex_shrink(0.0);
            let selection = text.selection_handle();
            let buffer = State::new(text.get_buffer().clone());
            let value = State::new(String::new());
            let placeholder = State::new(String::new());
            let placeholder_color = State::new(Brush::Solid(Color::default()));
            let text_color = State::new(Brush::Solid(Color::default()));
            let caret_color = State::new(Brush::Solid(Color::default()));
            let selection_color = selection.color_state();
            let focused = StateCell::new(false);
            let buffer_dirty = StateCell::new(true);
            let validation_error = State::new(None);
            let using_placeholder = value.selector_cell(|value| value.is_empty());
            let password = StateCell::new(false);
            let display_value = password::derive_value(&value, &password);
            let display_text = derive_display_text(display_value.as_state(), &placeholder);
            let display_color =
                derive_display_brush(&using_placeholder, &text_color, &placeholder_color);

            let mut caret_props = RectProps::default();
            caret_props.bind_brush_state(&caret_color);

            let preedit = State::new(None);
            let mut edit_controller = EditController::new(
                &buffer,
                &buffer_dirty,
                &value,
                &selection,
                &preedit,
                &validation_error,
            );
            edit_controller.bind_password(&password);
            let commands = InputCommands::new(&edit_controller);
            let edit_bindings = edit_controller.bindings();
            let mut content_viewport = Rect::build(build_ctx)?;
            // Rect clipping intentionally stops at the inner border, while Input padding defines the
            // editable content box. A fixed nested viewport fixes that root mismatch for text, its
            // selection, and the caret without changing the outer rounded-border clip.
            content_viewport
                .width(pct(100.0))
                .height(pct(100.0))
                .min_width(px(0.0))
                .min_height(px(0.0))
                .flex_shrink(1.0)
                .align_items(single_line_input_alignment());
            let scroll_h = ScrollBarX::build(build_ctx)?;
            let horizontal_scroll = scroll_h.controller();
            let bg = Rect::build(build_ctx)?;
            let selection_auto_scroll = EdgeAutoScroll::build(
                build_ctx,
                bg.as_ref(),
                EdgeAutoScrollOptions::default()
                    .axis(EdgeScrollAxis::Horizontal)
                    .area(content_viewport.as_ref()),
                move |x, _| horizontal_scroll.scroll_by(x).map(|_| ()),
            );
            let ret = std::boxed::Box::new(Self {
                text,
                value,
                buffer,
                placeholder,
                placeholder_color,
                bg,
                content_viewport,
                scroll_v: ScrollBarY::build(build_ctx)?,
                scroll_h,
                text_color,
                caret_color,
                selection_color,
                focused,
                selection,
                buffer_dirty,
                validation_error,
                caret_props,
                caret_pos: StateCell::new(None),
                _using_placeholder: using_placeholder,
                display_value,
                display_text,
                display_color,
                display_buffer_binding: None,
                preedit,
                edit_controller,
                commands,
                _edit_bindings: edit_bindings,
                edit_enabled_binding: WatchHandle::default(),
                interaction_enabled_binding: WatchHandle::default(),
                selection_auto_scroll,
            });
            build_ctx.tree.set_children(
                ret.bg.id(),
                &[
                    ret.content_viewport.id(),
                    ret.scroll_v.id(),
                    ret.scroll_h.id(),
                ],
            )?;
            build_ctx
                .tree
                .set_children(ret.content_viewport.id(), &[ret.text.id()])?;
            Ok(ret)
        })
    }
    fn after_compute_layout(
        &mut self,
        scene_ctx: &mut SceneCtx<'_>,
    ) -> gfx_ui::errors::Result<SceneInfo> {
        let parent_pos = scene_ctx.parent_pos;
        let SceneInfo { x: bg_x, y: bg_y } = self
            .bg
            .after_compute_layout(&mut scene_ctx.child_ctx(parent_pos))?;
        let SceneInfo {
            x: viewport_x,
            y: viewport_y,
        } = self
            .content_viewport
            .after_compute_layout(&mut scene_ctx.child_ctx((bg_x, bg_y)))?;
        let viewport_size = self.content_viewport.get_size();
        let intrinsic_size = scene_ctx.tree.content_size(self.content_viewport.id())?;
        let content_size = (
            intrinsic_size.0.max(viewport_size.0),
            intrinsic_size.1.max(viewport_size.1),
        );
        self.scroll_h
            .set_metrics(viewport_size, content_size, None)?;
        self.scroll_v
            .set_metrics(viewport_size, content_size, None)?;
        self.text.after_compute_layout(&mut scene_ctx.child_ctx((
            viewport_x - self.scroll_h.get_offset(),
            viewport_y - self.scroll_v.get_offset(),
        )))?;
        // A captured pointer does not emit another Dragging event while it remains stationary.
        // Consume the animation tick only after translated Text layout so hit testing extends the
        // selection through newly revealed glyphs instead of reusing the previous frame's origin.
        if let Some((x, y)) = self.selection_auto_scroll.take_tick_position() {
            self.selection.extend_to(x, y);
        }
        self.buffer.set(self.text.get_buffer().clone());
        if self.focused.get_val()
            && scene_ctx.show_caret
            && let Some(caret_pos) = self.selection.caret_rect(
                self.text.get_line_height(),
                self.caret_props.get_size().0.max(1.0),
            )
        {
            self.caret_pos.set(Some(caret_pos));
            self.caret_props.set_global_pos(caret_pos.0, caret_pos.1);
            self.caret_props.set_size(caret_pos.2, caret_pos.3);
        }
        self.scroll_v
            .after_compute_layout(&mut scene_ctx.child_ctx((viewport_x, viewport_y)))?;
        self.scroll_h
            .after_compute_layout(&mut scene_ctx.child_ctx((viewport_x, viewport_y)))?;
        let text_content_size = scene_ctx.tree.content_size(self.id())?;
        self.get_base_mut().set_content_size(text_content_size);
        Ok(SceneInfo {
            x: parent_pos.0,
            y: parent_pos.1,
        })
    }
    fn render(&mut self, render_ctx: &mut RenderCtx<'_>) -> gfx_ui::build::Recording {
        use gfx_ui::build::RecordingResultExt as _;
        let is_visible = self.is_visible();
        // Paint the background before opening its rounded inner-border clip. The nested content
        // clip then reserves authored padding for every editable overlay, not only glyph paint.
        render_ctx.render_widget(self.bg.as_mut())?;
        if !self.bg.begin_clip(render_ctx).recording()? {
            return std::ops::ControlFlow::Continue(());
        }
        render_ctx.render_widget(self.content_viewport.as_mut())?;
        if self.content_viewport.begin_clip(render_ctx).recording()? {
            if self.focused.get_val()
                && render_ctx.show_caret
                && let Some(caret_pos) = self
                    .selection
                    .caret_rect(self.text.get_line_height(), self.caret_props.get_size().0)
            {
                self.caret_props
                    .set_global_pos((caret_pos.0 + 1.0).floor(), caret_pos.1);
                self.caret_props.set_size(caret_pos.2, caret_pos.3);
                gfx_ui::props::draw_rect_props(&mut self.caret_props, is_visible, render_ctx)
                    .recording()?;
            }
            render_ctx.render_widget(self.text.as_mut())?;
            self.content_viewport.end_clip(render_ctx).recording()?;
        }
        render_ctx.render_widget(self.scroll_v.as_mut())?;
        render_ctx.render_widget(self.scroll_h.as_mut())?;
        self.bg.end_clip(render_ctx).recording()?;
        std::ops::ControlFlow::Continue(())
    }
    fn before_compute_layout(
        &mut self,
        build_ctx: &mut BuildContext,
        parent_visible: bool,
    ) -> gfx_ui::errors::Result<bool> {
        if self.edit_controller.is_password() && !password::valid_text(&self.value.get_ref()) {
            return Err(anyhow::anyhow!("Password input requires single-line text").into());
        }
        if self.buffer_dirty.get_val() {
            let text = {
                let buffer = self.buffer.get_ref();
                buffer_to_string(&buffer)
            };
            self.text.set_buffer(&text);
            self.text.mark_edited();
            self.buffer_dirty.set(false);
        }
        let bg_visible = self.bg.before_compute_layout(build_ctx, parent_visible)?;
        if !bg_visible {
            self.selection_auto_scroll.stop_from_build(build_ctx);
        }
        let viewport_visible = self
            .content_viewport
            .before_compute_layout(build_ctx, bg_visible)?;
        self.text
            .before_compute_layout(build_ctx, viewport_visible)?;
        self.scroll_v.before_compute_layout(build_ctx, bg_visible)?;
        self.scroll_h.before_compute_layout(build_ctx, bg_visible)?;
        Ok(parent_visible && self.is_visible())
    }
    fn drop_widget(&mut self, build_ctx: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.selection_auto_scroll.stop_from_build(build_ctx);
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.text.as_mut().drop_widget(build_ctx));
        errors.record(self.content_viewport.as_mut().drop_widget(build_ctx));
        errors.record(self.scroll_v.as_mut().drop_widget(build_ctx));
        errors.record(self.scroll_h.as_mut().drop_widget(build_ctx));
        errors.record(self.bg.as_mut().drop_widget(build_ctx));
        errors.finish()
    }
    fn drop_events(&mut self, build_context: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.selection_auto_scroll.stop_from_build(build_context);
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.text.as_mut().drop_events(build_context));
        errors.record(self.content_viewport.as_mut().drop_events(build_context));
        errors.record(self.scroll_v.as_mut().drop_events(build_context));
        errors.record(self.scroll_h.as_mut().drop_events(build_context));
        errors.record(self.bg.as_mut().drop_events(build_context));
        errors.finish()
    }
    fn drop_animations(&mut self, build_context: &mut BuildContext) -> gfx_ui::errors::Result<()> {
        self.selection_auto_scroll.stop_from_build(build_context);
        let mut errors = gfx_ui::errors::TeardownErrors::default();
        errors.record(self.text.as_mut().drop_animations(build_context));
        errors.record(
            self.content_viewport
                .as_mut()
                .drop_animations(build_context),
        );
        errors.record(self.scroll_v.as_mut().drop_animations(build_context));
        errors.record(self.scroll_h.as_mut().drop_animations(build_context));
        errors.record(self.bg.as_mut().drop_animations(build_context));
        errors.finish()
    }

    fn contains_point(&self, pos: (f32, f32)) -> gfx_ui::errors::Result<bool> {
        self.bg.contains_point(pos)
    }

    fn hit_test(
        &self,
        result: &mut BoxHitTestResult,
        pos: (f32, f32),
        clip_region: Option<&ClipRegion>,
    ) -> gfx_ui::errors::Result<bool> {
        // Input replaces the clip passed to its scrollbars with the smaller editable viewport,
        // but the point must first survive the clip inherited from every ancestor.
        if result.ignores_subtree(self.id())
            || clip_region.is_some_and(|clip| !clip.region.contains_point(pos.0, pos.1))
            || !self.bg.box_hit_test(pos)?
        {
            return Ok(false);
        }
        let content_clip_region = self.content_viewport.get_clip_region()?;

        if self
            .scroll_h
            .hit_test(result, pos, Some(&content_clip_region))?
        {
            return Ok(true);
        }
        if self
            .scroll_v
            .hit_test(result, pos, Some(&content_clip_region))?
        {
            return Ok(true);
        }

        self.bg.hit_test(result, pos, clip_region)
    }
}

pub struct InputEventArgs {
    pub on_change: Option<InputChangeHandler>,
    pub on_submit: Option<InputSubmitHandler>,
}

impl ElementSetup for Input {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = ();
    type EventArgs<'a> = InputEventArgs;
    fn setup_styles(self: &mut Box<Self>, _: Self::StyleArgs<'_>) -> gfx_ui::errors::Result<()> {
        self.bind_display_state();
        self.bg.cursor_icon(CursorIcon::Text);
        self.bg
            .semantic_role(SemanticRole::TextField)
            .semantic_value(self.display_value.as_state());
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: Self::EventArgs<'_>,
    ) -> gfx_ui::errors::Result<()> {
        self.setup_input_events(ctx, args)
    }
}
impl Input {
    #[cfg(test)]
    pub fn value(&mut self, value: impl Into<String>) -> &mut Self {
        self.value.set_if_changed(value.into());
        self
    }

    pub(crate) fn set_candidate_filter(&self, filter: Option<InputCandidateFilter>) {
        self.edit_controller.set_candidate_filter(filter);
    }

    fn bind_display_state(&mut self) {
        self.text.color(&self.display_color);
        sync_display_buffer(&self.buffer, &self.display_text);
        self.buffer_dirty.set(true);

        let buffer = self.buffer.clone();
        let display_text = self.display_text.clone();
        let buffer_dirty = self.buffer_dirty.clone();
        self.display_buffer_binding = Some(self.display_text.watch(move || {
            sync_display_buffer(&buffer, &display_text);
            buffer_dirty.set(true);
        }));
    }
    /// Obscure paint and semantics and disable copying, cutting, and text history.
    /// Configure this before populating a sensitive value. Plaintext remains only in editing state.
    #[cfg(test)]
    pub fn password(&mut self, password: bool) -> &mut Self {
        self.edit_controller.set_password(password);
        self
    }

    pub fn value_state(&self) -> State<String> {
        self.value.clone()
    }

    /// Placeholder text color.
    pub fn placeholder_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.placeholder_color.set(brush.into());
        self
    }
    /// Editable text color.
    pub fn text_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.text_color.set(brush.into());
        self
    }
    /// Caret color.
    pub fn caret_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.caret_color.set(brush.into());
        self.bg.get_base().request_redraw();
        self
    }
    /// Caret width.
    #[cfg(test)]
    pub fn caret_width(&mut self, caret_width: f32) {
        self.caret_props
            .set_size(caret_width, self.caret_props.get_size().1);
    }
    /// Selection highlight color.
    pub fn selection_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.selection_color.set(brush.into());
        self.bg.get_base().request_redraw();
        self
    }
    /// Stable identifier exposed to UI automation.
    #[cfg(test)]
    pub fn automation_id(&mut self, automation_id: impl Into<String>) -> &mut Self {
        self.bg.automation_id(automation_id);
        self
    }

    /// Keep editing commands and pointer/keyboard interaction aligned with reactive availability.
    pub fn bind_enabled(&mut self, enabled: &StateCell<bool>) -> &mut Self {
        self.set_enabled(enabled.get_val());
        self.edit_enabled_binding = self.edit_controller.bind_enabled(enabled);
        let interaction = self.bg.interaction_handle();
        let selection_auto_scroll = self.selection_auto_scroll.clone();
        self.interaction_enabled_binding = enabled.watch(move |enabled| {
            interaction.set_enabled(enabled);
            if !enabled {
                selection_auto_scroll.cancel();
            }
        });
        self
    }
    /// Editable text font size.
    pub fn font_size(&mut self, font_size: f32) -> &mut Self {
        self.text.font_size(font_size);
        self
    }
    /// Input background color.
    pub fn background(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.bg.color(brush.into());
        self
    }
    /// Input border color.
    pub fn border_color(&mut self, brush: impl Into<Brush>) -> &mut Self {
        self.bg.border_color(brush.into());
        self
    }
    /// Border width.
    pub fn border_width(&mut self, width: f32) -> &mut Self {
        self.bg.border_widths(BorderWidths::all(width));
        self
    }
    /// Corner radius.
    pub fn radius(&mut self, radius: f32) -> &mut Self {
        self.bg.border_radius(BorderRadius::all(radius));
        self
    }

    fn setup_input_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        args: InputEventArgs,
    ) -> gfx_ui::errors::Result<()> {
        interaction::wire_input_events(self, ctx, args)
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gfx_ui::{
        hit_test::result::BoxHitTestResult,
        interaction::{hit_test::rect::Rect as HitRect, spatial_index::Region},
        prelude::px,
        props::BorderRadius,
        testing::{semantic_snapshot, with_build_context},
    };

    use super::*;

    const LONG_INPUT_VALUE: &str =
        "2024-01-01T00:00:00Z → 2025-01-01T00:00:00Z with additional content";
    const BREAKABLE_LONG_INPUT_VALUE: &str =
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu";

    fn configure_bounded_long_input(input: &mut Box<Input>) {
        input.setup_styles(()).unwrap();
        input
            .width(px(260.0))
            .height(px(28.0))
            .border(px(1.0))
            .pad_left(px(10.0))
            .pad_right(px(14.0));
        input.border_width(1.0);
        input.bg.translate(Affine::translate((37.0_f64, 19.0_f64)));
        input.value(LONG_INPUT_VALUE);
    }

    fn excluding_clip(point: (f32, f32)) -> ClipRegion {
        let x = point.0 + 1.0;
        let y = point.1 + 1.0;
        ClipRegion {
            region: Region {
                x,
                y,
                width: 1.0,
                height: 1.0,
                transform: Affine::IDENTITY,
                shape: Rc::new(HitRect::try_new(x, y, 1.0, 1.0, BorderRadius::all(0.0)).unwrap()),
            },
        }
    }

    #[test]
    fn caret_width_preserves_its_public_unit_return_type() {
        let _: fn(&mut Input, f32) = Input::caret_width;
    }

    #[test]
    fn single_line_input_alignment_centers_text_on_the_cross_axis() {
        assert_eq!(
            single_line_input_alignment(),
            taffy::AlignItems::SAFE_CENTER
        );
    }

    #[test]
    fn edit_handle_replaces_value_and_moves_the_caret_to_its_utf8_end() {
        let handle = InputEditHandle {
            value: State::new("a long query".to_string()),
            selection: gfx_ui::testing::with_build_context(|context| {
                Text::build(context).unwrap().selection_handle()
            }),
            preedit: State::new(Some("composition".to_string())),
            validation_error: State::new(Some("invalid".to_string())),
        };
        handle
            .selection
            .set(TextSelection::new(None, Some(Cursor::new(0, 12))));

        handle.replace_value("短".to_string());

        assert_eq!(handle.value.get_ref().as_str(), "短");
        assert_eq!(
            handle.selection.get().active(),
            Some(Cursor::new(0, "短".len()))
        );
        assert!(!handle.has_selection());
        assert!(handle.preedit.get_ref().is_none());
        assert!(handle.validation_error.get_ref().is_none());
    }

    #[test]
    fn reactive_availability_updates_input_interaction() {
        with_build_context(|context| {
            let enabled = StateCell::new(false);
            let mut input = Input::build(context).unwrap();
            input.bind_enabled(&enabled);
            assert!(!input.bg.interaction_handle().is_enabled());

            enabled.set(true);
            assert!(input.bg.interaction_handle().is_enabled());
        });
    }

    #[test]
    fn input_selection_is_the_selection_owned_and_painted_by_its_text() {
        with_build_context(|context| {
            let mut input = Input::build(context).unwrap();
            input.text.set_buffer("shared selection");
            input.selection.set(TextSelection::new(
                Some(Cursor::new(0, 0)),
                Some(Cursor::new(0, 6)),
            ));

            assert_eq!(input.text.selected_text().as_deref(), Some("shared"));
            assert!(input.selection.has_selection());
        });
    }

    #[test]
    fn input_content_clip_reserves_asymmetric_horizontal_padding() {
        with_build_context(|context| {
            let mut input = Input::build(context).unwrap();
            configure_bounded_long_input(&mut input);

            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

            let layout = context.tree.layout(input.bg.id()).unwrap();
            let clip = input.content_viewport.get_clip_region().unwrap();
            let [_, _, _, _, tx, _] = clip.region.transform.as_coeffs();
            let actual_left = tx as f32 + clip.region.x;
            let actual_right = actual_left + clip.region.width;
            let background_x = input.bg.get_base().get_global_pos().0;
            let expected_left = background_x + layout.border.left + layout.padding.left;
            let expected_right =
                background_x + layout.size.width - layout.border.right - layout.padding.right;

            assert_eq!(actual_left, expected_left);
            assert_eq!(actual_right, expected_right);
        });
    }

    #[test]
    fn long_text_scroll_uses_the_content_viewport_extent() {
        with_build_context(|context| {
            let mut input = Input::build(context).unwrap();
            configure_bounded_long_input(&mut input);
            input.value(BREAKABLE_LONG_INPUT_VALUE);

            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

            let controller = input.scroll_h.controller();
            assert_eq!(
                input.text.get_buffer().wrap(),
                gfx_ui::lib::cosmic_text::Wrap::None
            );
            let viewport_width = input.content_viewport.get_size().0;
            assert_eq!(controller.viewport_extent(), viewport_width);
            assert!(controller.content_extent() > controller.viewport_extent());
            assert_eq!(
                controller.max_offset(),
                controller.content_extent() - controller.viewport_extent()
            );

            let initial_viewport_x = input.content_viewport.get_base().get_global_pos().0;
            let initial_text_x = input.text.get_base().get_global_pos().0;
            assert!(controller.set_offset(controller.max_offset()).unwrap());
            let painted_offset = controller.offset();

            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

            assert_eq!(
                input.content_viewport.get_base().get_global_pos().0,
                initial_viewport_x
            );
            assert_eq!(
                input.text.get_base().get_global_pos().0,
                initial_text_x - painted_offset
            );
        });
    }

    #[test]
    fn caret_and_text_selection_share_the_content_viewport_clip() {
        with_build_context(|context| {
            let mut input = Input::build(context).unwrap();
            configure_bounded_long_input(&mut input);

            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();
            input.selection.set(TextSelection::new(
                Some(Cursor::new(0, 0)),
                Some(Cursor::new(0, LONG_INPUT_VALUE.len())),
            ));
            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

            assert_eq!(
                context.tree.parent(input.text.id()).unwrap(),
                Some(input.content_viewport.id())
            );
            assert_eq!(
                input.text.selected_text().as_deref(),
                Some(LONG_INPUT_VALUE)
            );

            let caret = input
                .selection
                .caret_rect(input.text.get_line_height(), 1.0)
                .unwrap();
            let caret_center = (caret.0 + caret.2 * 0.5, caret.1 + caret.3 * 0.5);
            let content_clip = input.content_viewport.get_clip_region().unwrap();
            assert!(
                !content_clip
                    .region
                    .contains_point(caret_center.0, caret_center.1)
            );
        });
    }

    #[test]
    fn scrollbars_respect_an_inherited_clip() {
        with_build_context(|context| {
            let mut input = Input::build(context).unwrap();
            configure_bounded_long_input(&mut input);
            semantic_snapshot(input.as_mut(), context, (260.0, 28.0)).unwrap();

            let origin = input.scroll_h.get_base().get_global_pos();
            let size = input.scroll_h.get_base().get_size();
            let point = (origin.0 + size.0 / 2.0, origin.1 + size.1 / 2.0);
            let mut direct_result = BoxHitTestResult::new();
            assert!(
                input
                    .scroll_h
                    .hit_test(&mut direct_result, point, None)
                    .unwrap(),
                "fixture point must hit the active horizontal scrollbar"
            );

            let mut input_result = BoxHitTestResult::new();
            assert!(
                !input
                    .hit_test(&mut input_result, point, Some(&excluding_clip(point)),)
                    .unwrap(),
                "an Input must not replace the clip inherited from its parent"
            );
        });
    }
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct InputEditHandle {
    value: State<String>,
    selection: TextSelectionHandle,
    preedit: State<Option<String>>,
    validation_error: State<Option<String>>,
}

#[cfg(test)]
impl InputEditHandle {
    /// Replace an actively edited value without leaving a cursor from the previous buffer.
    ///
    /// This fixes the root cause for composite controls that commit a value shorter than the
    /// user's query: the next keyboard edit must never receive an out-of-bounds cosmic-text cursor.
    pub(crate) fn replace_value(&self, value: String) {
        let end = Cursor::new(0, value.len());
        self.selection.reset_pointer_sequence();
        self.value.set_if_changed(value);
        self.preedit.set_if_changed(None);
        self.validation_error.set_if_changed(None);
        self.selection.set(TextSelection::new(None, Some(end)));
    }

    #[cfg(test)]
    pub(crate) fn has_selection(&self) -> bool {
        self.selection.has_selection()
    }
}
