use super::*;
impl Rect {
    /// Bind a modern style color's interpolation domain. A later ordinary color() declaration
    /// restores legacy sRGB; state updates of this declaration retain its selected domain.
    pub fn color_in<'a>(
        &mut self,
        brush: impl Into<crate::var::VarArg<'a, crate::Brush>>,
        space: crate::motion::StyleColorSpace,
    ) -> &mut Self {
        self.color(brush);
        self.props.color_space = space;
        self.props.base.add_dirty(Self::STYLE_TRANSITION_DIRTY);
        self.props.base.get_redraw_signal().set(true);
        self
    }
    pub fn border_color_in<'a>(
        &mut self,
        brush: impl Into<crate::var::VarArg<'a, crate::Brush>>,
        space: crate::motion::StyleColorSpace,
    ) -> &mut Self {
        self.border_color(brush);
        self.props.border_color_space = space;
        self.props.base.add_dirty(Self::STYLE_TRANSITION_DIRTY);
        self.props.base.get_redraw_signal().set(true);
        self
    }
    /// Observe live native style declarations and present their transitions without replacing
    /// authored state bindings. Passing None restores the latest authored values immediately.
    pub fn style_transition(
        &mut self,
        ctx: &mut BuildContext,
        config: Option<StyleTransition>,
    ) -> anyhow::Result<&mut Self> {
        anyhow::ensure!(
            Rc::ptr_eq(&self.props.base.get_redraw_signal(), ctx.redraw_signal),
            "style transition owner belongs to another window"
        );
        ctx.validate_owner(self.id())?;
        if let Some(runtime) = &self.transitions {
            runtime.validate(ctx)?;
        }
        if let Some(config) = config {
            config.easing.sample(0.5)?;
            if self
                .transitions
                .as_ref()
                .is_some_and(|runtime| runtime.enabled && runtime.config.same_source(&config))
            {
                return Ok(self);
            }
            if let Some(runtime) = &mut self.transitions {
                *runtime.policy.borrow_mut() = Some(config.policy.subscribe(
                    self.id,
                    self.props.base.get_dirty(),
                    self.props.base.get_redraw_signal(),
                    Self::STYLE_TRANSITION_DIRTY,
                ));
                runtime.config = config;
                runtime.enabled = true;
            } else {
                self.transitions = Some(Box::new(Runtime::new(self, ctx, config)?));
            }
        } else if let Some(runtime) = &mut self.transitions {
            runtime.retire(ctx);
        }
        self.props.transition_paint = None;
        self.props.base.add_common_dirty(Self::LAYOUT_DIRTY);
        self.props.base.add_dirty(
            Self::STYLE_TRANSITION_DIRTY
                | Self::COLOR_DIRTY
                | Self::BORDER_DIRTY
                | Self::OPACITY_DIRTY
                | Self::BACKDROP_DIRTY,
        );
        self.props.base.get_redraw_signal().set(true);
        Ok(self)
    }
    pub(in crate::elements::rect) fn prepare_style_transition(
        &mut self,
        ctx: &mut BuildContext,
    ) -> anyhow::Result<()> {
        if self.transitions.is_none() {
            // Color declaration metadata alone must not keep ordinary surfaces dirty.
            self.props.base.remove_dirty(Self::STYLE_TRANSITION_DIRTY);
            return Ok(());
        }
        let visible = self.is_visible() && self.style.display.get() != taffy::Display::None;
        let Some(runtime) = &mut self.transitions else {
            return Ok(());
        };
        runtime.prepare(&self.style, &self.props, self.id, ctx, visible)?;
        let paint = runtime.paint(&self.props);
        match (self.props.transition_paint.as_mut(), paint) {
            (Some(current), Some(next)) => **current = next,
            (None, Some(next)) => self.props.transition_paint = Some(Box::new(next)),
            (_, None) => self.props.transition_paint = None,
        }
        self.props.base.remove_dirty(Self::STYLE_TRANSITION_DIRTY);
        Ok(())
    }
    pub(in crate::elements::rect) fn transitioned_layout(&self) -> Option<Style> {
        self.transitions
            .as_ref()
            .and_then(|runtime| runtime.layout(&self.style))
    }
}
pub(crate) enum BrushView<'a> {
    Authored(std::cell::Ref<'a, crate::Brush>),
    Sampled(&'a crate::Brush),
}
impl std::ops::Deref for BrushView<'_> {
    type Target = crate::Brush;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Authored(value) => value,
            Self::Sampled(value) => value,
        }
    }
}
impl RectProps {
    pub(crate) fn paint_color(&self) -> BrushView<'_> {
        self.transition_paint
            .as_ref()
            .and_then(|p| p.background.as_ref())
            .map_or_else(|| BrushView::Authored(self.color.get()), BrushView::Sampled)
    }
    pub(crate) fn paint_border(&self) -> BrushView<'_> {
        self.transition_paint
            .as_ref()
            .and_then(|p| p.border.as_ref())
            .map_or_else(
                || BrushView::Authored(self.border_color.get()),
                BrushView::Sampled,
            )
    }
    pub(crate) fn paint_border_widths(&self) -> crate::elements::rect::BorderWidths {
        self.transition_paint
            .as_ref()
            .and_then(|p| p.widths)
            .unwrap_or(self.border_widths)
    }
    pub(crate) fn paint_opacity(&self) -> f32 {
        self.transition_paint
            .as_ref()
            .and_then(|p| p.opacity)
            .unwrap_or_else(|| self.opacity.get())
    }
    pub(crate) fn paint_radius(&self) -> crate::elements::rect::BorderRadius {
        self.transition_paint
            .as_ref()
            .and_then(|p| p.radius)
            .unwrap_or_else(|| self.border_radius.get())
    }
}
