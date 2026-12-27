use gfx_ui::{
    Brush, Color, ColorInterpolationError,
    elements::IconDrawList,
    var::{CheckedDerived, Derived, DerivedCell, StateCell},
};

use super::{WindowTitleBarIcon, WindowTitleBarPalette, window_title_bar_icon_draws};

pub(super) fn bind_hover_background(
    output: &CheckedDerived<Brush>,
    progress: &StateCell<f32>,
    palette: &DerivedCell<WindowTitleBarPalette>,
    colors: fn(WindowTitleBarPalette) -> (Color, Color),
) {
    let (palette, progress) = (palette.clone(), progress.clone());
    output.bind_eq([palette.dependency(), progress.dependency()], move || {
        let (resting, hovered) = colors(palette.get_val());
        hover_color(resting, hovered, progress.get_val()).map(Brush::Solid)
    });
}

pub(super) fn bind_palette_brush(
    output: &Derived<Brush>,
    palette: &DerivedCell<WindowTitleBarPalette>,
    pick: fn(WindowTitleBarPalette) -> Color,
) {
    output.clear_bindings();
    output.bind_cell(palette.as_state(), move |palette| {
        Brush::Solid(pick(palette))
    });
}

pub(super) fn bind_icon_draws(
    output: &CheckedDerived<IconDrawList>,
    palette: &DerivedCell<WindowTitleBarPalette>,
    progress: &StateCell<f32>,
    icon: WindowTitleBarIcon,
    close: bool,
) {
    let (palette, progress) = (palette.clone(), progress.clone());
    output.bind([palette.dependency(), progress.dependency()], move || {
        let palette = palette.get_val();
        let color = if close {
            hover_color(
                palette.close_icon,
                palette.close_icon_hover,
                progress.get_val(),
            )?
        } else {
            palette.control_icon
        };
        Ok::<_, ColorInterpolationError>(window_title_bar_icon_draws(icon, color))
    });
}

fn hover_color(
    resting: Color,
    hovered: Color,
    progress: f32,
) -> Result<Color, ColorInterpolationError> {
    resting.interpolate(hovered, progress)
}

// Choose the native contrast family from the painted background, not the OS
// preference: Dark Aqua's inactive traffic lights disappear on a light title bar.
#[cfg(any(target_os = "macos", test))]
pub(super) fn native_dark_appearance(background: Color) -> bool {
    let brightness = 0.2126 * f64::from(background.r)
        + 0.7152 * f64::from(background.g)
        + 0.0722 * f64::from(background.b);
    brightness < 128.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use gfx_ui::utils::brush::brush_solid_color;

    #[test]
    fn native_appearance_follows_titlebar_background() {
        let palette = DerivedCell::new(WindowTitleBarPalette::default());
        let dark = palette
            .as_state()
            .map(|p| native_dark_appearance(p.background));
        assert!(dark.get_val());
        palette.set(WindowTitleBarPalette {
            background: Color::WHITE,
            ..palette.get_val()
        });
        assert!(!dark.get_val());
        assert!(!native_dark_appearance(Color::WHITE));
        assert!(native_dark_appearance(Color::BLACK));
        assert!(native_dark_appearance(
            WindowTitleBarPalette::default().background
        ));
        assert!(native_dark_appearance(Color::rgb(127, 127, 127)));
        assert!(!native_dark_appearance(Color::rgb(128, 128, 128)));
    }

    #[test]
    fn hover_color_clamps_to_the_declared_endpoints() {
        let resting = Color::rgb(10, 20, 30);
        let hovered = Color::rgb(110, 120, 130);
        assert_eq!(hover_color(resting, hovered, -1.0).unwrap(), resting);
        assert_eq!(hover_color(resting, hovered, 2.0).unwrap(), hovered);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(hover_color(resting, hovered, invalid).is_err());
        }
    }

    #[test]
    fn bound_title_bar_palette_updates_existing_brushes() {
        let palette = DerivedCell::new(WindowTitleBarPalette::default());
        let background = Derived::new(Brush::Solid(Color::TRANSPARENT));
        bind_palette_brush(&background, &palette, |palette| palette.background);

        let daylight = WindowTitleBarPalette {
            background: Color::WHITE,
            ..WindowTitleBarPalette::default()
        };
        palette.set(daylight);

        assert_eq!(brush_solid_color(&background.get()), Some(Color::WHITE));
    }
}
