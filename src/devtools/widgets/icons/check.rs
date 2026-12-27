use gfx_ui::{
    Color,
    elements::{IconBrush, IconDrawCommand, IconDrawList, IconLineCap},
};

pub(crate) fn check_draws(color: Color) -> IconDrawList {
    let brush = IconBrush::solid([color.r, color.g, color.b, color.a]);
    IconDrawList::new(vec![
        line((3.0, 8.2), (6.5, 11.5), brush.clone()),
        line((6.5, 11.5), (13.0, 4.5), brush),
    ])
}

fn line((x1, y1): (f64, f64), (x2, y2): (f64, f64), brush: IconBrush) -> IconDrawCommand {
    IconDrawCommand::Line {
        x1,
        y1,
        x2,
        y2,
        width: 1.7,
        line_cap: IconLineCap::Round,
        brush,
    }
}
