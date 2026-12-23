//! Main thread: tray icon, menu and keyboard hook.

use crate::{autostart, hook, settings_ui, worker};
use std::{cell::Cell, sync::mpsc};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::LibraryLoader::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const CLASS: PCWSTR = w!("U92KnobMain");
const WM_TRAY: u32 = WM_APP + 20;
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 21;

const ID_SETTINGS: usize = 1;
const ID_AUTOSTART: usize = 2;
const ID_EXIT: usize = 3;

thread_local!(static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) });

/// Sends a message to the running copy's main window.
pub fn post(msg: u32) {
    unsafe {
        if let Ok(h) = FindWindowW(CLASS, None) {
            let _ = PostMessageW(Some(h), msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
        let hwnd = CreateWindowExW(Default::default(), CLASS, w!("U92Knob"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;

        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("worker".into()).stack_size(512 * 1024).spawn(move || worker::run(tx)).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        let overlay = HWND(rx.recv().map_err(|_| Error::from(E_FAIL))?? as _);

        // Let a normal settings window reach a copy that runs as administrator.
        for (h, m) in [(hwnd, WM_OPEN_SETTINGS), (hwnd, WM_CLOSE), (overlay, worker::WM_RELOAD), (overlay, worker::WM_PREVIEW)] {
            let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
        }

        let hook = hook::install(overlay, worker::WM_KEY)?;
        dark_menus();
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        add_icon(hwnd);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = UnhookWindowsHookEx(hook);
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
    }
    Ok(())
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

unsafe fn add_icon(hwnd: HWND) {
    let mut d = icon_data(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = WM_TRAY;
    let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
    if let Ok(module) = GetModuleHandleW(None) {
        if let Ok(icon) = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, w, h, LR_SHARED) {
            d.hIcon = HICON(icon.0);
        }
    }
    for (to, from) in d.szTip.iter_mut().zip("U92Knob".encode_utf16()) {
        *to = from;
    }
    let _ = Shell_NotifyIconW(NIM_ADD, &d);
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
}

/// Makes classic popup menus follow the dark theme. Undocumented, so a missing export is fine.
pub unsafe fn dark_menus() {
    if let Ok(ux) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as _)) {
            const ALLOW_DARK: i32 = 1;
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(ALLOW_DARK);
        }
    }
}

/// The settings window is a separate short-lived process, so its memory is returned on close.
fn open_settings() {
    if settings_ui::focus_existing() {
        return;
    }
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--settings").spawn();
    }
}

unsafe fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let device = worker::DEVICE.lock().unwrap().clone();
    let status = HSTRING::from(match device {
        Some(d) => format!("Controlling {}", d.replace('&', "&&")),
        None => "No output device found".into(),
    });
    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &status);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings"));
    let check = if autostart::enabled() { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, MF_STRING | check, ID_AUTOSTART, w!("Start with Windows"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w!("Exit"));
    let _ = SetMenuDefaultItem(menu, ID_SETTINGS as u32, 0);
    let _ = SetForegroundWindow(hwnd);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, hwnd, None);
    let _ = DestroyMenu(menu);
    match picked.0 as usize {
        ID_SETTINGS => open_settings(),
        ID_AUTOSTART => autostart::set(!autostart::enabled()),
        ID_EXIT => PostQuitMessage(0),
        _ => {}
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => match lp.0 as u32 & 0xFFFF {
                NIN_SELECT => open_settings(),
                WM_CONTEXTMENU => show_menu(hwnd, wp.0 as i16 as i32, (wp.0 >> 16) as i16 as i32),
                _ => {}
            },
            WM_OPEN_SETTINGS => open_settings(),
            WM_CLOSE | WM_ENDSESSION => PostQuitMessage(0),
            m if m != 0 && m == TASKBAR_CREATED.get() => add_icon(hwnd),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}
