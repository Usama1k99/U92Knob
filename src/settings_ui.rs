//! Settings window: a small immediate-mode UI drawn with Direct2D.
//!
//! Runs as its own process (`U92Knob.exe --settings`). Changes are saved at once and the running
//! copy is told to reload, so there is no Save button.

use crate::{
    audio::Audio,
    autostart,
    gfx::*,
    monitors::{self, Monitor},
    overlay,
    settings::{GameMode, Position, Press, Settings},
    tray, worker,
};
use std::{cell::RefCell, collections::HashMap, time::Instant};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::IDWriteTextFormat,
            Dwm::*,
            Gdi::*,
        },
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};

pub const CLASS: PCWSTR = w!("U92KnobSettings");
const W: f32 = 720.0;
const H: f32 = 620.0;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
/// `wParam` of `WM_APP`: which menu to open.
const PICK_DEVICE: usize = 0;
const PICK_MONITOR: usize = 1;
const UPSTREAM: PCWSTR = w!("https://github.com/hartmanfrost/SonarKnob");

/// The knob's sweep, in degrees clockwise from "right".
const DIAL: (f32, f32) = (135.0, 405.0);

struct Palette {
    light: bool,
    bg: Color,
    card: Color,
    line: Color,
    text: Color,
    dim: Color,
    control: Color,
    hover: Color,
    accent: Color,
    on_accent: Color,
}

impl Palette {
    fn new() -> Self {
        if light_apps() {
            Self { light: true, bg: rgb(0xF3F3F1), card: rgb(0xFFFFFF), line: rgba(0, 0.08), text: rgb(0x1C1B1A), dim: rgb(0x65625E), control: rgb(0xE6E5E2), hover: rgb(0xDAD8D4), accent: rgb(0xD9530B), on_accent: rgb(0xFFFFFF) }
        } else {
            Self { light: false, bg: rgb(0x1B1A19), card: rgb(0x262524), line: rgba(0xFFFFFF, 0.07), text: rgb(0xF5F3F0), dim: rgb(0xA6A29C), control: rgb(0x3A3836), hover: rgb(0x474441), accent: rgb(0xFF7A1F), on_accent: rgb(0x1B1A19) }
        }
    }
}

struct Fonts {
    title: IDWriteTextFormat,
    number: IDWriteTextFormat,
    heading: IDWriteTextFormat,
    body: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

#[derive(Default)]
struct Input {
    mouse: (f32, f32),
    down: bool,
    pressed: bool,
    released: bool,
    wheel: i32,
    key: Option<VIRTUAL_KEY>,
}

/// How a widget is being used this frame.
#[derive(Clone, Copy, Default)]
struct Use {
    hover: bool,
    held: bool,
    clicked: bool,
    /// -1 or 1 from the arrow keys.
    nudge: i32,
}

struct App {
    hwnd: HWND,
    window: ID2D1HwndRenderTarget,
    c: Canvas,
    fonts: Fonts,
    pal: Palette,
    settings: Settings,
    audio: Audio,
    autostart: bool,
    monitors: Vec<Monitor>,
    input: Input,
    /// Widget being pressed, and widget with keyboard focus.
    active: Option<u32>,
    focus: Option<u32>,
    show_focus: bool,
    order: Vec<u32>,
    anim: HashMap<u32, f32>,
    moving: bool,
    last: Instant,
    dt: f32,
    level: f32,
    muted: bool,
    dial: f32,
    speaker: SpeakerState,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// Brings an open settings window to the front, if there is one.
pub fn focus_existing() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return false };
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        true
    }
}

