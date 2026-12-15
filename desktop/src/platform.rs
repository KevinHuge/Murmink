//! A target is captured on hotkey down and consumed at most once on the UI thread.
#[cfg(target_os = "macos")]
mod os {
    use std::ffi::{c_char, c_void, CStr, CString};
    extern "C" {
        fn vi_permission(ask: i32) -> i32;
        fn vi_capture() -> i32;
        fn vi_write(s: *const c_char) -> i32;
        fn vi_mic() -> i32;
        fn vi_request_mic() -> i32;
        fn vi_reset();
        fn vi_grab_text() -> *mut c_char;
        fn vi_free_string(p: *mut c_char);
        fn vi_show_hud(nswindow: *mut c_void);
        fn vi_hide_hud(nswindow: *mut c_void);
    }
    pub fn show_hud(hud: &tauri::WebviewWindow) {
        if let Ok(ptr) = hud.ns_window() {
            unsafe { vi_show_hud(ptr) };
        }
    }
    pub fn hide_hud(hud: &tauri::WebviewWindow) {
        if let Ok(ptr) = hud.ns_window() {
            unsafe { vi_hide_hud(ptr) };
        }
    }
    pub fn request_mic() -> bool {
        unsafe { vi_request_mic() != 0 }
    }
    pub fn grab_text() -> Option<String> {
        unsafe {
            let ptr = vi_grab_text();
            if ptr.is_null() {
                return None;
            }
            let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            vi_free_string(ptr);
            (!text.trim().is_empty()).then_some(text)
        }
    }
    pub struct Target;
    impl Target {
        pub fn capture() -> Result<Option<Self>, String> {
            match unsafe { vi_capture() } {
                -1 => Err("Protected text field".into()),
                1 => Ok(Some(Self)),
                _ => Ok(None),
            }
        }
        pub fn insert(self, s: &str) -> bool {
            CString::new(s).is_ok_and(|v| unsafe { vi_write(v.as_ptr()) == 1 })
        }
    }
    impl Drop for Target {
        fn drop(&mut self) {
            unsafe { vi_reset() }
        }
    }
    pub fn permissions(ask: bool) -> (bool, i32) {
        unsafe { (vi_permission(ask as i32) != 0, vi_mic()) }
    }
}
#[cfg(windows)]
mod os {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    #[derive(PartialEq)]
    pub struct Target(isize, isize, i32, i32);
    impl Target {
        pub fn capture() -> Result<Option<Self>, String> {
            unsafe {
                let h = GetForegroundWindow();
                let mut info: GUITHREADINFO = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
                if h.is_null() || GetGUIThreadInfo(0, &mut info) == 0 || info.hwndFocus.is_null() {
                    return Ok(None);
                }
                // Limit synthetic input to native editable text controls.
                let mut class = [0_u16; 128];
                let n = GetClassNameW(info.hwndFocus, class.as_mut_ptr(), class.len() as i32);
                let name = String::from_utf16_lossy(&class[..n as usize]).to_lowercase();
                if name != "edit" && !name.starts_with("richedit") {
                    return Ok(None);
                }
                if GetWindowLongW(info.hwndFocus, GWL_STYLE) & 0x20 != 0 {
                    return Err("Protected field".into());
                }
                if info.hwndCaret.is_null() {
                    return Ok(None);
                }
                Ok(Some(Self(
                    h as isize,
                    info.hwndFocus as isize,
                    info.rcCaret.left,
                    info.rcCaret.top,
                )))
            }
        }
        pub fn insert(self, s: &str) -> bool {
            if Self::capture().ok().flatten() != Some(self) {
                return false;
            }
            let mut events = Vec::new();
            for unit in s.encode_utf16() {
                for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                    let mut e: INPUT = unsafe { std::mem::zeroed() };
                    e.r#type = INPUT_KEYBOARD;
                    e.Anonymous.ki.wScan = unit;
                    e.Anonymous.ki.dwFlags = flags;
                    events.push(e);
                }
            }
            unsafe {
                SendInput(
                    events.len() as u32,
                    events.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                ) == events.len() as u32
            }
        }
    }
    pub fn permissions(_: bool) -> (bool, i32) {
        (true, -1)
    }
    pub fn grab_text() -> Option<String> {
        None
    }
    pub fn show_hud(hud: &tauri::WebviewWindow) {
        let _ = hud.show();
    }
    pub fn hide_hud(hud: &tauri::WebviewWindow) {
        let _ = hud.hide();
    }
}
#[cfg(target_os = "linux")]
mod os {
    // X11 focus alone cannot prove the text caret hasn't moved. Keep results
    // in the preview until a compositor/IME-specific adapter can verify it.
    pub struct Target;
    impl Target {
        pub fn capture() -> Result<Option<Self>, String> {
            Ok(None)
        }
        pub fn insert(self, _: &str) -> bool {
            false
        }
    }
    pub fn permissions(_: bool) -> (bool, i32) {
        (false, -1)
    }
    pub fn grab_text() -> Option<String> {
        None
    }
    pub fn show_hud(hud: &tauri::WebviewWindow) {
        let _ = hud.show();
    }
    pub fn hide_hud(hud: &tauri::WebviewWindow) {
        let _ = hud.hide();
    }
}
pub use os::*;
