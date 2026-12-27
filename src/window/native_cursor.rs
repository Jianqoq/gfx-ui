//! Native cursors are prepared fallibly before replacing the accepted native cursor.
mod hand;
use crate::input::CursorIcon;
use windows::{Win32::UI::WindowsAndMessaging::*, core::PCWSTR};

/// Stock resources are shared by User32; only application-created hand cursors are owned.
#[derive(Debug)]
pub(super) struct NativeCursor {
    handle: HCURSOR,
    owned: bool,
}

impl NativeCursor {
    pub(super) fn load(kind: CursorIcon) -> anyhow::Result<Self> {
        if matches!(kind, CursorIcon::Grab | CursorIcon::Grabbing) {
            return Ok(Self {
                handle: hand::load(kind == CursorIcon::Grabbing)?,
                owned: true,
            });
        }
        Self::from_resource(resource(kind))
    }

    fn from_resource(resource: PCWSTR) -> anyhow::Result<Self> {
        Ok(Self {
            handle: unsafe { LoadCursorW(None, resource) }?,
            owned: false,
        })
    }

    pub(super) fn apply(&self) {
        // SetCursor returns the previous cursor, where NULL is a legitimate absence.
        unsafe {
            let _ = SetCursor(Some(self.handle));
        }
    }
}

impl Drop for NativeCursor {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                // Replacements are already applied; window teardown may still own the active
                // cursor. Deselect it first because DestroyCursor requires it not to be in use.
                if GetCursor() == self.handle {
                    let _ = SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                }
                let _ = DestroyCursor(self.handle);
            }
        }
    }
}

fn resource(kind: CursorIcon) -> PCWSTR {
    match kind {
        CursorIcon::Pointer => IDC_HAND,
        CursorIcon::Text | CursorIcon::VerticalText => IDC_IBEAM,
        CursorIcon::Move | CursorIcon::AllScroll => IDC_SIZEALL,
        CursorIcon::EResize
        | CursorIcon::WResize
        | CursorIcon::EwResize
        | CursorIcon::ColResize => IDC_SIZEWE,
        CursorIcon::NResize
        | CursorIcon::SResize
        | CursorIcon::NsResize
        | CursorIcon::RowResize => IDC_SIZENS,
        CursorIcon::NeResize | CursorIcon::SwResize | CursorIcon::NeswResize => IDC_SIZENESW,
        CursorIcon::NwResize | CursorIcon::SeResize | CursorIcon::NwseResize => IDC_SIZENWSE,
        CursorIcon::NotAllowed | CursorIcon::NoDrop => IDC_NO,
        CursorIcon::Wait => IDC_WAIT,
        CursorIcon::Progress => IDC_APPSTARTING,
        CursorIcon::Help => IDC_HELP,
        CursorIcon::Crosshair | CursorIcon::Cell => IDC_CROSS,
        // CursorIcon is non-exhaustive; User32 has no system resource for every CSS cursor.
        _ => IDC_ARROW,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_cursors_use_color_bitmaps_with_matching_hotspots() {
        use windows::Win32::Graphics::Gdi::DeleteObject;
        let mut hotspots = Vec::new();
        for kind in [CursorIcon::Grab, CursorIcon::Grabbing] {
            let cursor = NativeCursor::load(kind).unwrap();
            let mut info = ICONINFO::default();
            unsafe { GetIconInfo(HICON(cursor.handle.0), &mut info).unwrap() };
            let color = !info.hbmColor.is_invalid();
            hotspots.push((info.xHotspot, info.yHotspot));
            unsafe {
                if color {
                    DeleteObject(info.hbmColor.into()).unwrap();
                }
                DeleteObject(info.hbmMask.into()).unwrap();
            }
            assert!(
                color,
                "hand cursors need a color bitmap for antialiased alpha edges"
            );
            assert!(
                !info.fIcon.as_bool(),
                "the resource must retain cursor hotspot semantics"
            );
        }
        assert_eq!(
            hotspots[0], hotspots[1],
            "grabbing must not move the pointer hotspot"
        );
    }

    #[test]
    fn dropping_an_active_owned_cursor_deselects_it_before_destruction() {
        let hand = NativeCursor::load(CursorIcon::Grabbing).unwrap();
        hand.apply();
        let handle = hand.handle;
        assert_eq!(unsafe { GetCursor() }, handle);
        drop(hand);
        assert_ne!(unsafe { GetCursor() }, handle);
    }

    #[test]
    fn grab_and_grabbing_are_hand_cursors_not_the_move_arrows() {
        let arrows = NativeCursor::load(CursorIcon::Move).unwrap();
        let open = NativeCursor::load(CursorIcon::Grab).unwrap();
        let closed = NativeCursor::load(CursorIcon::Grabbing).unwrap();
        assert_ne!(
            closed.handle, arrows.handle,
            "dragging a chart must display a closed hand"
        );
        assert_ne!(open.handle, arrows.handle);
        assert_ne!(open.handle, closed.handle);
    }

    #[test]
    fn cursor_resources_preserve_native_meaning_and_report_load_failure() {
        assert_eq!(resource(CursorIcon::Progress), IDC_APPSTARTING);
        assert_eq!(resource(CursorIcon::Wait), IDC_WAIT);
        assert_eq!(resource(CursorIcon::Help), IDC_HELP);
        // Spreadsheet axis resize cursors must retain their directional drag affordance.
        assert_eq!(resource(CursorIcon::ColResize), IDC_SIZEWE);
        assert_eq!(resource(CursorIcon::RowResize), IDC_SIZENS);
        for kind in [
            CursorIcon::Default,
            CursorIcon::Progress,
            CursorIcon::Help,
            CursorIcon::Pointer,
            CursorIcon::Text,
            CursorIcon::Move,
            CursorIcon::NResize,
            CursorIcon::ColResize,
            CursorIcon::RowResize,
            CursorIcon::NeswResize,
            CursorIcon::NotAllowed,
        ] {
            NativeCursor::load(kind).unwrap();
        }
        let error = NativeCursor::from_resource(windows::core::PCWSTR::null()).unwrap_err();
        assert!(error.downcast_ref::<windows::core::Error>().is_some());
    }
}
