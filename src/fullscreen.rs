//! Detects fullscreen and borderless apps.

use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};

pub struct Fullscreen {
    pub monitor: RECT,
    pub dpi: u32,
}

/// The screen of the foreground app, if that app is fullscreen.
pub fn detect() -> Option<Fullscreen> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let screen = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(screen, &mut mi).as_bool() {
            return None;
        }
        // Exclusive fullscreen counts whatever the window looks like: getting it wrong there
        // would throw the player out of the game.
        let exclusive = SHQueryUserNotificationState() == Ok(QUNS_RUNNING_D3D_FULL_SCREEN);
        if !exclusive && !covers(hwnd, mi.rcMonitor) {
            return None;
        }
        let (mut dpi, mut y) = (96, 96);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
        Some(Fullscreen { monitor: mi.rcMonitor, dpi })
    }
}

unsafe fn covers(hwnd: HWND, m: RECT) -> bool {
    if hwnd.is_invalid() || hwnd == GetShellWindow() || hwnd == GetDesktopWindow() {
        return false;
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut class) as usize;
    // The desktop and Alt+Tab are fullscreen windows too.
    if matches!(String::from_utf16_lossy(&class[..n]).as_str(), "WorkerW" | "Progman" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame") {
        return false;
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() {
        return false;
    }
    // A maximised window with a title bar covers the screen when the taskbar auto-hides.
    let titled = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom && !(titled && IsZoomed(hwnd).as_bool())
}
