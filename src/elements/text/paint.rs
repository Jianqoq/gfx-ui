//! Uniform labels keep their compact path; styled source retains prepared span paint identity.
use super::clamp::MarkerPaint;
use crate::rendering::backend::{
    Brush, Canvas, PaintColor, TextLayout, TextLayoutRun,
    kurbo::{Point, Rect},
};
use crate::{text::TextSpanPaints, text_sys::decoration::SpanUnderline};
pub(super) enum PreparedText {
    Uniform(TextLayout),
    Runs(Vec<TextLayoutRun>),
}
impl PreparedText {
    pub(super) fn record(
        &self,
        scene: &mut Canvas,
        brush: &Brush,
        clip: Option<Rect>,
        marker: Option<&MarkerPaint>,
        paints: &TextSpanPaints,
    ) {
        match self {
            Self::Uniform(layout) => record_layout(scene, layout, Point::ORIGIN, brush, clip),
            Self::Runs(runs) => {
                let mut marker = marker;
                for run in runs {
                    if let Some(pending) = marker
                        && run.line > pending.line
                    {
                        record_layout(scene, &pending.layout, pending.origin, brush, clip);
                        marker = None;
                    }
                    let color = color_brush(paints.rgba(run.metadata, run.color));
                    record_layout(
                        scene,
                        &run.layout,
                        Point::ORIGIN,
                        color.as_ref().unwrap_or(brush),
                        clip,
                    );
                }
                if let Some(pending) = marker {
                    record_layout(scene, &pending.layout, pending.origin, brush, clip);
                }
            }
        }
    }
}
fn record_layout(
    scene: &mut Canvas,
    layout: &TextLayout,
    origin: Point,
    brush: &Brush,
    clip: Option<Rect>,
) {
    if let Some(clip) = clip {
        scene.push_text_layout_clipped(layout, origin, clip, brush.clone());
    } else {
        scene.push_text_layout(layout, origin, brush.clone());
    }
}

pub(super) fn underline(scene: &mut Canvas, rect: Rect, brush: &Brush, clip: Option<Rect>) {
    let rect = clip.map_or(rect, |clip| rect.intersect(clip));
    if rect.width() > 0. && rect.height() > 0. {
        scene.push_rect(
            rect,
            crate::rendering::backend::Radius::all(0.),
            brush.clone(),
        );
    }
}

fn color_brush(color: Option<[u8; 4]>) -> Option<Brush> {
    color.map(|[r, g, b, a]| Brush::Solid(PaintColor::from_rgba8(r, g, b, a)))
}

pub(super) fn span_underlines(
    scene: &mut Canvas,
    entries: &[SpanUnderline],
    inherited: &Brush,
    clip: Option<Rect>,
) {
    for entry in entries {
        let brush = color_brush(entry.color);
        underline(scene, entry.rect, brush.as_ref().unwrap_or(inherited), clip);
    }
}
