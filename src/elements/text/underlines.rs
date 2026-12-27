//! Project each originating underline into shaped Text without changing its typography.
use super::{Text, inline_ellipsis::InlineEllipsis};

#[cfg(test)]
mod tests;
use crate::{
    build::BuildContext,
    elements::base::ElementBase,
    ids::ElementId,
    text::{TextSpanPaints, TextUnderline, TextUnderlinePaint},
    text_sys::decoration::{
        UnderlineFragment, UnderlineRevision, UnderlineSource, span_underline_rects,
        underline_rects,
    },
    var::Subscription,
};
use smallvec::SmallVec;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Binding {
    source: UnderlineSource,
    _subscription: Option<Subscription>,
}
type Bindings = SmallVec<[Binding; 2]>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Observed {
    revision: UnderlineRevision,
    structure: u64,
    flow: u64,
}

pub(super) struct Underlines {
    registry: Rc<Cell<UnderlineRevision>>,
    observed: Observed,
    bindings: Option<Rc<RefCell<Bindings>>>,
}

impl Underlines {
    pub(super) fn new(ctx: &BuildContext) -> Self {
        Self {
            registry: ctx.scene.text_underlines.revision.clone(),
            observed: Observed::default(),
            bindings: None,
        }
    }

    pub(super) fn registry_changed(&self) -> bool {
        let revision = self.registry.get();
        (self.observed.revision.has_sources || revision.has_sources)
            && self.observed.revision != revision
    }

    pub(super) fn prepare(
        &mut self,
        ctx: &mut BuildContext,
        id: ElementId,
        base: &mut ElementBase,
    ) -> anyhow::Result<()> {
        let revision = self.registry.get();
        let observed = Observed {
            revision,
            structure: if revision.has_sources {
                ctx.tree.structure_generation()
            } else {
                0
            },
            flow: if revision.has_sources {
                ctx.tree.flow_generation()
            } else {
                0
            },
        };
        if observed == self.observed {
            return Ok(());
        }
        let sources = if revision.has_sources {
            ctx.scene.text_underlines.sources(ctx.tree, id)?
        } else {
            SmallVec::new()
        };
        let unchanged = self
            .bindings
            .as_ref()
            .map_or(sources.is_empty(), |binding| {
                let previous = binding.borrow();
                previous.len() == sources.len()
                    && previous
                        .iter()
                        .zip(&sources)
                        .all(|(old, new)| old.source == *new)
            });
        if !unchanged {
            if self.bindings.is_none() {
                let bindings = Rc::new(RefCell::new(Bindings::new()));
                let lease = bindings.clone();
                ctx.on_unmount(id, move |_| {
                    drop(lease.take());
                    Ok(())
                })?;
                self.bindings = Some(bindings);
            }
            let next = sources
                .into_iter()
                .map(|source| {
                    let subscription = match &source {
                        UnderlineSource::Fixed(_) => None,
                        UnderlineSource::Reactive(state) => Some(state.subscribe(
                            id,
                            base.get_dirty(),
                            base.get_redraw_signal(),
                            Text::UNDERLINE_DIRTY,
                        )),
                    };
                    Binding {
                        source,
                        _subscription: subscription,
                    }
                })
                .collect();
            self.bindings.as_ref().unwrap().replace(next);
            base.add_dirty(Text::UNDERLINE_DIRTY);
        }
        self.observed = observed;
        Ok(())
    }

    fn paints(&self) -> SmallVec<[TextUnderlinePaint; 2]> {
        self.bindings
            .as_ref()
            .map_or_else(SmallVec::new, |bindings| {
                bindings
                    .borrow()
                    .iter()
                    .rev()
                    .filter_map(|binding| binding.source.paint())
                    .collect()
            })
    }
}

impl Text {
    fn append_underline(
        &self,
        fragments: &mut Vec<UnderlineFragment>,
        underline: TextUnderline,
        color: Option<[u8; 4]>,
        inline_ellipsis: &InlineEllipsis,
    ) -> anyhow::Result<()> {
        let display = self.display_buffer();
        let buffer = display.borrow();
        let flow = self.flow.borrow();
        let rects = underline_rects(flow.runs(&buffer), underline, |line, glyph| {
            flow.includes(line, glyph) && inline_ellipsis.includes(line, glyph)
        })?;
        fragments.extend(
            rects
                .into_iter()
                .chain(flow.clamp.underline(underline))
                .chain(inline_ellipsis.underlines(underline))
                .map(|(line, baseline, rect)| UnderlineFragment {
                    line,
                    baseline,
                    rect,
                    color,
                }),
        );
        Ok(())
    }

    pub(super) fn underline_fragments(
        &self,
        span_paints: &TextSpanPaints,
        inline_ellipsis: &InlineEllipsis,
    ) -> anyhow::Result<Vec<UnderlineFragment>> {
        let own = self.props.attr.underline.get();
        let mut fragments = Vec::new();
        for paint in self.underlines.paints() {
            // A caller may still bind the component's underline to its own Text. One identical
            // stroke preserves that explicit paint without doubling its fractional coverage.
            if own == Some(paint.underline)
                && *self.props.attr.color.get() == crate::Brush::Solid(paint.color)
            {
                continue;
            }
            let c = paint.color;
            self.append_underline(
                &mut fragments,
                paint.underline,
                Some([c.r, c.g, c.b, c.a]),
                inline_ellipsis,
            )?;
        }
        fragments.extend(span_underline_rects(
            self.flow.borrow().runs(&self.display_buffer().borrow()),
            span_paints,
            |line, glyph| {
                self.flow.borrow().includes(line, glyph) && inline_ellipsis.includes(line, glyph)
            },
        )?);
        if let Some(own) = own {
            self.append_underline(&mut fragments, own, None, inline_ellipsis)?;
        }
        Ok(fragments)
    }
}
