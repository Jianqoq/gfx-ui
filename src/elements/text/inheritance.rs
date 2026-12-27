//! Cached native ancestry and individually authored Text declarations, without a layout shim.
use super::*;
use crate::{
    text::{TextLineHeight, TextSelectionColors, TextStyle, TextUnderlinePaint},
    text_sys::style::StyleRevision,
    var::{State, Subscription},
};
pub(super) const SIZE: u16 = 1;
pub(super) const HEIGHT: u16 = 1 << 1;
pub(super) const FAMILY: u16 = 1 << 2;
pub(super) const WEIGHT: u16 = 1 << 3;
pub(super) const TRACKING: u16 = 1 << 4;
pub(super) const FEATURES: u16 = 1 << 5;
pub(super) const ALIGN: u16 = 1 << 6;
pub(super) const ALIGN_DIRECTION: u16 = 1 << 10;
pub(super) const WRAP: u16 = 1 << 7;
pub(super) const WRAP_STYLE: u16 = 1 << 11;
pub(super) const DIRECTION: u16 = 1 << 12;
pub(super) const BASELINE_FIT: u16 = 1 << 13;
pub(super) const COLOR: u16 = 1 << 8;
pub(super) const ELLIPSIZE: u16 = 1 << 9;
pub(super) struct Inheritance {
    revision: Rc<Cell<StyleRevision>>,
    observed: StyleRevision,
    topology: Option<u64>,
    values: Vec<Rc<RefCell<TextStyle>>>,
    subscriptions: Option<Rc<RefCell<Vec<Subscription>>>>,
    pub declared: u16,
    default_family: Family,
    line_height: TextLineHeight,
    pub(super) selection_colors: Option<TextSelectionColors>,
    inactive_selection_colors: Option<TextSelectionColors>,
    pub(super) selection_underline: Option<TextUnderlinePaint>,
}
impl Inheritance {
    pub fn new(ctx: &BuildContext) -> Self {
        let revision = ctx.scene.text_styles.revision.clone();
        Self {
            observed: revision.get(),
            revision,
            topology: None,
            values: Vec::new(),
            subscriptions: None,
            declared: 0,
            default_family: ctx.default_font,
            line_height: TextLineHeight::Pixels(24.0),
            selection_colors: None,
            inactive_selection_colors: None,
            selection_underline: None,
        }
    }
    pub(super) fn selection_colors_for(&self, window_focused: bool) -> Option<TextSelectionColors> {
        if window_focused {
            self.selection_colors
        } else {
            self.inactive_selection_colors.or(self.selection_colors)
        }
    }

