//! Cached native ancestry and individually authored Text declarations, without a layout shim.
use super::*;
use crate::{
    text::TextStyle,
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
pub(super) const WRAP: u16 = 1 << 7;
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
        clear!(font_size:SIZE,line_height:HEIGHT,family:FAMILY,weight:WEIGHT,letter_spacing:TRACKING,
            font_features:FEATURES,align:ALIGN,wrap:WRAP,color:COLOR,ellipsize:ELLIPSIZE);
        resolved.validate()?;
        Ok(Some(resolved))
    }
}
impl Text {
    /// Remove authored inheritable Text declarations and resume native ancestor defaults.
    /// Old per-property state subscriptions are detached; content/selection/underline are preserved.
    pub fn inherit_text_style(&mut self) -> &mut Self {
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
        let Some(style) = self.inheritance.resolve(
            ctx,
            self.id,
            &self.props.base,
            self.props.base.is_dirty(Self::INHERITED_DIRTY),
        )?
        else {
            return Ok(());
        };
        let declared = self.inheritance.declared;
        let attr = &mut self.props.attr;
        let mut geometry = false;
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
        cell!(line_height, HEIGHT, style.line_height.unwrap_or(24.0));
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
        plain!(wrap, WRAP, style.wrap.unwrap_or(TextWrap::Word));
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
        Ok(())
    }
}
#[cfg(test)]
mod tests;
