use crate::{Color, lib::taffy::CompactLength, motion::StyleColorSpace};
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Value {
    Number(f32),
    Length { px: f32, percent: f32 },
    Color(Color, StyleColorSpace),
}
impl Value {
    pub fn compatible(self, end: Self) -> bool {
        match (self, end) {
            (Self::Length { px: a, percent: b }, Self::Length { px: c, percent: d }) => {
                (a == 0. && c == 0.) || (b == 0. && d == 0.)
            }
            (Self::Number(_), Self::Number(_)) | (Self::Color(..), Self::Color(..)) => true,
            _ => false,
        }
    }
    pub fn length(value: CompactLength) -> Option<Self> {
        let n = value.value();
        if !n.is_finite() {
            return None;
        }
        match value.tag() {
            CompactLength::LENGTH_TAG => Some(Self::Length { px: n, percent: 0. }),
            CompactLength::PERCENT_TAG => Some(Self::Length { px: 0., percent: n }),
            _ => None,
        }
    }
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            Self::Number(n) => n,
            Self::Length { px, percent } => px + percent * basis,
            Self::Color(..) => unreachable!(),
        }
    }
    pub fn mix(self, end: Self, progress: f32) -> Self {
        if progress == 0. {
            return self;
        }
        if progress == 1. {
            return end;
        }
        let mix = |a, b| {
            gfx_motion::interpolate::mix_number(f64::from(a), f64::from(b), f64::from(progress))
                as f32
        };
        match (self, end) {
            (Self::Number(a), Self::Number(b)) => Self::Number(mix(a, b)),
            (Self::Length { px: a, percent: b }, Self::Length { px: c, percent: d }) => {
                Self::Length {
                    px: mix(a, c),
                    percent: mix(b, d),
                }
            }
            (Self::Color(a, left), Self::Color(b, right)) => {
                let space = if left == StyleColorSpace::Srgb && right == StyleColorSpace::Srgb {
                    StyleColorSpace::Srgb
                } else {
                    StyleColorSpace::Oklab
                };
                Self::Color(color(a, b, f64::from(progress), space), space)
            }
            _ => end,
        }
    }
}
fn lab(color: Color) -> [f64; 3] {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(color.r), linear(color.g), linear(color.b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}
fn color(a: Color, b: Color, t: f64, space: StyleColorSpace) -> Color {
    let (left, right) = (lab(a), lab(b));
    let (wa, wb) = (f64::from(a.a) * (1. - t), f64::from(b.a) * t);
    let alpha = wa + wb;
    if alpha == 0. {
        return Color::TRANSPARENT;
    }
    if space == StyleColorSpace::Srgb {
        let channel = |a: u8, b: u8| {
            ((f64::from(a) * wa + f64::from(b) * wb) / alpha)
                .round()
                .clamp(0., 255.) as u8
        };
        return Color {
            r: channel(a.r, b.r),
            g: channel(a.g, b.g),
            b: channel(a.b, b.b),
            a: alpha.round() as u8,
        };
    }
    let [light, a, b] = std::array::from_fn::<_, 3, _>(|i| (left[i] * wa + right[i] * wb) / alpha);
    let l = (light + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (light - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (light - 0.0894841775 * a - 1.291485548 * b).powi(3);
    let encode = |v: f64| {
        let v = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        };
        (v * 255.).round().clamp(0., 255.) as u8
    };
    Color {
        r: encode(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
        g: encode(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
        b: encode(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
        a: alpha.round() as u8,
    }
}
