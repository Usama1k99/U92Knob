//! Worker thread: owns the audio device and the overlay. Sleeps until a message arrives.

use crate::{
    audio::Audio,
    fullscreen, hook,
    overlay::{Hit, Overlay},
    settings::{Press, Settings},
    sonar,
};
use std::{cell::RefCell, sync::{atomic::Ordering::Relaxed, mpsc::Sender, Mutex}};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

/// A volume key was pressed: `wParam` = virtual key, `lParam` = 1 if it was swallowed.
pub const WM_KEY: u32 = WM_APP + 1;
/// Output devices changed.
pub const WM_DEVICES: u32 = WM_APP + 2;
/// The settings file changed.
pub const WM_RELOAD: u32 = WM_APP + 3;
/// Show the overlay as a preview: `wParam` = 1 for the in-game look.
pub const WM_PREVIEW: u32 = WM_APP + 4;

/// Name of the controlled device, for the tray menu.
pub static DEVICE: Mutex<Option<String>> = Mutex::new(None);

struct Worker {
    audio: Audio,
    overlay: Overlay,
    settings: Settings,
}

thread_local!(static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) });

/// Thread body. Sends the overlay's window handle once ready.
pub fn run(ready: Sender<Result<isize>>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let start = || -> Result<Worker> {
        let settings = Settings::load();
        let overlay = Overlay::new(Some(wndproc))?;
        let mut audio = Audio::new(settings.device_id.clone())?;
        audio.watch(overlay.hwnd, WM_DEVICES);
        Ok(Worker { audio, overlay, settings })
    };
    match start() {
        Ok(w) => {
            w.publish();
            let hwnd = w.overlay.hwnd.0 as isize;
            WORKER.set(Some(w));
            let _ = ready.send(Ok(hwnd));
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    }
    unsafe {
        let mut m = MSG::default();
        loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&m);
            }
            match with(|w| w.tick()).flatten() {
                Some(0) => {}
                wait => { MsgWaitForMultipleObjectsEx(None, wait.unwrap_or(u32::MAX), QS_ALLINPUT, MWMO_INPUTAVAILABLE); }
            }
        }
    }
}

fn with<R>(f: impl FnOnce(&mut Worker) -> R) -> Option<R> {
    // Window calls made while the worker is borrowed can re-enter the window procedure.
    WORKER.with(|w| w.try_borrow_mut().ok().and_then(|mut w| w.as_mut().map(f)))
}

impl Worker {
    /// Draws if needed and returns how long to sleep.
    fn tick(&mut self) -> Option<u32> {
        if self.overlay.idle_for() == Some(0) {
            self.overlay.frame();
        }
        self.overlay.idle_for()
    }

    fn key(&mut self, vk: VIRTUAL_KEY, ours: bool) {
        if ours && vk == VK_VOLUME_MUTE && self.settings.press == Press::PlayPause {
            return play_pause();
        }
        let step = self.settings.step_percent;
        self.audio.sync();
        if ours {
            let act = |a: &Audio| {
                let Some(dev) = a.current() else { return Err(Error::from(E_FAIL)) };
                match vk {
                    VK_VOLUME_UP => dev.step(true, step),
                    VK_VOLUME_DOWN => dev.step(false, step),
                    _ => dev.toggle_mute(),
                }
            };
            // The device may have gone away since the last press: look again once.
            if act(&self.audio).is_err() {
                self.audio.refresh();
                let _ = act(&self.audio);
            }
            self.show();
        }
        self.publish();
    }

    fn show(&mut self) {
        let Some(dev) = self.audio.current() else { return };
        let Ok((level, muted)) = dev.state() else { return };
        self.overlay.show(&self.settings, fullscreen::detect().as_ref(), &dev.name, level, muted);
    }