pub fn run() -> Result<()> {
    if focus_existing() {
        return Ok(());
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let module = GetModuleHandleW(None)?;
        tray::dark_menus();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(module.into()), PCWSTR(1 as _))?,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(Default::default(), CLASS, w!("U92Knob"), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, Some(module.into()), None)?;
        let dpi = GetDpiForWindow(hwnd);
        place(hwnd, dpi);

        let gfx = Gfx::new()?;
        let window = gfx.d2d.CreateHwndRenderTarget(
            &D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, ..Default::default() },
            &D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: client(hwnd), presentOptions: D2D1_PRESENT_OPTIONS_NONE },
        )?;
        window.SetDpi(dpi as f32, dpi as f32);
        let fonts = Fonts { title: gfx.font(21.0, 600)?, number: gfx.font(34.0, 600)?, heading: gfx.font(15.0, 600)?, body: gfx.font(13.5, 400)?, small: gfx.font(12.0, 400)? };
        let settings = Settings::load();
        let audio = Audio::new(settings.device_id.clone())?;
        let (level, muted) = audio.current().and_then(|d| d.state().ok()).unwrap_or_default();
        let mut app = App {
            hwnd, fonts, settings, audio, level, muted,
            c: Canvas::new(gfx, window.cast()?)?,
            window,
            pal: Palette::new(),
            autostart: autostart::enabled(),
            monitors: monitors::list(),
            input: Input { mouse: (-1.0, -1.0), ..Default::default() },
            active: None, focus: None, show_focus: false,
            order: Vec::new(), anim: HashMap::new(), moving: false,
            last: Instant::now(), dt: 0.0,
            dial: 0.0,
            speaker: SpeakerState::default(),
        };
        app.theme();
        app.audio.watch(hwnd, worker::WM_DEVICES);
        APP.set(Some(app));
        SetTimer(Some(hwnd), 1, 120, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        APP.take();
    }
    Ok(())
}

