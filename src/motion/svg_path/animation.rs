//! Native owner and runtime binding, separate from the compiled geometry program.
use super::{SvgPathBuffer, SvgPathData, SvgPathMorph};
use crate::motion::{AnimationHandle, MotionContext, Transition};
use std::cell::RefCell;

impl MotionContext<'_> {
    /// Bind compiled path geometry to this real owner's ordinary Motion runtime. Physics uses
    /// the upstream nonnumeric 0..100 domain, preserving spring rest thresholds and duration;
    /// numeric keyframes can use normalized progress directly. Controls and retirement are shared.
    pub fn animate_svg_path(
        &mut self,
        from: SvgPathData,
        to: SvgPathData,
        transition: Transition,
        output: impl Fn(&SvgPathBuffer) -> Result<(), gfx_motion::Error> + 'static,
        complete: Option<Box<dyn Fn()>>,
    ) -> anyhow::Result<AnimationHandle> {
        let extent = match transition.animation {
            gfx_motion::transition::Animation::Spring(_) => 100.0,
            _ => 1.0,
        };
        let generator = transition.generator(0.0, extent, 0.0)?;
        let reverse = SvgPathMorph::new(to.clone(), from.clone());
        let morph = SvgPathMorph::new(from, to);
        let buffer = RefCell::new(morph.buffer());
        self.register_with_phase(
            generator,
            transition,
            move |sample, _, phase| {
                let mut buffer = buffer.borrow_mut();
                // JSAnimation mirrors keyframe templates, while spring's 0..100 adapter
                // retains its original mixer. Reversing scalar progress alone loses SVG syntax.
                let (plan, progress) = if extent == 1.0 && phase.mirrored {
                    (&reverse, 1.0 - sample.value)
                } else {
                    (&morph, sample.value / extent)
                };
                plan.sample_into(progress, &mut buffer)
                    .map_err(|_| gfx_motion::Error::OutputRejected)?;
                output(&buffer)
            },
            complete,
        )
    }
}
