//! Global keyboard hook for the three volume keys.
//!
//! Windows holds every key press on the PC until this callback returns, so it only decides
//! "ours or not" and posts a message. Audio and drawing happen on the worker thread.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use windows::{
    core::*,
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}},
};

/// True while there is a device to control. Otherwise keys go to Windows untouched.
pub static READY: AtomicBool = AtomicBool::new(false);
/// True while a knob press means play/pause. That needs no audio device, so it ignores `READY`.
pub static PLAY_PAUSE: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: AtomicU32 = AtomicU32::new(0);
static HELD: AtomicU32 = AtomicU32::new(0);

/// Installs the hook on the calling thread, which must pump messages. Each volume key press is
/// posted to `target` as `msg` with the virtual key in `wParam`.
pub fn install(target: HWND, msg: u32) -> Result<HHOOK> {
    TARGET.store(target.0 as isize, Relaxed);
    MESSAGE.store(msg, Relaxed);
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(callback), Some(GetModuleHandleW(None)?.into()), 0) }
}

unsafe extern "system" fn callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let vk = (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode;
        if (VK_VOLUME_MUTE.0 as u32..=VK_VOLUME_UP.0 as u32).contains(&vk) {
            let bit = 1 << (vk - VK_VOLUME_MUTE.0 as u32);
            match wparam.0 as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let press = vk == VK_VOLUME_MUTE.0 as u32;
                    let ours = READY.load(Relaxed) || press && PLAY_PAUSE.load(Relaxed);
                    // A held press must not flip back and forth.
                    let repeat = HELD.load(Relaxed) & bit != 0;
                    if !(repeat && press) {
                        let hwnd = HWND(TARGET.load(Relaxed) as _);
                        let _ = PostMessageW(Some(hwnd), MESSAGE.load(Relaxed), WPARAM(vk as usize), LPARAM(ours as isize));
                    }
                    if ours {
                        HELD.fetch_or(bit, Relaxed);
                        return LRESULT(1);
                    }
                }
                // Swallow a key-up only if its key-down was swallowed.
                WM_KEYUP | WM_SYSKEYUP if HELD.fetch_and(!bit, Relaxed) & bit != 0 => return LRESULT(1),
                _ => {}
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