/// Sizes the window for `dpi` and centres it on its screen.
unsafe fn place(hwnd: HWND, dpi: u32) {
    let k = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (W * k) as i32, bottom: (H * k) as i32 };
    let _ = AdjustWindowRectExForDpi(&mut r, STYLE, false, Default::default(), dpi);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
    let (w, h, a) = (r.right - r.left, r.bottom - r.top, mi.rcWork);
    let _ = SetWindowPos(hwnd, None, (a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn client(hwnd: HWND) -> D2D_SIZE_U {
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    D2D_SIZE_U { width: r.right as u32, height: r.bottom as u32 }
}

impl App {
    fn theme(&mut self) {
        self.pal = Palette::new();
        let dark = BOOL(!self.pal.light as i32);
        let b = |c: f32| (c * 255.0).round() as u32;
        let caption = COLORREF(b(self.pal.bg.r) | b(self.pal.bg.g) << 8 | b(self.pal.bg.b) << 16);
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as _, 4);
        }
    }

    // ---- toolkit ----

    fn anim(&mut self, id: u32, target: f32) -> f32 {
        let v = self.anim.entry(id).or_insert(target);
        self.moving |= ease(v, target, self.dt, 0.05);
        *v
    }

    fn interact(&mut self, id: u32, r: Rect) -> Use {
        self.order.push(id);
        let hover = r.contains(self.input.mouse) && self.active.is_none_or(|a| a == id);
        if hover && self.input.pressed {
            self.active = Some(id);
            self.focus = Some(id);
            self.show_focus = false;
        }
        let held = self.active == Some(id);
        let mut u = Use { hover, held, clicked: held && hover && self.input.released, nudge: 0 };
        if self.focus == Some(id) {
            match self.input.key {
                Some(VK_SPACE | VK_RETURN) => u.clicked = true,
                Some(VK_LEFT | VK_DOWN) => u.nudge = -1,
                Some(VK_RIGHT | VK_UP) => u.nudge = 1,
                _ => {}
            }
        }
        u
    }

    fn focus_ring(&self, id: u32, r: Rect, radius: f32) {
        if self.show_focus && self.focus == Some(id) {
            self.c.border(r.inflate(3.0), radius + 3.0, self.pal.text, 1.5);
        }
    }

    fn card(&self, r: Rect) {
        self.c.fill(r, 10.0, self.pal.card);
        self.c.border(r, 10.0, self.pal.line, 1.0);
    }

    fn toggle(&mut self, id: u32, right: f32, mid: f32, on: bool) -> bool {
        let r = Rect::new(right - 40.0, mid - 10.0, 40.0, 20.0);
        let u = self.interact(id, r.inflate(6.0));
        let (t, h) = (self.anim(id, on as u8 as f32), self.anim(id + 5000, u.hover as u8 as f32));
        self.c.fill(r, 10.0, mix(mix(self.pal.control, self.pal.hover, h), self.pal.accent, t));
        self.c.circle((r.x + 10.0 + 20.0 * t, mid), 6.5 + h * 0.7, mix(self.pal.dim, self.pal.on_accent, t));
        self.focus_ring(id, r, 10.0);
        u.clicked
    }

    /// Slider with stops; returns the new value while it changes.
    fn slider(&mut self, id: u32, r: Rect, value: u32, min: u32, max: u32) -> Option<u32> {
        let u = self.interact(id, r.inflate(8.0));
        let span = (max - min) as f32;
        let mut next = value as i32 + u.nudge;
        if u.held {
            next = min as i32 + (((self.input.mouse.0 - r.x) / r.w) * span).round() as i32;
        }
        let next = next.clamp(min as i32, max as i32) as u32;
        let t = self.anim(id, (next - min) as f32 / span);
        let h = self.anim(id + 5000, if u.held { 1.0 } else { u.hover as u8 as f32 * 0.6 });
        let mid = r.y + r.h / 2.0;
        self.c.fill(Rect::new(r.x, mid - 2.0, r.w, 4.0), 2.0, self.pal.control);
        self.c.fill(Rect::new(r.x, mid - 2.0, r.w * t, 4.0), 2.0, self.pal.accent);
        self.c.circle((r.x + r.w * t, mid), 9.0, self.pal.card);
        self.c.circle((r.x + r.w * t, mid), 6.0 + h * 1.6, self.pal.accent);
        self.focus_ring(id, r, 6.0);
        (next != value).then_some(next)
    }

    fn segments(&mut self, id: u32, r: Rect, labels: &[&str], picked: usize) -> Option<usize> {
        self.c.fill(r, 7.0, self.pal.control);
        let w = (r.w - 4.0) / labels.len() as f32;
        let t = self.anim(id, picked as f32);
        self.c.fill(Rect::new(r.x + 2.0 + w * t, r.y + 2.0, w, r.h - 4.0), 5.5, self.pal.accent);
        let mut out = None;
        for (i, label) in labels.iter().enumerate() {
            let cell = Rect::new(r.x + 2.0 + w * i as f32, r.y, w, r.h);
            let u = self.interact(id + 1 + i as u32, cell);
            let near = (1.0 - (t - i as f32).abs()).max(0.0);
            let base = if u.hover { self.pal.text } else { self.pal.dim };
            self.c.text(label, &self.fonts.body, cell, Align::Center, mix(base, self.pal.on_accent, near));
            self.focus_ring(id + 1 + i as u32, cell.inflate(-2.0), 5.0);
            if u.clicked && i != picked {
                out = Some(i);
            }
        }
        out
    }

    /// A button that opens a menu below it.
    fn dropdown(&mut self, id: u32, r: Rect, label: &str, pad: f32, menu: usize) {
        let u = self.interact(id, r);
        let h = self.anim(id + 5000, u.hover as u8 as f32);
        let p = &self.pal;
        self.c.fill(r, 7.0, mix(p.control, p.hover, h));
        self.c.text(label, &self.fonts.body, Rect::new(r.x + pad, r.y, r.w - pad - 28.0, r.h), Align::Left, p.text);
        let (cx, cy) = (r.x + r.w - pad - 6.0, r.y + r.h / 2.0);
        self.c.line((cx - 4.0, cy - 2.0), (cx, cy + 2.0), p.dim, 1.5);
        self.c.line((cx, cy + 2.0), (cx + 4.0, cy - 2.0), p.dim, 1.5);
        self.focus_ring(id, r, 7.0);
        if u.clicked {
            unsafe { let _ = PostMessageW(Some(self.hwnd), WM_APP, WPARAM(menu), LPARAM(0)); }
        }
    }

    /// A drawing of the screen with the six places the overlay can go. `game` draws the in-game
    /// pill, `taskbar` a screen that no game covers.
    fn screen(&mut self, id: u32, r: Rect, picked: Position, game: bool, taskbar: bool, enabled: bool) -> Option<Position> {
        let p = &self.pal;
        self.c.fill(r, 8.0, if p.light { rgb(0xDFE3E8) } else { rgb(0x15171A) });
        self.c.border(r, 8.0, p.line, 1.0);
        let covered = !taskbar;
        let taskbar = if covered { 0.0 } else { 13.0 };
        if covered {
            // A crosshair, so the screen reads as a game.
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let ink = Color { a: 0.4, ..p.text };
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                self.c.line((cx + dx * 5.0, cy + dy * 5.0), (cx + dx * 12.0, cy + dy * 12.0), ink, 2.0);
            }
        } else {
            let bar = Rect::new(r.x + 1.0, r.y + r.h - taskbar - 1.0, r.w - 2.0, taskbar);
            self.c.fill(bar, 6.0, if p.light { rgb(0xF6F7F8) } else { rgb(0x282B30) });
            for i in 0..5 {
                self.c.fill(Rect::new(r.x + r.w / 2.0 - 27.0 + 11.0 * i as f32, bar.y + 3.5, 6.0, 6.0), 1.5, if p.light { rgb(0xB9C0C8) } else { rgb(0x4B5058) });
            }
        }
        let (w, h, gap) = if game { (40.0, 9.0, 5.0) } else { (54.0, 15.0, 7.0) };
        let mut out = None;
        for (i, pos) in Position::ALL.into_iter().enumerate() {
            let col = pos.column() as f32;
            let x = r.x + gap + (r.w - 2.0 * gap - w) * col / 2.0;
            let y = if pos.is_top() { r.y + gap } else { r.y + r.h - taskbar - gap - h };
            let area = Rect::new(r.x + r.w / 3.0 * col, if pos.is_top() { r.y } else { r.y + r.h / 2.0 }, r.w / 3.0, r.h / 2.0);
            let spot = Rect::new(x, y, w, h);
            let id = id + i as u32;
            let u = if enabled { self.interact(id, area) } else { Use::default() };
            let t = self.anim(id, (picked == pos && enabled) as u8 as f32);
            let hov = self.anim(id + 5000, u.hover as u8 as f32);
            let radius = if game { h / 2.0 } else { 4.0 };
            let ghost = Color { a: if enabled { 0.16 + 0.22 * hov } else { 0.08 }, ..self.pal.text };
            self.c.fill(spot, radius, mix(ghost, self.pal.accent, t));
            if t > 0.5 {
                let m = spot.y + spot.h / 2.0;
                self.c.fill(Rect::new(spot.x + w * 0.24, m - 1.0, w * 0.52, 2.0), 1.0, self.pal.on_accent);
            }
            self.focus_ring(id, spot, radius);
            if u.clicked {
                out = Some(pos);
            }
        }
        out
    }

    fn label(&self, s: &str, x: f32, mid: f32, w: f32) {
        self.c.text(s, &self.fonts.body, Rect::new(x, mid - 10.0, w, 20.0), Align::Left, self.pal.text);
    }

    // ---- the window ----

    fn frame(&mut self) {
        let now = Instant::now();
        self.dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        self.moving = false;
        self.order.clear();
        let before = (self.settings.clone(), self.autostart);
        let mut preview = None;
        unsafe {
            self.window.BeginDraw();
            self.window.Clear(Some(&self.pal.bg));
        }
        self.hero();
        self.desktop_card(Rect::new(24.0, 176.0, 328.0, 268.0), &mut preview);
        self.game_card(Rect::new(368.0, 176.0, 328.0, 268.0), &mut preview);
        self.behaviour_card(Rect::new(24.0, 460.0, 672.0, 112.0));
        self.footer();
        let lost = unsafe { self.window.EndDraw(None, None) }.is_err();

        if self.settings != before.0 {
            self.settings.save();
            self.tell(worker::WM_RELOAD, 0);
        }
        if self.autostart != before.1 {
            autostart::set(self.autostart);
        }
        if let Some(game) = preview {
            self.tell(worker::WM_PREVIEW, game as usize);
        }
        if let Some(k @ (VK_TAB | VK_BACK)) = self.input.key {
            self.move_focus(k == VK_BACK);
        }
        let acted = self.input.pressed || self.input.released || self.input.key.is_some() || self.input.wheel != 0;
        if self.input.released {
            self.active = None;
        }
        self.input = Input { mouse: self.input.mouse, down: self.input.down, ..Default::default() };
        if self.moving || acted || lost {
            self.redraw();
        }
    }

    fn hero(&mut self) {
        // The knob.
        let (center, r) = ((94.0, 98.0), 60.0);
        let u = self.interact(1, Rect::new(center.0 - r, center.1 - r, r * 2.0, r * 2.0));
        let mut set = None;
        if u.held && self.input.down {
            let (dx, dy) = (self.input.mouse.0 - center.0, self.input.mouse.1 - center.1);
            if dx.hypot(dy) > 12.0 {
                let mut a = dy.atan2(dx).to_degrees();
                if a < 90.0 {
                    a += 360.0;
                }
                let v = ((a - DIAL.0) / (DIAL.1 - DIAL.0)).clamp(0.0, 1.0);
                // Do not jump across the gap at the bottom.
                if (v - self.level).abs() < 0.5 {
                    set = Some(v);
                }
            }
        }
        let turns = u.nudge + if u.hover { self.input.wheel } else { 0 };
        let step = self.settings.step_percent;
        if let Some(d) = self.audio.current() {
            if let Some(v) = set {
                let _ = d.set((v * 100.0).round() / 100.0);
            }
            for _ in 0..turns.abs() {
                let _ = d.step(turns > 0, step);
            }
        }
        self.poll();
        let level = self.level;
        self.moving |= ease(&mut self.dial, level, self.dt, 0.05);
        let at = DIAL.0 + (DIAL.1 - DIAL.0) * self.dial;
        let grip = self.anim(2, if u.held { 1.0 } else { u.hover as u8 as f32 * 0.5 });
        let muted = self.anim(3, self.muted as u8 as f32);
        let p = &self.pal;
        let arc = mix(p.accent, p.dim, muted);
        self.c.arc(center, 56.0, DIAL.0, DIAL.1, p.control, 7.0);
        self.c.arc(center, 56.0, DIAL.0, at, arc, 7.0);
        let (rim, top) = if p.light { (rgb(0xCFCBC6), rgb(0xFBFAF8)) } else { (rgb(0x45423F), rgb(0x2F2D2B)) };
        for i in 0..5 {
            self.c.circle((center.0, center.1 + 2.0), 44.0 + i as f32, rgba(0, 0.05));
        }
        self.c.circle(center, 43.0, mix(rim, p.dim, grip * 0.35));
        self.c.circle(center, 41.5, top);
        let (s, k) = at.to_radians().sin_cos();
        self.c.line((center.0 + k * 24.0, center.1 + s * 24.0), (center.0 + k * 33.0, center.1 + s * 33.0), mix(p.text, p.dim, muted), 4.0);
        self.focus_ring(1, Rect::new(center.0 - 60.0, center.1 - 60.0, 120.0, 120.0), 60.0);

        // What it controls.
        let x = 184.0;
        let (name, adapter) = match self.audio.current() {
            Some(d) => (d.name.clone(), d.adapter.clone()),
            None => ("No output device".into(), "Volume keys are left to Windows".into()),
        };
        self.c.text(&name, &self.fonts.title, Rect::new(x, 36.0, 370.0, 30.0), Align::Left, p.text);
        self.c.text(&adapter, &self.fonts.body, Rect::new(x, 66.0, 370.0, 20.0), Align::Left, p.dim);

        let button = Rect::new(x, 104.0, 300.0, 34.0);
        let choice = match &self.settings.device_id {
            None => "Automatic: follow Sonar".to_owned(),
            Some(id) if self.audio.current().is_some_and(|d| d.id == *id) => format!("Always {name}"),
            Some(_) => "Chosen device is offline, following Sonar".to_owned(),
        };
        self.dropdown(10, button, &choice, 12.0, PICK_DEVICE);

        // Level and mute.
        let number = format!("{}", (self.level * 100.0).round() as i32);
        self.c.text(&number, &self.fonts.number, Rect::new(580.0, 32.0, 116.0, 46.0), Align::Right, mix(self.pal.text, self.pal.dim, muted));
        let mute = Rect::new(660.0, 102.0, 36.0, 36.0);
        let u = self.interact(11, mute);
        let h = self.anim(5011, u.hover as u8 as f32);
        self.c.fill(mute, 7.0, mix(self.pal.control, self.pal.hover, h));
        self.moving |= self.speaker.advance(self.level, self.muted, self.dt);
        self.c.speaker((mute.x + 8.0, mute.y + 8.0), 20.0, &self.speaker, self.pal.text);
        self.focus_ring(11, mute, 7.0);
        if u.clicked {
            if let Some(d) = self.audio.current() {
                let _ = d.toggle_mute();
            }
            self.poll();
        }
    }

    fn desktop_card(&mut self, r: Rect, preview: &mut Option<bool>) {
        self.card(r);
        let (x, right) = (r.x + 18.0, r.x + r.w - 18.0);
        self.c.text("On the desktop", &self.fonts.heading, Rect::new(x, r.y + 14.0, 200.0, 24.0), Align::Left, self.pal.text);
        if self.toggle(20, right, r.y + 26.0, self.settings.show_overlay) {
            self.settings.show_overlay ^= true;
        }
        let on = self.settings.show_overlay;
        if let Some(p) = self.screen(30, Rect::new(x, r.y + 90.0, r.w - 36.0, 120.0), self.settings.position, false, true, on) {
            self.settings.position = p;
            *preview = Some(false);
        }
        self.c.text("Click where the overlay should appear.", &self.fonts.small, Rect::new(x, r.y + 56.0, 280.0, 18.0), Align::Left, self.pal.dim);
        self.label("Show device name", x, r.y + 239.0, 200.0);
        if self.toggle(21, right, r.y + 239.0, self.settings.show_device_name) {
            self.settings.show_device_name ^= true;
            *preview = on.then_some(false);
        }
    }

    fn game_card(&mut self, r: Rect, preview: &mut Option<bool>) {
        self.card(r);
        let x = r.x + 18.0;
        // On another screen the overlay is visible in every fullscreen game, not only borderless ones.
        let chosen = self.settings.game_monitor.as_ref().filter(|_| self.monitors.len() > 1);
        let other = chosen.and_then(|id| self.monitors.iter().find(|m| m.id == *id)).map(|m| m.name.clone());
        let elsewhere = other.is_some();
        if self.monitors.len() > 1 && self.settings.game_mode != GameMode::Off {
            let label = other.unwrap_or_else(|| if chosen.is_some() { "Not connected" } else { "Game's screen" }.into());
            self.dropdown(48, Rect::new(r.x + r.w - 160.0, r.y + 12.0, 142.0, 28.0), &label, 10.0, PICK_MONITOR);
        }
        let title = if elsewhere { "In fullscreen games" } else { "In borderless games" };
        self.c.text(title, &self.fonts.heading, Rect::new(x, r.y + 14.0, 146.0, 24.0), Align::Left, self.pal.text);
        let modes = [GameMode::Compact, GameMode::Full, GameMode::Off];
        let picked = modes.iter().position(|m| *m == self.settings.game_mode).unwrap_or(0);
        if let Some(i) = self.segments(40, Rect::new(x, r.y + 48.0, r.w - 36.0, 32.0), &["Compact", "Full size", "Off"], picked) {
            self.settings.game_mode = modes[i];
            *preview = (modes[i] != GameMode::Off).then_some(true);
        }
        let on = self.settings.game_mode != GameMode::Off;
        if let Some(p) = self.screen(50, Rect::new(x, r.y + 90.0, r.w - 36.0, 120.0), self.settings.game_position, true, elsewhere, on) {
            self.settings.game_position = p;
            *preview = Some(true);
        }
        // Windows never shows overlays over such a game, only on another screen.
        let mid = r.y + 239.0;
        self.label("Exclusive fullscreen", x, mid, 140.0);
        let note = match (on, elsewhere) {
            (true, true) => "Knob and overlay work",
            (true, false) if self.monitors.len() > 1 => "Pick another screen to see it",
            _ => "Knob works, no overlay",
        };
        self.c.text(note, &self.fonts.small, Rect::new(x + 118.0, mid - 10.0, r.w - 154.0, 20.0), Align::Right, self.pal.dim);
    }

    fn behaviour_card(&mut self, r: Rect) {
        self.card(r);
        let rows = [r.y + 24.0, r.y + 56.0, r.y + 88.0];
        let x = r.x + 18.0;
        self.label("Change per knob turn", x, rows[0], 170.0);
        if let Some(v) = self.slider(60, Rect::new(200.0, rows[0] - 10.0, 160.0, 20.0), self.settings.step_percent, 1, 10) {
            self.settings.step_percent = v;
        }
        let step = self.settings.step_percent;
        self.value(&format!("{step}%"), step == 2, rows[0]);
        self.label("Pressing the knob", x, rows[1], 170.0);
        let actions = [Press::Mute, Press::PlayPause];
        let picked = actions.iter().position(|a| *a == self.settings.press).unwrap_or(0);
        if let Some(i) = self.segments(64, Rect::new(200.0, rows[1] - 13.0, 212.0, 26.0), &["Mute", "Play / pause"], picked) {
            self.settings.press = actions[i];
        }
        self.label("Overlay stays for", x, rows[2], 170.0);
        if let Some(v) = self.slider(61, Rect::new(200.0, rows[2] - 10.0, 160.0, 20.0), self.settings.duration_ms / 250, 2, 20) {
            self.settings.duration_ms = v * 250;
        }
        let ms = self.settings.duration_ms;
        self.value(&format!("{} s", ms as f32 / 1000.0), ms == 2000, rows[2]);

        self.c.line((536.0, r.y + 18.0), (536.0, r.y + r.h - 18.0), self.pal.line, 1.0);
        self.c.text("Start with", &self.fonts.body, Rect::new(556.0, r.y + 36.0, 80.0, 20.0), Align::Left, self.pal.text);
        self.c.text("Windows", &self.fonts.body, Rect::new(556.0, r.y + 54.0, 80.0, 20.0), Align::Left, self.pal.text);
        if self.toggle(62, r.x + r.w - 18.0, r.y + 56.0, self.autostart) {
            self.autostart ^= true;
        }
    }

    fn value(&self, s: &str, native: bool, mid: f32) {
        self.c.text(s, &self.fonts.body, Rect::new(380.0, mid - 10.0, 52.0, 20.0), Align::Left, self.pal.text);
        if native {
            self.c.text("Windows default", &self.fonts.small, Rect::new(428.0, mid - 10.0, 100.0, 20.0), Align::Left, self.pal.dim);
        }
    }

    fn footer(&mut self) {
        let y = 586.0;
        let version = concat!("U92Knob ", env!("CARGO_PKG_VERSION"));
        self.c.text(version, &self.fonts.small, Rect::new(24.0, y, 200.0, 18.0), Align::Left, self.pal.dim);
        let link = Rect::new(496.0, y, 200.0, 18.0);
        let u = self.interact(70, link);
        let h = self.anim(5070, u.hover as u8 as f32);
        self.c.text("Based on SonarKnob", &self.fonts.small, link, Align::Right, mix(self.pal.dim, self.pal.accent, h));
        self.focus_ring(70, Rect::new(586.0, y, 110.0, 18.0), 3.0);
        if u.clicked {
            unsafe { ShellExecuteW(None, w!("open"), UPSTREAM, None, None, SW_SHOWNORMAL) };
        }
    }

    // ---- plumbing ----

    fn poll(&mut self) -> bool {
        let next = self.audio.current().and_then(|d| d.state().ok()).unwrap_or_default();
        let changed = next != (self.level, self.muted);
        (self.level, self.muted) = next;
        changed
    }

    fn move_focus(&mut self, back: bool) {
        let n = self.order.len() as i32;
        let at = self.focus.and_then(|f| self.order.iter().position(|o| *o == f)).map(|i| i as i32);
        let next = match (at, back) {
            (Some(i), true) => i - 1,
            (Some(i), false) => i + 1,
            (None, true) => n - 1,
            (None, false) => 0,
        };
        self.focus = Some(self.order[next.rem_euclid(n) as usize]);
        self.show_focus = true;
    }

    fn redraw(&self) {
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    /// Messages the running copy.
    fn tell(&self, msg: u32, w: usize) {
        unsafe {
            if let Ok(h) = FindWindowW(overlay::CLASS, None) {
                let _ = PostMessageW(Some(h), msg, WPARAM(w), LPARAM(0));
            }
        }
    }

    fn mouse(&mut self, lp: LPARAM) {
        let k = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.0;
        self.input.mouse = ((lp.0 as i16) as f32 / k, ((lp.0 >> 16) as i16) as f32 / k);
    }
}

