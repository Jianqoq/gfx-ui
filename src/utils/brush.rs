use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    Color,
    lib::tileink::ImageKey,
    rendering::backend::{Extend, Image},
    utils::gradient::GradientStops,
    var::{Derived, DerivedCell, StateCell, VarArg},
};
mod interpolation;
pub use interpolation::BrushInterpolationError;
mod paint;
pub use paint::{to_tileink_brush, transparent_tileink_brush};

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    Image(ImageBrush),
    Linear {
        stops: GradientStops,
        p0: [f32; 2],
        p1: [f32; 2],
    },
    Radial {
        stops: GradientStops,
        center: [f32; 2],
        start_radius: f32,
        end_radius: f32,
    },
    Sweep {
        stops: GradientStops,
        center: [f32; 2],
        start_angle: f32,
        end_angle: f32,
    },
    FourCorner {
        top_left: Color,
        top_right: Color,
        bottom_right: Color,
        bottom_left: Color,
    },
}

/// How an image occupies its paint bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFit {
    /// Stretch the image to the destination.
    #[default]
    Fill,
    /// Keep proportions and crop the excess equally on opposite sides.
    Cover,
}

/// Lazily decoded image paint shared by every clone of a [`Brush`].
///
/// File paths retain an authored identity and cache decoding. In-memory pixels are supplied by
/// application loaders and never access the filesystem. Clones share pixels in both cases.
#[derive(Clone, Debug)]
pub struct ImageBrush {
    path: Option<Rc<PathBuf>>,
    image: Rc<OnceCell<Result<Rc<Image>, String>>>,
    key: ImageKey,
    extend: Extend,
    sampling: Sampling,
    fit: ImageFit,
}

impl PartialEq for ImageBrush {
    fn eq(&self, other: &Self) -> bool {
        (match (&self.path, &other.path) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.key == other.key && Rc::ptr_eq(&self.image, &other.image),
            _ => false,
        }) && self.extend == other.extend
            && self.sampling == other.sampling
            && self.fit == other.fit
    }
}

impl ImageBrush {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_options(path, Extend::Pad, Sampling::Bilinear)
    }

    pub fn with_options(path: impl Into<PathBuf>, extend: Extend, sampling: Sampling) -> Self {
        let path = path.into();
        Self {
            key: image_key_for_path(&path),
            path: Some(Rc::new(path)),
            image: Rc::new(OnceCell::new()),
            extend,
            sampling,
            fit: ImageFit::Fill,
        }
    }

    /// Already-decoded pixels, without temporary files or decoding on the render thread.
    pub fn from_rgba8(width: u32, height: u32, rgba: Vec<u8>) -> anyhow::Result<Self> {
        Self::validate_pixel_count(width, height, rgba.len(), 4)?;
        Ok(Self::from_image(Image::from_rgba8(width, height, rgba)))
    }
    pub fn from_premultiplied_rgba8(
        width: u32,
        height: u32,
        pixels: Vec<u32>,
    ) -> anyhow::Result<Self> {
        Self::validate_pixel_count(width, height, pixels.len(), 1)?;
        Ok(Self::from_image(Image::from_premultiplied_rgba8(
            width, height, pixels,
        )))
    }
    /// Keep one renderer slot when an image viewer switches content, bounding retained resources.
    /// Use the returned brush for subsequent paints of this slot. Existing recorded references
    /// to the slot observe its replacement; do not paint old and new versions simultaneously.
    pub fn replacing_rgba8(&self, width: u32, height: u32, rgba: Vec<u8>) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.path.is_none(),
            "only an in-memory image can replace its pixel slot"
        );
        let mut image = Self::from_rgba8(width, height, rgba)?;
        image.key = self.key;
        image.fit = self.fit;
        Ok(image)
    }
    fn validate_pixel_count(
        width: u32,
        height: u32,
        length: usize,
        channels: u64,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            width > 0
                && height > 0
                && u64::from(width)
                    .checked_mul(u64::from(height))
                    .and_then(|n| n.checked_mul(channels))
                    == Some(length as u64),
            "image size differs from dimensions"
        );
        Ok(())
    }
    fn from_image(pixels: Image) -> Self {
        let image = OnceCell::new();
        image.set(Ok(Rc::new(pixels))).expect("new image cell");
        Self {
            path: None,
            image: Rc::new(image),
            key: ImageKey::new(NEXT_IMAGE_KEY.fetch_add(1, Ordering::Relaxed)),
            extend: Extend::Pad,
            sampling: Sampling::Bilinear,
            fit: ImageFit::Fill,
        }
    }
    pub(crate) fn memory_pixels(&self) -> Option<Rc<Image>> {
        self.path
            .is_none()
            .then(|| self.image().expect("validated in-memory pixels"))
    }

    /// Read dimensions from the same shared decoding cache consumed by paint. A file-backed
    /// brush may decode on this call; asynchronous loaders can supply already-decoded pixels.
    /// Errors remain inspectable so an image widget can select its authored fallback.
    pub fn dimensions(&self) -> anyhow::Result<(u32, u32)> {
        let image = self.image().map_err(|error| self.load_error(error))?;
        Ok((image.width, image.height))
    }

    fn load_error(&self, error: &str) -> anyhow::Error {
        match self.path() {
            Some(path) => anyhow::anyhow!(
                "failed to load image Brush from {}: {error}",
                path.display()
            ),
            None => anyhow::anyhow!("failed to load in-memory image Brush: {error}"),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref().map(PathBuf::as_path)
    }

    pub fn extend(&self) -> Extend {
        self.extend
    }

    pub fn sampling(&self) -> Sampling {
        self.sampling
    }

    /// Change only the fit of this paint, sharing its decoded pixels and renderer key.
    pub fn with_fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn fit(&self) -> ImageFit {
        self.fit
    }

    pub(crate) fn key(&self) -> ImageKey {
        self.key
    }

    fn image(&self) -> Result<Rc<Image>, &str> {
        self.image
            .get_or_init(|| {
                let image = image::open(self.path().expect("file-backed image"))
                    .map_err(|error| error.to_string())?
                    .to_rgba8();
                let (width, height) = image.dimensions();
                Ok(Rc::new(Image::from_rgba8(width, height, image.into_raw())))
            })
            .as_ref()
            .map(Rc::clone)
            .map_err(String::as_str)
    }
}