    pub fn registry_changed(&self) -> bool {
        self.observed != self.revision.get()
    }
    fn resolve(
        &mut self,
        ctx: &mut BuildContext,
        id: ElementId,
        base: &ElementBase,
        force: bool,
    ) -> anyhow::Result<Option<TextStyle>> {
        let revision = self.revision.get();
        let mut changed = false;
        if self.observed != revision || self.topology != Some(ctx.tree.structure_generation()) {
            let sources = if revision.has_scopes {
                ctx.scene.text_styles.sources(ctx.tree, id)?
            } else {
                Vec::new()
            };
            changed = self.values.len() != sources.len()
                || self
                    .values
                    .iter()
                    .zip(&sources)
                    .any(|(old, next)| !Rc::ptr_eq(old, &next.get()));
            if changed {
                if self.subscriptions.is_none() && !sources.is_empty() {
                    let subscriptions = Rc::new(RefCell::new(Vec::<Subscription>::new()));
                    let lease = subscriptions.clone();
                    ctx.on_unmount(id, move |_| {
                        let retired = std::mem::take(&mut *lease.borrow_mut());
                        drop(retired);
                        Ok(())
                    })?;
                    self.subscriptions = Some(subscriptions);
                }
                if let Some(lease) = &self.subscriptions {
                    let subscriptions = sources
                        .iter()
                        .map(|source| {
                            source.subscribe(
                                id,
                                base.get_dirty(),
                                base.get_redraw_signal(),
                                Text::INHERITED_DIRTY,
                            )
                        })
                        .collect();
                    let retired = lease.replace(subscriptions);
                    drop(retired);
                }
                self.values = sources.iter().map(State::get).collect();
            }
            self.observed = revision;
            self.topology = Some(ctx.tree.structure_generation());
        }
        if !changed && !force {
            return Ok(None);
        }
        let mut resolved = TextStyle::default();
        for source in self.values.iter().rev() {
            resolved.overlay(&source.borrow());
        }
        // An explicit child declaration shields that property from outer reactive defaults.
        macro_rules! clear {
            ($($field:ident:$mask:ident),+ $(,)?) => {
                $(if self.declared & $mask != 0 { resolved.$field=None; })+
            };
        }
        clear!(font_size:SIZE,line_height:HEIGHT,baseline_fit:BASELINE_FIT,family:FAMILY,weight:WEIGHT,letter_spacing:TRACKING,
            font_features:FEATURES,align:ALIGN,align_direction:ALIGN_DIRECTION,direction:DIRECTION,wrap:WRAP,wrap_style:WRAP_STYLE,color:COLOR,ellipsize:ELLIPSIZE);
        resolved.validate()?;
        Ok(Some(resolved))
    }
}
impl Text {
    /// Remove authored inheritable Text declarations and resume native ancestor defaults.
    /// Old per-property state subscriptions are detached; content/selection/underline are preserved.
    pub fn inherit_text_style(&mut self) -> &mut Self {
        if self.inheritance.declared & HEIGHT != 0 && self.has_rich_property() {
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
        self.inheritance.declared = 0;
        let attr = &mut self.props.attr;
        attr.normal_line_height = false;
        attr.font_size.set_value(attr.font_size.get());
        attr.line_height.set_value(attr.line_height.get());
        attr.weight.set_value(attr.weight.get());
        attr.letter_spacing.set_value(attr.letter_spacing.get());
        attr.ellipsize.set_value(attr.ellipsize.get());
        let color = attr.color.get().clone();
        attr.color.set_value(color);
        self.props.base.add_dirty(Self::INHERITED_DIRTY);
        self.props.base.get_redraw_signal().set(true);
        self
    }
    /// Resolve ancestor declarations without materializing content, shaping or running layout.
    /// A component can read the current font size to set font-relative box minima in its prepare
    /// hook. Font-dependent normal line height is resolved by ordinary Text layout preparation.
    pub fn resolve_inherited_style(&mut self, ctx: &mut BuildContext) -> anyhow::Result<()> {
        if let Some(style) = self.inheritance.resolve(
            ctx,
            self.id,
            &self.props.base,
            self.props.base.is_dirty(Self::INHERITED_DIRTY),
        )? {
            self.apply_inherited_style(style);
        }
        // A bound leaf font size changes TEXT_DIRTY without changing ancestor declarations.
        // Retain the unitless rule, not an ancestor's already-computed pixel length.
        self.resolve_inherited_line_height()
    }

    fn apply_inherited_style(&mut self, style: TextStyle) {
        let leading = style.line_height.unwrap_or(TextLineHeight::Pixels(24.0));
        if self.inheritance.declared & HEIGHT == 0
            && self.inheritance.line_height != leading
            && self.has_rich_property()
        {
            // Equal owner pixel heights can still mean different heights for larger inline spans.
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
        self.inheritance.line_height = leading;
        self.inheritance.selection_colors = style.selection_colors;
        self.inheritance.inactive_selection_colors = style.inactive_selection_colors;
        self.inheritance.selection_underline = style.selection_underline;
        let declared = self.inheritance.declared;
        let attr = &mut self.props.attr;
        let mut geometry = attr.fallback_locale != style.fallback_locale;
        if geometry {
            attr.fallback_locale = style.fallback_locale;
        }
        macro_rules! cell {
            ($field:ident,$mask:ident,$value:expr) => {
                if declared & $mask == 0 {
                    let value = $value;
                    if attr.$field.get() != value {
                        attr.$field.replace_local(value);
                        geometry = true;
                    }
                }
            };
        }
        cell!(font_size, SIZE, style.font_size.unwrap_or(16.0));
        cell!(weight, WEIGHT, style.weight.unwrap_or(TextWeight::NORMAL));
        cell!(
            letter_spacing,
            TRACKING,
            style.letter_spacing.unwrap_or(0.0)
        );
        macro_rules! plain {
            ($field:ident,$mask:ident,$value:expr) => {
                if declared & $mask == 0 {
                    let value = $value;
                    if attr.$field != value {
                        attr.$field = value;
                        geometry = true;
                    }
                }
            };
        }
        plain!(
            family,
            FAMILY,
            style.family.unwrap_or(self.inheritance.default_family)
        );
        plain!(
            font_features,
            FEATURES,
            style.font_features.unwrap_or_default()
        );
        plain!(align, ALIGN, style.align);
        plain!(align_direction, ALIGN_DIRECTION, style.align_direction);
        if declared & DIRECTION == 0 && attr.direction != style.direction {
            attr.direction = style.direction;
            self.buffer
                .borrow_mut()
                .set_direction(style.direction.unwrap_or_default().to_cosmic());
            geometry = true;
        }
        plain!(wrap, WRAP, style.wrap.unwrap_or(TextWrap::Word));
        if declared & BASELINE_FIT == 0 {
            let fit = style.baseline_fit.unwrap_or_default();
            if attr.baseline_fit != fit {
                attr.baseline_fit = fit;
                self.props.base.add_dirty(Self::PAINT_DIRTY);
            }
        }
        if declared & WRAP_STYLE == 0 {
            let value = style.wrap_style.unwrap_or_default();
            if attr.wrap_style != value {
                attr.wrap_style = value;
                self.props.base.add_dirty(Self::REFLOW_DIRTY);
            }
        }
        if declared & ELLIPSIZE == 0 {
            let value = style.ellipsize.unwrap_or_default();
            if attr.ellipsize.get() != value {
                attr.ellipsize.replace_local(value);
                self.props.base.add_dirty(Self::ELLIPSIZE_DIRTY);
            }
        }
        if declared & COLOR == 0 {
            let color = style.color.unwrap_or(Brush::Solid(Color::WHITE));
            if *attr.color.get() != color {
                attr.color.replace_local(color);
                self.props.base.add_dirty(Self::COLOR_DIRTY);
            }
        }
        if geometry {
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
        self.props.base.remove_dirty(Self::INHERITED_DIRTY);
    }

    pub(super) fn effective_line_height_rule(&self) -> TextLineHeight {
        let attr = &self.props.attr;
        if let Some(value) = attr
            .devtools_style
            .as_deref()
            .and_then(|style| style.line_height)
        {
            TextLineHeight::Pixels(value)
        } else if attr.normal_line_height {
            TextLineHeight::Normal
        } else if self.inheritance.declared & HEIGHT != 0 {
            TextLineHeight::Pixels(attr.line_height.get())
        } else {
            self.inheritance.line_height
        }
    }

    fn resolve_inherited_line_height(&mut self) -> anyhow::Result<()> {
        if self.inheritance.declared & HEIGHT != 0 {
            return Ok(());
        }
        let value = self
            .inheritance
            .line_height
            .pixels_at(self.props.attr.effective_font_size())?;
        let attr = &mut self.props.attr;
        let normal = value.is_none();
        let mut changed = attr.normal_line_height != normal;
        attr.normal_line_height = normal;
        if let Some(value) = value
            && attr.line_height.get() != value
        {
            attr.line_height.replace_local(value);
            changed = true;
        }
        if changed {
            self.props.base.add_dirty(Self::TEXT_DIRTY);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