/// The device list is a system menu: it handles keyboard, screen readers and long lists.
unsafe fn pick_device(hwnd: HWND) {
    let Some((devices, chosen)) = with(|a| {
        let list: Vec<(String, String)> = a.audio.list().into_iter().map(|d| (d.id, format!("{} ({})", d.name, d.adapter))).collect();
        (list, a.settings.device_id.clone())
    }) else { return };
    let Ok(menu) = CreatePopupMenu() else { return };
    let check = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, check(chosen.is_none()), 1, w!("Automatic: follow Sonar"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    for (i, (id, name)) in devices.iter().enumerate() {
        let _ = AppendMenuW(menu, check(chosen.as_ref() == Some(id)), i + 2, &HSTRING::from(name.replace('&', "&&")));
    }
    let k = GetDpiForWindow(hwnd) as f32 / 96.0;
    let mut p = POINT { x: (184.0 * k) as i32, y: (142.0 * k) as i32 };
    let _ = ClientToScreen(hwnd, &mut p);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, None, hwnd, None).0 as usize;
    let _ = DestroyMenu(menu);
    if picked > 0 {
        with(|a| {
            a.settings.device_id = devices.get(picked.wrapping_sub(2)).map(|d| d.0.clone());
            a.settings.save();
            a.audio.set_manual(a.settings.device_id.clone());
            a.tell(worker::WM_RELOAD, 0);
            a.redraw();
        });
    }
}

