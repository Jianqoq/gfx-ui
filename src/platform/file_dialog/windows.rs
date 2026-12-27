use super::{OpenFileOptions, PathBuf};
use crate::window::platform_window::PlatformWindow;
use anyhow::{Context, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FileOpenDialog,
            IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::{HRESULT, HSTRING, w},
};

pub(super) fn open(
    window: &PlatformWindow,
    options: OpenFileOptions<'_>,
) -> anyhow::Result<Option<Vec<PathBuf>>> {
    let owner = window.window_handle()?;
    let RawWindowHandle::Win32(handle) = owner.as_raw() else {
        anyhow::bail!("The active window has no Win32 owner");
    };
    let _apartment = Apartment::enter()?;
    let dialog = create(options)?;
    if let Err(error) = unsafe { dialog.Show(Some(HWND(handle.hwnd.get() as _))) } {
        if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
            return Ok(None);
        }
        return Err(error).context("Show the Windows Open dialog");
    }
    // The dialog was confirmed and returns only existing filesystem items.
    unsafe {
        let results = dialog.GetResults()?;
        let count = results.GetCount()?;
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let item = results.GetItemAt(index)?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            paths.push(PathBuf::from(OsString::from_wide(name.as_wide())));
            CoTaskMemFree(Some(name.0.cast()));
        }
        Ok(Some(paths))
    }
}

fn create(options: OpenFileOptions<'_>) -> anyhow::Result<IFileOpenDialog> {
    let filter = filter_pattern(options.extensions)?;
    if let Some(title) = options.title {
        ensure!(
            !title.contains('\0'),
            "File dialog titles cannot contain a null character"
        );
    }
    // The caller owns the STA and keeps it alive until the dialog and all results are dropped.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
            .context("Create the Windows Open dialog")?;
    unsafe {
        let mut flags = dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_NOCHANGEDIR
            | FOS_PATHMUSTEXIST
            | FOS_FILEMUSTEXIST;
        if options.multiple {
            flags |= FOS_ALLOWMULTISELECT;
        }
        dialog.SetOptions(flags)?;
        if let Some(title) = options.title {
            dialog.SetTitle(&HSTRING::from(title))?;
        }
        if let Some(pattern) = filter {
            let pattern = HSTRING::from(pattern);
            dialog.SetFileTypes(&[
                COMDLG_FILTERSPEC {
                    pszName: w!("Supported files"),
                    pszSpec: windows::core::PCWSTR(pattern.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: w!("All files"),
                    pszSpec: w!("*.*"),
                },
            ])?;
            dialog.SetFileTypeIndex(1)?;
        }
    }
    Ok(dialog)
}

fn filter_pattern(extensions: &[&str]) -> anyhow::Result<Option<String>> {
    if extensions.is_empty() {
        return Ok(None);
    }
    let mut pattern = String::new();
    for extension in extensions {
        let extension = extension.strip_prefix('.').unwrap_or(extension);
        ensure!(
            !extension.is_empty()
                && !extension.contains(['\0', ';', '*', '?', '/', '\\', ':', '"', '<', '>', '|']),
            "Invalid file dialog extension: {extension:?}",
        );
        if !pattern.is_empty() {
            pattern.push(';');
        }
        pattern.push_str("*.");
        pattern.push_str(extension);
    }
    Ok(Some(pattern))
}

struct Apartment;

impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_form_a_filter_without_changing_its_structure() {
        assert_eq!(filter_pattern(&[]).unwrap(), None);
        assert_eq!(
            filter_pattern(&[".png", "tar.gz", "jpg"])
                .unwrap()
                .as_deref(),
            Some("*.png;*.tar.gz;*.jpg")
        );
        for invalid in ["", ".", "txt;*.*", "\0", "ignored/path", "ignored\\path"] {
            assert!(filter_pattern(&[invalid]).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn windows_common_dialog_keeps_existing_file_and_multiselect_policies() {
        let _apartment = Apartment::enter().unwrap();
        for multiple in [false, true] {
            let dialog = create(OpenFileOptions {
                title: Some("Select a picture"),
                multiple,
                extensions: &[".jpg", ".png"],
            })
            .unwrap();
            let options = unsafe { dialog.GetOptions() }.unwrap();
            assert!(options.contains(FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR));
            assert_eq!(options.contains(FOS_ALLOWMULTISELECT), multiple);
            assert_eq!(unsafe { dialog.GetFileTypeIndex() }.unwrap(), 1);
        }
    }
}
