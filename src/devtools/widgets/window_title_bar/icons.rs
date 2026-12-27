use gfx_ui::{
    Color,
    elements::{IconBrush, IconDrawCommand, IconDrawList, IconLineCap},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WindowTitleBarIcon {
    Minimize,
    Maximize,
    Close,
}

type Line = ((f64, f64), (f64, f64));

pub(super) fn window_title_bar_icon_draws(icon: WindowTitleBarIcon, color: Color) -> IconDrawList {
    let points: &[Line] = match icon {
        WindowTitleBarIcon::Minimize => &[((5.0, 12.0), (19.0, 12.0))],
        WindowTitleBarIcon::Maximize => &[
            ((5.0, 5.0), (19.0, 5.0)),
            ((19.0, 5.0), (19.0, 19.0)),
            ((19.0, 19.0), (5.0, 19.0)),
            ((5.0, 19.0), (5.0, 5.0)),
        ],
        WindowTitleBarIcon::Close => &[((6.0, 6.0), (18.0, 18.0)), ((18.0, 6.0), (6.0, 18.0))],
    };
    let brush = IconBrush::solid([color.r, color.g, color.b, color.a]);
    IconDrawList::new(
        points
            .iter()
            .map(|&(from, to)| line(from, to, brush.clone()))
            .collect(),
    )
}

fn line((x1, y1): (f64, f64), (x2, y2): (f64, f64), brush: IconBrush) -> IconDrawCommand {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_control_glyphs_preserve_geometry_and_color() {
        let color = Color::rgba(17, 31, 47, 0.5);
        let brush = IconBrush::solid([17, 31, 47, 127]);
        assert_eq!(
            window_title_bar_icon_draws(WindowTitleBarIcon::Minimize, color).commands(),
            &[line((5.0, 12.0), (19.0, 12.0), brush.clone())]
        );
        assert_eq!(
            window_title_bar_icon_draws(WindowTitleBarIcon::Maximize, color).commands(),
            &[
                line((5.0, 5.0), (19.0, 5.0), brush.clone()),
                line((19.0, 5.0), (19.0, 19.0), brush.clone()),
                line((19.0, 19.0), (5.0, 19.0), brush.clone()),
                line((5.0, 19.0), (5.0, 5.0), brush.clone()),
            ]
        );
        assert_eq!(
            window_title_bar_icon_draws(WindowTitleBarIcon::Close, color).commands(),
            &[
                line((6.0, 6.0), (18.0, 18.0), brush.clone()),
                line((18.0, 6.0), (6.0, 18.0), brush),
            ]
        );
    }
}