/// Chooses the screen for the in-game overlay, then shows the overlay there.
unsafe fn pick_monitor(hwnd: HWND) {
    let Some((list, chosen)) = with(|a| (a.monitors.clone(), a.settings.game_monitor.clone())) else { return };
    let Ok(menu) = CreatePopupMenu() else { return };
    let check = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("Show the in-game overlay on"));
    let _ = AppendMenuW(menu, check(chosen.is_none()), 1, w!("The screen the game is on"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    for (i, m) in list.iter().enumerate() {
        let label = format!("{}{}", m.name.replace('&', "&&"), if m.primary { " (main display)" } else { "" });
        let _ = AppendMenuW(menu, check(chosen.as_ref() == Some(&m.id)), i + 2, &HSTRING::from(label));
    }
    let k = GetDpiForWindow(hwnd) as f32 / 96.0;
    let mut p = POINT { x: (536.0 * k) as i32, y: (220.0 * k) as i32 };
    let _ = ClientToScreen(hwnd, &mut p);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, None, hwnd, None).0 as usize;
    let _ = DestroyMenu(menu);
    if picked > 0 {
        with(|a| {
            a.settings.game_monitor = list.get(picked.wrapping_sub(2)).map(|m| m.id.clone());
            a.settings.save();
            a.tell(worker::WM_RELOAD, 0);
            a.tell(worker::WM_PREVIEW, 1);
            a.redraw();
        });
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                // Validate first: a frame that is still animating invalidates again.
                let _ = ValidateRect(Some(hwnd), None);
                with(|a| a.frame());
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_TIMER => { with(|a| if a.poll() { a.redraw() }); }
            WM_MOUSEMOVE => {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 });
                with(|a| { a.mouse(lp); a.redraw() });
            }
            windows::Win32::UI::Controls::WM_MOUSELEAVE => { with(|a| { a.input.mouse = (-1.0, -1.0); a.redraw() }); }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                with(|a| { a.mouse(lp); a.input.pressed = true; a.input.down = true; a.redraw() });
            }
            WM_LBUTTONUP => {
                with(|a| { a.mouse(lp); a.input.released = true; a.input.down = false; a.redraw() });
                let _ = ReleaseCapture();
            }
            WM_MOUSEWHEEL => { with(|a| { a.input.wheel += ((wp.0 >> 16) as i16).signum() as i32; a.redraw() }); }
            WM_KEYDOWN => {
                let key = VIRTUAL_KEY(wp.0 as u16);
                if key == VK_ESCAPE {
                    let _ = DestroyWindow(hwnd);
                } else {
                    let back = key == VK_TAB && GetKeyState(VK_SHIFT.0 as i32) < 0;
                    with(|a| { a.input.key = Some(if back { VK_BACK } else { key }); a.redraw() });
                }
            }
            WM_APP if wp.0 == PICK_MONITOR => pick_monitor(hwnd),
            WM_APP => pick_device(hwnd),
            WM_DISPLAYCHANGE => { with(|a| { a.monitors = monitors::list(); a.redraw() }); }
            worker::WM_DEVICES => { with(|a| { a.audio.refresh(); a.redraw() }); }
            WM_SETTINGCHANGE => { with(|a| { a.theme(); a.redraw() }); }
            WM_DPICHANGED => {
                let dpi = wp.0 as u16 as u32;
                place(hwnd, dpi);
                with(|a| a.window.SetDpi(dpi as f32, dpi as f32));
            }
            WM_SIZE => { with(|a| { let _ = a.window.Resize(&client(hwnd)); a.redraw() }); }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}