static NEXT_IMAGE_KEY: AtomicU64 = AtomicU64::new(1_u64 << 63);

thread_local! {
    // A project path keeps one renderer key across document/widget reconstruction. Pixel caches
    // remain owned by live Brushes, so this small identity table does not pin decoded images.
    static IMAGE_KEYS: RefCell<HashMap<PathBuf, ImageKey>> = RefCell::new(HashMap::new());
}

fn image_key_for_path(path: &Path) -> ImageKey {
    IMAGE_KEYS.with_borrow_mut(|keys| {
        *keys
            .entry(path.to_owned())
            .or_insert_with(|| ImageKey::new(NEXT_IMAGE_KEY.fetch_add(1, Ordering::Relaxed)))
    })
}

impl Brush {
    pub fn image_path(path: impl Into<PathBuf>) -> Self {
        Self::Image(ImageBrush::new(path))
    }

    pub fn image_path_with_options(
        path: impl Into<PathBuf>,
        extend: Extend,
        sampling: Sampling,
    ) -> Self {
        Self::Image(ImageBrush::with_options(path, extend, sampling))
    }

    /// Returns whether all geometry can be rendered and interpolated safely.
    pub fn is_well_formed(&self) -> bool {
        match self {
            Self::Solid(_) | Self::FourCorner { .. } => true,
            Self::Image(image) => image.path().map_or_else(
                || image.image.get().is_some_and(Result::is_ok),
                |path| {
                    let path = path.to_string_lossy();
                    !path.trim().is_empty() && !path.contains('\0')
                },
            ),
            Self::Linear { stops, p0, p1 } => {
                valid_gradient_stops(stops) && finite([p0[0], p0[1], p1[0], p1[1]]) && p0 != p1
            }
            Self::Radial {
                stops,
                center,
                start_radius,
                end_radius,
            } => {
                valid_gradient_stops(stops)
                    && finite([center[0], center[1], *start_radius, *end_radius])
                    && *start_radius >= 0.0
                    && *end_radius >= 0.0
                    && (*start_radius > 0.0 || *end_radius > 0.0)
            }
            Self::Sweep {
                stops,
                center,
                start_angle,
                end_angle,
            } => {
                valid_gradient_stops(stops)
                    && finite([center[0], center[1], *start_angle, *end_angle])
                    && *end_angle > *start_angle
            }
        }
    }
}

fn finite<const N: usize>(values: [f32; N]) -> bool {
    values.into_iter().all(f32::is_finite)
}

fn valid_gradient_stops(stops: &GradientStops) -> bool {
    stops.stops.len() >= 2
        && stops
            .stops
            .iter()
            .all(|stop| stop.position.is_finite() && (0.0..=1.0).contains(&stop.position))
        && stops
            .stops
            .windows(2)
            .all(|pair| pair[0].position <= pair[1].position)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sampling {
    Nearest,
    Bilinear,
}

pub fn derive_solid_cell(color: &StateCell<Color>) -> Derived<Brush> {
    let derived = Derived::new(Brush::Solid(color.get_val()));
    derived.bind_cell(color, Brush::Solid);
    derived
}

pub fn derive_solid(color: &DerivedCell<Color>) -> Derived<Brush> {
    let derived = Derived::new(Brush::Solid(color.get_val()));
    derived.bind_cell(color.as_state(), Brush::Solid);
    derived
}

impl<'a> From<Color> for VarArg<'a, Brush> {
    fn from(color: Color) -> Self {
        VarArg::Value(Brush::Solid(color))
    }
}

impl<'a> From<&'a StateCell<Color>> for VarArg<'a, Brush> {
    fn from(color: &'a StateCell<Color>) -> Self {
        VarArg::StateVal(derive_solid_cell(color))
    }
}

impl<'a> From<&'a DerivedCell<Color>> for VarArg<'a, Brush> {
    fn from(color: &'a DerivedCell<Color>) -> Self {
        VarArg::StateVal(derive_solid(color))
    }
}

impl From<Color> for Brush {
    fn from(color: Color) -> Self {
        Brush::Solid(color)
    }
}

/// Solid RGBA for APIs that only accept a flat color (e.g. drop shadows).
pub fn brush_solid_color(brush: &Brush) -> Option<Color> {
    match brush {
        Brush::Solid(color) => Some(*color),
        _ => None,
    }
}

pub(crate) fn sync_image_brush(
    renderer: &mut dyn crate::rendering::image_registry::ImageRegistry,
    brush: &Brush,
) -> anyhow::Result<()> {
    let Brush::Image(image) = brush else {
        return Ok(());
    };
    if image.path().is_none() || !renderer.contains_image(image.key()) {
        let pixels = image.image().map_err(|error| image.load_error(error))?;
        renderer.insert_image(image.key(), pixels);
    }
    Ok(())
}

#[cfg(test)]
mod paint_tests;

#[cfg(test)]
mod tests;
