//! Original vector-authored hands, rasterized offline into multi-resolution alpha cursors.
use anyhow::Context;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPEN: &[u8] = include_bytes!("assets/grab.cur");
const CLOSED: &[u8] = include_bytes!("assets/grabbing.cur");

pub(super) fn load(closed: bool) -> anyhow::Result<HCURSOR> {
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR)) };
    load_size(closed, width, height)
}

fn load_size(closed: bool, width: i32, height: i32) -> anyhow::Result<HCURSOR> {
    anyhow::ensure!(width > 0 && height > 0, "Invalid native cursor size");
    let data = if closed { CLOSED } else { OPEN };
    let count = u16::from_le_bytes(data[4..6].try_into()?) as usize;
    let entries = data
        .get(6..6 + count * 16)
        .context("Invalid hand cursor directory")?;
    // Prefer a frame at least as large as requested, so uncommon accessibility sizes are
    // downsampled rather than magnifying a small bitmap. Normal DPI sizes have exact frames.
    let dimension = |value: u8| if value == 0 { 256 } else { i32::from(value) };
    let entry = entries
        .as_chunks::<16>()
        .0
        .iter()
        .min_by_key(|entry| {
            let (w, h) = (dimension(entry[0]), dimension(entry[1]));
            (
                w < width || h < height,
                (w - width).abs() + (h - height).abs(),
            )
        })
        .context("Empty hand cursor directory")?;
    let length = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
    let offset = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
    let bitmap = data
        .get(
            offset
                ..offset
                    .checked_add(length)
                    .context("Invalid hand cursor length")?,
        )
        .context("Invalid hand cursor bitmap")?;
    // RT_CURSOR starts with its hotspot, unlike the on-disk CUR image. User32 also requires
    // DWORD alignment. Keep the resource alpha; the old 1-bit masks produced jagged edges.
    let mut resource = vec![0u32; (4 + bitmap.len()).div_ceil(4)];
    let bytes = bytemuck::cast_slice_mut::<u32, u8>(&mut resource);
    bytes[..4].copy_from_slice(&entry[4..8]);
    bytes[4..4 + bitmap.len()].copy_from_slice(bitmap);
    let handle = unsafe {
        CreateIconFromResourceEx(
            &bytes[..4 + bitmap.len()],
            false,
            0x00030000,
            width,
            height,
            LR_DEFAULTCOLOR,
        )?
    };
    Ok(HCURSOR(handle.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};

    #[test]
    fn alpha_frames_have_clear_margins_smooth_edges_and_an_opaque_hand() {
        for data in [OPEN, CLOSED] {
            assert_eq!(&data[..4], &[0, 0, 2, 0]);
            let count = u16::from_le_bytes(data[4..6].try_into().unwrap()) as usize;
            let mut sizes = Vec::new();
            for entry in data[6..6 + count * 16].as_chunks::<16>().0.iter() {
                let size = if entry[0] == 0 {
                    256
                } else {
                    entry[0] as usize
                };
                sizes.push(size);
                let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
                let bitmap = &data[offset..];
                assert_eq!(u16::from_le_bytes(bitmap[14..16].try_into().unwrap()), 32);
                let pixels = &bitmap[40..40 + size * size * 4];
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] > 0 && p[3] < 255)
                );
                assert!(
                    pixels[..size * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[3] == 0)
                );
                assert!(
                    pixels[(size - 1) * size * 4..]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[3] == 0)
                );
                let x = u16::from_le_bytes(entry[4..6].try_into().unwrap()) as usize;
                let y = u16::from_le_bytes(entry[6..8].try_into().unwrap()) as usize;
                assert_eq!(pixels[((size - 1 - y) * size + x) * 4 + 3], 255);
            }
            assert_eq!(sizes, [32, 48, 64, 96, 128, 256]);
        }
        assert_ne!(OPEN, CLOSED);
    }

    #[test]
    fn grab_has_no_palm_crease_in_any_embedded_frame() {
        // Root cause: the inner palm stroke made Grab read as a left palm.
        // Inspect shipped CUR pixels too, so changing only the SVG cannot pass.
        let count = u16::from_le_bytes(OPEN[4..6].try_into().unwrap()) as usize;
        for entry in OPEN[6..6 + count * 16].as_chunks::<16>().0.iter() {
            let size = if entry[0] == 0 {
                256
            } else {
                entry[0] as usize
            };
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            let pixels = &OPEN[offset + 40..offset + 40 + size * size * 4];
            // The back below the knuckles stays blank, including the former palm stroke.
            for y in 18 * size / 32..24 * size / 32 {
                for x in 14 * size / 32..20 * size / 32 {
                    let pixel = &pixels[((size - 1 - y) * size + x) * 4..][..4];
                    assert_eq!(
                        pixel[3], 255,
                        "transparent hand back at {size}px ({x}, {y})"
                    );
                    assert!(
                        pixel[..3].iter().all(|&c| c > 230),
                        "palm crease at {size}px ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn native_resources_preserve_size_alpha_depth_and_shared_hotspot() {
        for size in [32, 40, 48, 64, 96, 128, 256] {
            let mut hotspots = Vec::new();
            for closed in [false, true] {
                let cursor = load_size(closed, size, size).unwrap();
                let mut info = ICONINFO::default();
                unsafe { GetIconInfo(HICON(cursor.0), &mut info).unwrap() };
                let mut bitmap = BITMAP::default();
                let read = unsafe {
                    GetObjectW(
                        info.hbmColor.into(),
                        size_of::<BITMAP>() as i32,
                        Some((&mut bitmap as *mut BITMAP).cast()),
                    )
                };
                unsafe {
                    DeleteObject(info.hbmColor.into()).unwrap();
                    DeleteObject(info.hbmMask.into()).unwrap();
                    DestroyCursor(cursor).unwrap();
                }
                assert_eq!(read as usize, size_of::<BITMAP>());
                assert_eq!(
                    (bitmap.bmWidth, bitmap.bmHeight, bitmap.bmBitsPixel),
                    (size, size, 32)
                );
                assert!(!info.fIcon.as_bool());
                assert!(info.xHotspot < size as u32 && info.yHotspot < size as u32);
                hotspots.push((info.xHotspot, info.yHotspot));
            }
            assert_eq!(hotspots[0], hotspots[1]);
        }
        assert!(load_size(false, 0, 32).is_err());
        assert!(load_size(true, 32, -1).is_err());
    }
}
