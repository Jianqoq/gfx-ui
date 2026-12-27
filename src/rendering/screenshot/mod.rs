use std::{path::Path, sync::Arc};

pub(crate) fn from_native_image(
    image: tileink::Image,
    region: ScreenshotRegion,
) -> anyhow::Result<Screenshot> {
    anyhow::ensure!(
        region.width > 0 && region.height > 0 && region.fits((image.width, image.height)),
        "invalid native screenshot region"
    );
    anyhow::ensure!(
        image.pixels.len() == (u64::from(image.width) * u64::from(image.height)) as usize,
        "truncated native screenshot"
    );
    let mut rgba8 = Vec::with_capacity(pixel_bytes(region.width, region.height)?);
    for y in region.y..region.y + region.height {
        let start = (u64::from(y) * u64::from(image.width) + u64::from(region.x)) as usize;
        for pixel in &image.pixels[start..start + region.width as usize] {
            rgba8.extend_from_slice(&pixel.to_le_bytes());
        }
    }
    unpremultiply_rgba8(&mut rgba8);
    Screenshot::new(region, rgba8)
}

fn unpremultiply_rgba8(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

/// A physical-pixel rectangle inside a window's render target.
///
/// `(x, y)` is measured from the render target's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScreenshotRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl ScreenshotRegion {
    /// Create a screenshot region in physical pixels.
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub(crate) fn checked_end(self) -> Option<(u32, u32)> {
        Some((
            self.x.checked_add(self.width)?,
            self.y.checked_add(self.height)?,
        ))
    }

    pub(crate) fn fits(self, extent: (u32, u32)) -> bool {
        self.checked_end()
            .is_some_and(|(right, bottom)| right <= extent.0 && bottom <= extent.1)
    }
}

impl From<(u32, u32, u32, u32)> for ScreenshotRegion {
    fn from((x, y, width, height): (u32, u32, u32, u32)) -> Self {
        Self::new(x, y, width, height)
    }
}

/// Tightly packed, top-to-bottom sRGB RGBA8 pixels captured from a window frame.
///
/// RGB is straight (not premultiplied) alpha, so the bytes can be passed directly
/// to common image encoders. The pixels contain the window's rendered content;
/// transparent pixels do not include anything composited behind the window by the OS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    region: ScreenshotRegion,
    rgba8: Arc<Vec<u8>>,
}

impl Screenshot {
    pub(super) fn new(region: ScreenshotRegion, rgba8: Vec<u8>) -> anyhow::Result<Self> {
        let expected = pixel_bytes(region.width, region.height)?;
        anyhow::ensure!(
            rgba8.len() == expected,
            "screenshot has {} bytes, expected {expected}",
            rgba8.len()
        );
        Ok(Self {
            region,
            rgba8: Arc::new(rgba8),
        })
    }

    /// The physical-pixel rectangle that was captured.
    pub fn region(&self) -> ScreenshotRegion {
        self.region
    }

    /// Captured width in physical pixels.
    pub fn width(&self) -> u32 {
        self.region.width
    }

    /// Captured height in physical pixels.
    pub fn height(&self) -> u32 {
        self.region.height
    }

    /// Borrow tightly packed row-major sRGB RGBA8 pixels.
    pub fn rgba8(&self) -> &[u8] {
        self.rgba8.as_slice()
    }

    /// Consume the screenshot and return its tightly packed pixel storage.
    pub fn into_rgba8(self) -> Vec<u8> {
        Arc::try_unwrap(self.rgba8).unwrap_or_else(|shared| shared.as_ref().clone())
    }

    /// Save the screenshot using the image format inferred from the file extension.
    pub fn save(&self, path: impl AsRef<Path>) -> image::ImageResult<()> {
        image::save_buffer(
            path,
            self.rgba8(),
            self.width(),
            self.height(),
            image::ColorType::Rgba8,
        )
    }
}

fn pixel_bytes(width: u32, height: u32) -> anyhow::Result<usize> {
    usize::try_from(
        u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| anyhow::anyhow!("screenshot pixel byte count overflow"))?,
    )
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiplication_handles_alpha_extremes_and_preserves_incomplete_tail() {
        let mut pixels = [
            10, 20, 30, 0, 10, 20, 30, 255, 32, 64, 128, 128, 255, 64, 1, 64, 7,
        ];
        unpremultiply_rgba8(&mut pixels);
        assert_eq!(
            pixels,
            [
                0, 0, 0, 0, 10, 20, 30, 255, 64, 128, 255, 128, 255, 255, 4, 64, 7
            ]
        );
        unpremultiply_rgba8(&mut []);
    }

    #[test]
    fn region_checks_overflow_and_texture_bounds() {
        assert!(ScreenshotRegion::new(10, 20, 30, 40).fits((40, 60)));
        assert!(!ScreenshotRegion::new(10, 20, 31, 40).fits((40, 60)));
        assert!(!ScreenshotRegion::new(u32::MAX, 0, 2, 1).fits((u32::MAX, 1)));
    }

    #[test]
    fn screenshot_clone_shares_pixels_and_into_rgba_recovers_bytes() {
        let screenshot =
            Screenshot::new(ScreenshotRegion::new(0, 0, 1, 1), vec![1, 2, 3, 4]).unwrap();
        let clone = screenshot.clone();
        assert!(Arc::ptr_eq(&screenshot.rgba8, &clone.rgba8));
        assert_eq!(clone.into_rgba8(), vec![1, 2, 3, 4]);
    }

    #[test]
    fn screenshot_rejects_invalid_storage_length() {
        assert!(Screenshot::new(ScreenshotRegion::new(0, 0, 2, 1), vec![0; 7]).is_err());
    }

    #[test]
    fn screenshot_saves_straight_rgba_pixels() {
        let pixels = vec![255, 0, 0, 128, 0, 64, 255, 32];
        let screenshot =
            Screenshot::new(ScreenshotRegion::new(7, 11, 2, 1), pixels.clone()).unwrap();
        let path =
            std::env::temp_dir().join(format!("gfx-ui-screenshot-{}.png", std::process::id()));

        screenshot.save(&path).unwrap();
        let decoded = image::open(&path).unwrap().into_rgba8();
        std::fs::remove_file(path).unwrap();

        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.into_raw(), pixels);
    }
}
