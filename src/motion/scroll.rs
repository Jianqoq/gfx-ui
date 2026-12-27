//! Native scroll sources feed Motion's value graph before ordinary layout and paint.
use super::{MotionContext, MotionValue, sources::Source};
use crate::elements::scroll_bar::{ScrollAxis, ScrollController};
use gfx_motion::scroll::{AxisInfo, Offset, ScrollGeometry, ScrollTrack};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
mod target;
pub use target::ScrollTarget;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollOptions {
    pub offsets: Option<Vec<Offset>>,
    pub target: Option<ScrollTarget>,
}
impl ScrollOptions {
    pub fn target(mut self, target: ScrollTarget) -> Self {
        self.target = Some(target);
        self
    }
    pub fn offsets(mut self, offsets: impl IntoIterator<Item = Offset>) -> Self {
        self.offsets = Some(offsets.into_iter().collect());
        self
    }
}

/// Values keep their source connected. Dropping a control handle alone does not stop updates.
#[derive(Clone)]
pub struct ScrollValues {
    pub position: MotionValue,
    pub progress: MotionValue,
    pub length: MotionValue,
    info: Rc<Cell<AxisInfo>>,
    source: Weak<Source>,
}
impl ScrollValues {
    pub fn info(&self) -> AxisInfo {
        self.info.get()
    }
    pub fn is_alive(&self) -> bool {
        self.source
            .upgrade()
            .is_some_and(|source| source.is_alive())
    }
    pub fn stop(&self) {
        if let Some(source) = self.source.upgrade() {
            source.retire();
        }
    }
}
impl MotionContext<'_> {
    pub fn scroll<D: ScrollAxis>(
        &mut self,
        controller: &ScrollController<D>,
        options: ScrollOptions,
    ) -> anyhow::Result<ScrollValues> {
        let target = options
            .target
            .map(|target| {
                target.measure(self.tree.ok_or_else(|| {
                    anyhow::anyhow!("scroll target requires a native build context")
                })?)
            })
            .transpose()?;
        let viewport = self
            .scene
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("scroll requires a native build context"))?
            .motion_viewport();
        let metrics = controller.motion_signal();
        let mut track = options
            .offsets
            .or_else(|| {
                target
                    .as_ref()
                    .map(|_| gfx_motion::scroll::Preset::All.offsets().to_vec())
            })
            .map(ScrollTrack::new)
            .unwrap_or_default();
        let dimensions = |metrics: crate::elements::scroll_bar::MotionScrollMetrics,
                          viewport: (f32, f32),
                          target: Option<(f64, f64)>| ScrollGeometry {
            container_length: metrics.container,
            content_length: metrics.content.max(metrics.container),
            target_length: target
                .map_or(metrics.content.max(metrics.container), |(_, length)| length),
            target_offset: target.map_or(0.0, |(offset, _)| offset),
            viewport_width: f64::from(viewport.0),
            viewport_height: f64::from(viewport.1),
            reversed: false,
        };
        // Validate authored units and current geometry before retaining any source resources.
        track.jump(
            self.time(),
            metrics.get_val().position,
            dimensions(metrics.get_val(), viewport.get_val(), None),
        )?;
        let target_dimensions = target
            .as_ref()
            .map(|target| target.dimensions::<D>())
            .transpose()?
            .flatten();
        let ready = metrics.get_val().ready && (target.is_none() || target_dimensions.is_some());
        if ready {
            track.jump(
                self.time(),
                metrics.get_val().position,
                dimensions(metrics.get_val(), viewport.get_val(), target_dimensions),
            )?;
        }
        // Zero default dimensions mean "not measured", unlike a measured empty range.
        // Keep Motion's initial zero values until both real metrics have been supplied.
        let initial = if ready {
            track.info()
        } else {
            AxisInfo {
                time: self.time(),
                ..AxisInfo::default()
            }
        };
        let info = Rc::new(Cell::new(initial));
        let position = MotionValue::new_at(initial.current, initial.time)?;
        let progress = MotionValue::new_at(initial.progress, initial.time)?;
        let length = MotionValue::new_at(initial.scroll_length, initial.time)?;
        let outputs = [
            position.downgrade(),
            progress.downgrade(),
            length.downgrade(),
        ];
        let state = info.clone();
        let measurement = metrics.clone();
        let view = viewport.clone();
        let mut initialized = ready;
        let measured_target = target.clone();
        let source = self.sources.register(self.owner, move |clock| {
            let metrics = measurement.get_val();
            if !metrics.ready {
                return Ok(false);
            }
            let target_dimensions = measured_target
                .as_ref()
                .map(|target| target.dimensions::<D>())
                .transpose()?
                .flatten();
            if measured_target.is_some() && target_dimensions.is_none() {
                return Ok(false);
            }
            let attaching = !initialized;
            let next = if attaching {
                track.jump(
                    clock.time,
                    metrics.position,
                    dimensions(metrics, view.get_val(), target_dimensions),
                )?;
                initialized = true;
                track.info()
            } else {
                track.sample_frame(
                    clock.frame,
                    clock.time,
                    metrics.position,
                    dimensions(metrics, view.get_val(), target_dimensions),
                )?
            };
            state.set(next);
            let mut changed = false;
            for (output, value) in
                outputs
                    .iter()
                    .zip([next.current, next.progress, next.scroll_length])
            {
                if let Some(output) = output.upgrade().filter(MotionValue::is_alive) {
                    if attaching {
                        changed |= output.get() != value;
                        output.jump(value, next.time)?;
                    } else {
                        changed |= output.set(value, next.time)?;
                    }
                }
            }
            Ok(changed)
        });
        if let Some(target) = target {
            target.observe(&source);
        }
        let observed = Rc::downgrade(&source);
        source.retain(metrics.watch(move |_| {
            if let Some(source) = observed.upgrade() {
                source.dirty();
            }
        }));
        let observed = Rc::downgrade(&source);
        source.retain(viewport.watch(move |_| {
            if let Some(source) = observed.upgrade() {
                source.dirty();
            }
        }));
        for value in [&position, &progress, &length] {
            value.attach_source(source.clone())?;
        }
        Ok(ScrollValues {
            position,
            progress,
            length,
            info,
            source: Rc::downgrade(&source),
        })
    }
}

#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod tests;
