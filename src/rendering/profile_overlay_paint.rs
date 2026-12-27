//! Paint the native backend and incremental-work diagnostics snapshot.
use crate::{
    core::RenderCtx,
    rendering::{
        backend::{
            PaintColor, Radius, TextLayoutOptions,
            kurbo::{Point, Rect},
        },
        profile_overlay::ProfileOverlaySnapshot,
    },
    text_sys::{family::Family, stretch::TextStretch, weight::TextWeight},
};
use cosmic_text::Attrs;

pub(crate) const PAD: f64 = 8.0;
pub(crate) const PANEL_W: f64 = 480.0;
const TEXT_PAD: f64 = 8.0;
const LINE_H: f64 = 14.0;
const PANEL_BG: PaintColor = PaintColor::from_rgba8(20, 20, 24, 220);
const LABEL_COLOR: PaintColor = PaintColor::from_rgba8(220, 220, 228, 255);

pub(crate) fn paint_profile_overlay(
    ctx: &mut RenderCtx<'_>,
    snapshot: &ProfileOverlaySnapshot,
    y: f64,
    font_family: Family,
) -> f64 {
    let lines = snapshot.header_lines();
    let height = 2.0 * TEXT_PAD + lines.len() as f64 * LINE_H;
    ctx.target_canvas.push_rect(
        Rect::new(PAD, y, PAD + PANEL_W, y + height),
        Radius::all(6.0),
        PANEL_BG,
    );
    for (index, line) in lines.iter().enumerate() {
        let layout = ctx.text_context.layout(
            ctx.font_system,
            TextLayoutOptions::new(line, 11.0)
                .with_line_height(LINE_H as f32)
                .with_attrs(
                    Attrs::new()
                        .family(font_family.to_cosmic())
                        .weight(TextWeight::NORMAL.to_cosmic())
                        .stretch(TextStretch::Normal.to_cosmic()),
                ),
        );
        ctx.target_canvas.push_text_layout(
            &layout,
            Point::new(PAD + TEXT_PAD, y + TEXT_PAD + index as f64 * LINE_H),
            LABEL_COLOR,
        );
    }
    height
}
