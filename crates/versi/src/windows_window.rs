use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW};
use windows_sys::core::BOOL;

// SAFETY: callback signature is required by `EnumWindows`. `lparam` is always
// a pointer to writable `HWND` storage provided by `find_versi_window`.
unsafe extern "system" fn match_versi_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut title = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    if len <= 0 {
        return TRUE;
    }

    // The title is "Versi", or carries a suffix such as "Versi - Node v20.11.0".
    let title = String::from_utf16_lossy(&title[..len as usize]);
    if title == "Versi" || title.starts_with("Versi - ") {
        // SAFETY: `lparam` points to stack storage owned by the caller for
        // the entire `EnumWindows` call.
        unsafe { *(lparam as *mut HWND) = hwnd };
        return 0;
    }

    TRUE
}

pub(crate) fn find_versi_window() -> Option<HWND> {
    let mut found: HWND = ptr::null_mut();
    // SAFETY: callback and `lparam` both satisfy `EnumWindows` requirements.
    unsafe {
        EnumWindows(Some(match_versi_window), &mut found as *mut HWND as LPARAM);
    }
    if found.is_null() { None } else { Some(found) }
}