    fn preview(&mut self, in_game: bool) {
        let mut s = self.settings.clone();
        s.show_overlay = true;
        let (name, level, muted) = match self.audio.sync().and_then(|d| Some((d.name.clone(), d.state().ok()?))) {
            Some((n, (l, m))) => (n, l, m),
            None => ("Speakers".into(), 0.5, false),
        };
        let screen = in_game.then(|| fullscreen::Fullscreen {
            monitor: unsafe { RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) } },
            dpi: unsafe { GetDpiForSystem() },
        });
        self.overlay.show(&s, screen.as_ref(), &name, level, muted);
    }

    fn publish(&self) {
        let dev = self.audio.current();
        hook::READY.store(dev.is_some(), Relaxed);
        hook::PLAY_PAUSE.store(self.settings.press == Press::PlayPause, Relaxed);
        *DEVICE.lock().unwrap() = dev.map(|d| d.name.clone());
    }

    fn mouse(&mut self, msg: u32, x: i32, y: i32) {
        let hit = self.overlay.hit(x, y);
        let Some(dev) = self.audio.current() else { return };
        match (msg, hit) {
            (WM_LBUTTONDOWN, Some(Hit::Speaker)) => { let _ = dev.toggle_mute(); }
            (WM_LBUTTONDOWN, Some(Hit::Slider(v))) => {
                self.overlay.dragging = true;
                let _ = dev.set(v);
            }
            (WM_MOUSEMOVE, Some(Hit::Slider(v))) if self.overlay.dragging => { let _ = dev.set(v); }
            (WM_LBUTTONUP, _) => self.overlay.dragging = false,
            _ => return,
        }
        self.show();
    }
}

/// Presses the media key, so Windows picks the player just as it does for a real one.
fn play_pause() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MEDIA_PLAY_PAUSE, dwFlags: KEYEVENTF_EXTENDEDKEY | flags, ..Default::default() } },
    };
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    unsafe {
        match msg {
            WM_KEY => { with(|w| w.key(VIRTUAL_KEY(wp.0 as u16), lp.0 != 0)); }
            WM_DEVICES => { with(|w| { w.audio.refresh(); w.publish() }); }
            WM_RELOAD => {
                with(|w| {
                    w.settings = Settings::load();
                    w.audio.set_manual(w.settings.device_id.clone());
                    w.publish();
                });
            }
            WM_PREVIEW => { with(|w| w.preview(wp.0 == 1)); }
            // Never become the active window, even when clicked.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with(|w| w.mouse(msg, xy().0, xy().1));
            }
            WM_LBUTTONUP => {
                with(|w| w.mouse(msg, xy().0, xy().1));
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => { with(|w| w.overlay.dragging = false); }
            WM_MOUSEMOVE => {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
                with(|w| { w.overlay.hover = true; w.mouse(msg, xy().0, xy().1) });
            }
            WM_MOUSELEAVE => { with(|w| w.overlay.hover = false); }
            WM_MOUSEWHEEL => {
                let up = (wp.0 >> 16) as i16 > 0;
                with(|w| w.key(if up { VK_VOLUME_UP } else { VK_VOLUME_DOWN }, true));
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

/// Text report for bug reports.
pub fn probe() -> String {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let s = Settings::load();
    let audio = match Audio::new(s.device_id.clone()) {
        Ok(a) => a,
        Err(e) => return format!("Audio is unavailable: {e}"),
    };
    let mut out = format!("U92Knob {}\nSettings: {s:?}\nSonar output ids: {:?}\nOutput devices:\n", env!("CARGO_PKG_VERSION"), sonar::output_ids());
    for d in audio.list() {
        let (level, muted) = d.state().unwrap_or_default();
        out += &format!("  {} ({})  {:.0}%{}  {}\n", d.name, d.adapter, level * 100.0, if muted { " muted" } else { "" }, d.id);
    }
    out + &match audio.current() {
        Some(d) => format!("Controlling: {} ({})", d.name, d.adapter),
        None => "Controlling: nothing, volume keys go to Windows".into(),
    }
}
