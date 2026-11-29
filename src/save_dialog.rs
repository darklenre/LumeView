//! Windows Save As with native format filters and a single quality selector.
use crate::backend::Format;
use std::path::{Path, PathBuf};
pub struct Choice {
    pub path: PathBuf,
    pub format: Format,
    pub quality: Option<u8>,
    pub preserve_metadata: bool,
}

pub const QUALITY_PRESETS: [u8; 5] = [90, 80, 75, 60, 100];
pub const DEFAULT_QUALITY: u8 = 80;

pub fn quality_label(quality: u8) -> String {
    match quality {
        100 => format!("100% · {}", crate::i18n::t("Sem perdas (WebP / JPEG XL)")),
        value => format!("{value}%"),
    }
}

#[cfg(any(windows, test))]
fn selected_format(index: u32) -> Format {
    match index {
        1 => Format::Jpeg,
        2 => Format::Png,
        4 => Format::Jxl,
        _ => Format::Webp,
    }
}
#[cfg(any(windows, test))]
fn format_index(format: Format) -> u32 {
    match format {
        Format::Jpeg => 1,
        Format::Png => 2,
        Format::Webp => 3,
        Format::Jxl => 4,
    }
}
#[cfg(windows)]
pub fn choose(path: Option<&Path>, format: Format, quality: u8) -> Result<Option<Choice>, String> {
    use windows::{
        core::{Interface, HSTRING, PCWSTR},
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND},
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            },
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FileSaveDialog, IFileDialog, IFileDialogCustomize,
                IFileDialogEvents, IFileDialogEvents_Impl, IFileSaveDialog,
                IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
                FOS_PATHMUSTEXIST, FOS_STRICTFILETYPES, SIGDN_FILESYSPATH, CDCS_ENABLEDVISIBLE,
                CDCS_INACTIVE, FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE, FDEOR_DEFAULT,
                FDESVR_DEFAULT,
            },
        },
    };
    const QUALITY_GROUP: u32 = 100;
    const QUALITY: u32 = 101;

    fn set_quality_visibility(custom: &IFileDialogCustomize, format: Format) -> windows::core::Result<()> {
        let state = if format == Format::Png { CDCS_INACTIVE } else { CDCS_ENABLEDVISIBLE };
        unsafe { custom.SetControlState(QUALITY_GROUP, state) }
    }

    #[windows::core::implement(IFileDialogEvents)]
    struct FormatEvents;

    impl IFileDialogEvents_Impl for FormatEvents_Impl {
        fn OnFileOk(&self, _: Option<&IFileDialog>) -> windows::core::Result<()> { Ok(()) }
        fn OnFolderChanging(&self, _: Option<&IFileDialog>, _: Option<&IShellItem>) -> windows::core::Result<()> { Ok(()) }
        fn OnFolderChange(&self, _: Option<&IFileDialog>) -> windows::core::Result<()> { Ok(()) }
        fn OnSelectionChange(&self, _: Option<&IFileDialog>) -> windows::core::Result<()> { Ok(()) }
        fn OnShareViolation(&self, _: Option<&IFileDialog>, _: Option<&IShellItem>) -> windows::core::Result<FDE_SHAREVIOLATION_RESPONSE> { Ok(FDESVR_DEFAULT) }
        fn OnTypeChange(&self, dialog: Option<&IFileDialog>) -> windows::core::Result<()> {
            if let Some(dialog) = dialog {
                let custom = dialog.cast()?;
                let format = selected_format(unsafe { dialog.GetFileTypeIndex()? });
                set_quality_visibility(&custom, format)?;
            }
            Ok(())
        }
        fn OnOverwrite(&self, _: Option<&IFileDialog>, _: Option<&IShellItem>) -> windows::core::Result<FDE_OVERWRITE_RESPONSE> { Ok(FDEOR_DEFAULT) }
    }

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let source_present = path.is_some();
    let run = || -> windows::core::Result<Option<Choice>> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _apartment = Apartment;
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_STRICTFILETYPES,
            )?;
            let names = [
                HSTRING::from("JPEG (*.jpg; *.jpeg)"),
                HSTRING::from("PNG (*.png)"),
                HSTRING::from("WebP (*.webp)"),
                HSTRING::from("JPEG XL (*.jxl)"),
            ];
            let patterns = [
                HSTRING::from("*.jpg;*.jpeg"),
                HSTRING::from("*.png"),
                HSTRING::from("*.webp"),
                HSTRING::from("*.jxl"),
            ];
            let filters: Vec<_> = names
                .iter()
                .zip(&patterns)
                .map(|(name, pattern)| COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                })
                .collect();
            dialog.SetFileTypes(&filters)?;
            dialog.SetFileTypeIndex(format_index(format))?;
            dialog.SetDefaultExtension(&HSTRING::from(format.ext()))?;
            dialog.SetTitle(&HSTRING::from(crate::i18n::t("Salvar imagem")))?;
            let stem = path
                .and_then(Path::file_stem)
                .filter(|s| !s.is_empty())
                .unwrap_or(std::ffi::OsStr::new("LumeView"));
            dialog.SetFileName(&HSTRING::from(format!(
                "{}.{}",
                stem.to_string_lossy(),
                format.ext()
            )))?;
            if let Some(parent) = path.and_then(Path::parent).filter(|p| p.is_dir()) {
                let folder: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(parent.as_os_str()), None)?;
                dialog.SetFolder(&folder)?;
            }
            let custom: IFileDialogCustomize = dialog.cast()?;
            custom.StartVisualGroup(QUALITY_GROUP, &HSTRING::from(crate::i18n::t("Qualidade")))?;
            custom.AddComboBox(QUALITY)?;
            for value in QUALITY_PRESETS {
                custom.AddControlItem(QUALITY, u32::from(value), &HSTRING::from(quality_label(value)))?;
            }
            custom.SetSelectedControlItem(QUALITY, u32::from(quality))?;
            custom.EndVisualGroup()?;
            set_quality_visibility(&custom, format)?;
            const PRESERVE_METADATA: u32 = 104;
            if source_present {
                custom.AddCheckButton(
                    PRESERVE_METADATA,
                    &HSTRING::from(crate::i18n::t("Preservar metadados")),
                    false,
                )?;
            }
            let events: IFileDialogEvents = FormatEvents.into();
            let cookie = dialog.Advise(&events)?;
            let owner = HWND(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow());
            let result = dialog.Show(owner);
            let _ = dialog.Unadvise(cookie);
            if let Err(error) = result {
                if error.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                    return Ok(None);
                }
                return Err(error);
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let value = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            let path = PathBuf::from(value?);
            let selected = selected_format(dialog.GetFileTypeIndex()?);
            let actual = match path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("jpg" | "jpeg") => Format::Jpeg,
                Some("png") => Format::Png,
                Some("webp") => Format::Webp,
                Some("jxl") => Format::Jxl,
                _ => selected,
            };
            let preserve_metadata = source_present
                && custom.GetCheckButtonState(PRESERVE_METADATA)?.as_bool();
            let quality = if actual == Format::Png {
                None
            } else {
                let selected_quality = custom.GetSelectedControlItem(QUALITY)?;
                QUALITY_PRESETS.into_iter().find(|&value| u32::from(value) == selected_quality)
            };
            Ok(Some(Choice { path, format: actual, quality, preserve_metadata }))
        }
    };
    run().map_err(|error| error.to_string())
}
#[cfg(not(windows))]
pub fn choose(
    _path: Option<&Path>,
    _format: Format,
    _quality: u8,
) -> Result<Option<Choice>, String> {
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_filter_indices_round_trip() {
        for format in [Format::Jpeg, Format::Png, Format::Webp, Format::Jxl] {
            assert_eq!(selected_format(format_index(format)), format);
        }
    }
}
