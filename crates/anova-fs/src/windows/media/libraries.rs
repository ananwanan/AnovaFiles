//! Preflight the exact imports in the application's delay-load table.
use super::{Error, Result};
use std::ffi::CStr;
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HSTRING, PCSTR},
};

pub(super) struct Module(HMODULE);

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: This guard owns one loader reference. The delay-load helper
        // keeps its own reference for as long as its imports are bound.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

fn probe(file: &str, exports: &[&CStr]) -> Result<Module> {
    // SAFETY: Only constant system DLL names are supplied, never preview input.
    let handle =
        unsafe { LoadLibraryExW(&HSTRING::from(file), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|_| Error::Unavailable)?;
    let module = Module(handle);
    for export in exports {
        // SAFETY: The guard owns the module and each C string is terminated.
        // Only check presence. All actual calls use the Windows SDK bindings.
        if unsafe { GetProcAddress(handle, PCSTR(export.as_ptr().cast())) }.is_none() {
            return Err(Error::Unavailable);
        }
    }
    Ok(module)
}

pub(super) fn load() -> Result<[Module; 2]> {
    Ok([
        probe(
            "mfplat.dll",
            &[
                c"MFStartup",
                c"MFShutdown",
                c"MFCreateMFByteStreamOnStreamEx",
                c"MFCreateMediaType",
                c"MFCreateAttributes",
            ],
        )?,
        probe("mfreadwrite.dll", &[c"MFCreateSourceReaderFromByteStream"])?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the optional Windows Media Foundation feature"]
    fn installed_video_imports_resolve() {
        assert!(load().is_ok());
    }

    #[test]
    fn missing_library_or_export_is_a_recoverable_preview_error() {
        assert!(matches!(
            probe("AnovaFilesMissingMediaFixture.dll", &[]),
            Err(Error::Unavailable)
        ));
        assert!(matches!(
            probe("kernel32.dll", &[c"AnovaFilesMissingExport"]),
            Err(Error::Unavailable)
        ));
        assert!(probe("kernel32.dll", &[c"GetCurrentProcessId"]).is_ok());
    }
}
