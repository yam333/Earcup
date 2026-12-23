//! What the app needs from Windows apart from Bluetooth.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Held by the app for as long as it runs.
const OPEN: &str = "Local\\Earcup";
/// The same for the setup window.
const SETUP_OPEN: &str = "Local\\Earcup.Setup";

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn open_page(address: &str) {
    let page = wide(address);
    unsafe { ShellExecuteW(null_mut(), null(), page.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Whether Windows is set to show animations.
pub fn animations_enabled() -> bool {
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut c_void, 0) };
    on != 0
}

/// Opens the window in the middle of the screen, and no larger than fits
/// above the taskbar. Many laptops leave less than 700 points of height.
pub fn fit(window: &slint::Window, width: u32, height: u32) {
    let mut area = RECT::default();
    let (scale, border) = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut RECT as *mut c_void, 0);
        let edge = GetSystemMetrics(SM_CYSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
        (GetDpiForSystem() as f32 / 96.0, GetSystemMetrics(SM_CYCAPTION) + 2 * edge)
    };
    let room = (area.right - area.left, area.bottom - area.top - border);
    if room.0 <= 0 || room.1 <= 0 {
        return;
    }
    let size = |wanted: u32, room: i32| ((wanted as f32 * scale) as i32).min(room);
    let (width, height) = (size(width, room.0), size(height, room.1));
    window.set_size(slint::PhysicalSize::new(width as u32, height as u32));
    window.set_position(slint::PhysicalPosition::new(
        area.left + (room.0 - width) / 2,
        area.top + (room.1 - height) / 2,
    ));
}

/// The headphones only talk to one program at a time, so a second copy would
/// find them busy. It brings the first one forward instead.
pub fn only_copy() -> bool {
    first(OPEN, "Earcup")
}

/// Two setups at once would undo each other's work.
pub fn only_setup() -> bool {
    first(SETUP_OPEN, "Earcup Setup")
}

fn first(name: &str, title: &str) -> bool {
    unsafe {
        // Never closed: it has to last as long as the process.
        CreateMutexW(null(), 0, wide(name).as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Some(window) = own_window(title) {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
    false
}

pub fn app_is_open() -> bool {
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(OPEN).as_ptr());
        !mutex.is_null() && CloseHandle(mutex) != 0
    }
}

/// Asks the app to close, as its close button would. False if it stays open.
pub fn close_app() -> bool {
    if let Some(window) = own_window("Earcup").filter(|_| app_is_open()) {
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
    }
    for _ in 0..50 {
        if !app_is_open() {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    false
}

/// The window of this program that has the keyboard.
pub fn window_in_front() -> Option<isize> {
    let window = unsafe { GetActiveWindow() };
    (!window.is_null()).then_some(window as isize)
}

/// The window title takes the color of the sheet below it. Windows 10 can't.
pub fn color_title_bar(title: &str, [paper, ink]: [slint::Color; 2]) {
    let Some(window) = window(title, |process| process == std::process::id()) else { return };
    for (what, color) in [(DWMWA_CAPTION_COLOR, paper), (DWMWA_TEXT_COLOR, ink)] {
        let value = u32::from_le_bytes([color.red(), color.green(), color.blue(), 0]);
        unsafe { DwmSetWindowAttribute(window, what as u32, &value as *const u32 as *const c_void, 4) };
    }
}

fn own_window(title: &str) -> Option<HWND> {
    window(title, |process| program(process).is_some_and(|name| name.to_lowercase().starts_with("earcup")))
}

/// Any program can have a window with this title: Explorer does, when it shows
/// a folder of that name. So the process has to match as well.
fn window(title: &str, wanted: impl Fn(u32) -> bool) -> Option<HWND> {
    let title = wide(title);
    let mut window = null_mut();
    loop {
        unsafe {
            window = FindWindowExW(null_mut(), window, null(), title.as_ptr());
            if window.is_null() {
                return None;
            }
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            if wanted(process) {
                return Some(window);
            }
        }
    }
}

/// The file name of a running program.
fn program(process: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    let done = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let done = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        done
    };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    (done != 0).then(|| path.rsplit('\\').next().unwrap_or_default().to_owned())
}
