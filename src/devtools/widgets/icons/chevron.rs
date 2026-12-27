use gfx_ui::{
    Brush,
    elements::{IconDrawCommand, IconDrawList, IconLineCap, brush_to_icon_brush},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChevronDirection {
    Up,
    Down,
    #[expect(dead_code, reason = "Keep the complete four-direction glyph mapping.")]
    Left,
    Right,
}

fn draw_chevron(brush: gfx_ui::elements::IconBrush, direction: ChevronDirection) -> IconDrawList {
    let (a, b, c) = match direction {
        ChevronDirection::Up => ((4.0, 10.0), (8.0, 6.0), (12.0, 10.0)),
        ChevronDirection::Down => ((4.0, 6.0), (8.0, 10.0), (12.0, 6.0)),
        ChevronDirection::Left => ((10.0, 4.0), (6.0, 8.0), (10.0, 12.0)),
        ChevronDirection::Right => ((6.0, 4.0), (10.0, 8.0), (6.0, 12.0)),
    };
    IconDrawList::new(vec![icon_line(a, b, brush.clone()), icon_line(b, c, brush)])
}

fn icon_line(
    (x1, y1): (f64, f64),
    (x2, y2): (f64, f64),
    brush: gfx_ui::elements::IconBrush,
) -> IconDrawCommand {
    IconDrawCommand::Line {
        x1,
        y1,
        x2,
        y2,
        width: 1.5,
        line_cap: IconLineCap::Butt,
        brush,
    }
}

pub fn chevron_draws(brush: impl Into<Brush>, direction: ChevronDirection) -> IconDrawList {
    draw_chevron(brush_to_icon_brush(&brush.into()), direction)
}

pub fn dropdown_chevron_draws(brush: impl Into<Brush>, open: bool) -> IconDrawList {
    chevron_draws(
        brush,
        if open {
            ChevronDirection::Up
        } else {
            ChevronDirection::Down
        },
    )
}
