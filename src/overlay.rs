//! The volume overlay.
//!
//! On the desktop it copies the Windows 11 flyout: same place, size, timing and curves.
//! Over a fullscreen app it is a slim pill close to the screen edge.
//!
//! Over a game the window MUST be layered and click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`).
//! Any other topmost window makes DXGI end exclusive fullscreen and drops the player on the
//! desktop, even with `WS_EX_NOACTIVATE`. In exclusive fullscreen Windows does not display a
//! click-through window, but the game stays untouched; in borderless mode it is visible.
//! On another screen it is visible either way, and it stays click-through there too.

use crate::{
    fullscreen::Fullscreen,
    gfx::*,
    monitors,
    settings::{GameMode, Position, Settings},
};
use std::{ptr::null_mut, time::{Duration, Instant}};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::IDWriteTextFormat,
            Dwm::DwmFlush,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        System::LibraryLoader::*,
        UI::{
            HiDpi::GetDpiForSystem,
            WindowsAndMessaging::*,
        },
    },
};

/// Measured from the Windows 11 flyout.
const ENTER: f32 = 0.333;
const LEAVE: f32 = 0.167;
/// Room for the shadow around the panel.
const SHADOW: f32 = 18.0;

pub const CLASS: PCWSTR = w!("U92KnobOverlay");

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Hidden,
    Enter { since: Instant, from: f32 },
    Shown,
    Leave { since: Instant },
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Desktop { name: bool },
    Compact,
}

impl Style {
    fn size(self) -> (f32, f32) {
        match self {
            Style::Desktop { name: false } => (192.0, 48.0),
            Style::Desktop { name: true } => (228.0, 60.0),
            Style::Compact => (136.0, 28.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    style: Style,
    position: Position,
    /// Area the panel lives in, in pixels: the work area, or the whole screen the game covers.
    area: (i32, i32, i32, i32),
    dpi: u32,
    /// While a fullscreen app is in front: the window must let every click through.
    in_game: bool,
}

struct Palette {
    panel: Color,
    border: Color,
    text: Color,
    dim: Color,
    track: Color,
    fill: Color,
}

impl Palette {
    fn new() -> Self {
        let light = light_system();
        let (panel, text) = if light { (rgb(0xF3F3F3), rgb(0x1B1B1B)) } else { (rgb(0x2C2C2C), rgb(0xFFFFFF)) };
        // Grey accents vanish against the track, so fall back to the text colour.
        let fill = accent(light).filter(|a| (luma(*a) - luma(panel)).abs() > 0.25).unwrap_or(mix(text, panel, 0.1));
        Self {
            panel,
            border: if light { rgba(0x000000, 0.09) } else { rgba(0xFFFFFF, 0.09) },
            text,
            dim: mix(text, panel, 0.35),
            track: mix(text, panel, 0.76),
            fill,
        }
    }
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    size: SIZE,
}

impl Surface {
    fn new(w: i32, h: i32) -> Result<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, old, size: SIZE { cx: w, cy: h } })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Paces the animation to the display.
struct Clock(Option<unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32>);

impl Clock {
    fn new() -> Self {
        // Windows 11 only, hence looked up at run time.
        unsafe {
            let f = LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|m| GetProcAddress(m, s!("DCompositionWaitForCompositorClock")));
            Self(f.map(|f| std::mem::transmute(f)))
        }
    }

    /// Waits for the next refresh.
    fn wait(&self) {
        let start = Instant::now();
        unsafe {
            match self.0 {
                Some(f) => { f(0, std::ptr::null(), 50); }
                // Works everywhere, but waits two refreshes after an update.
                None => { let _ = DwmFlush(); }
            }
        }
        // Both can return at once while composition is suspended.
        if start.elapsed() < Duration::from_micros(300) {
            std::thread::sleep(Duration::from_millis(6));
        }
    }
}

/// What the mouse is over.
#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    Speaker,
    /// Slider position, 0 to 1.
    Slider(f32),
}

pub struct Overlay {
    pub hwnd: HWND,
    rt: ID2D1DCRenderTarget,
    canvas: Canvas,
    clock: Clock,
    fonts: [IDWriteTextFormat; 3],
    palette: Palette,
    surface: Option<Surface>,
    place: Option<Place>,
    origin: POINT,
    /// Panel rectangle at rest, in units, relative to the window.
    panel: Rect,
    phase: Phase,
    /// When to leave, once the entrance has finished.
    hold: Instant,
    /// 0 = fully out, 1 = at rest.
    shown: f32,
    level: f32,
    target: f32,
    muted: bool,
    speaker: SpeakerState,
    name: String,
    last_frame: Instant,
    pub hover: bool,
    pub dragging: bool,
}

impl Overlay {
    pub fn new(wndproc: WNDPROC) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW { lpfnWndProc: wndproc, hInstance: module.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
                CLASS,
                w!("U92Knob volume"),
                WS_POPUP,
                0, 0, 1, 1,
                None, None, Some(module.into()), None,
            )?;
            let gfx = Gfx::new()?;
            let rt = gfx.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                ..Default::default()
            })?;
            let fonts = [gfx.font(14.0, 500)?, gfx.font(11.0, 400)?, gfx.font(11.5, 600)?];
            let canvas = Canvas::new(gfx, rt.cast()?)?;
            Ok(Self {
                hwnd, rt, canvas, fonts,
                clock: Clock::new(),
                palette: Palette::new(),
                surface: None,
                place: None,
                origin: POINT::default(),
                panel: Rect::default(),
                phase: Phase::Hidden,
                hold: Instant::now(),
                shown: 0.0,
                level: 0.0,
                target: 0.0,
                muted: false,
                speaker: SpeakerState::default(),
                name: String::new(),
                last_frame: Instant::now(),
                hover: false,
                dragging: false,
            })
        }
    }

    /// Shows the overlay, or refreshes it if it is already up. Hides it if the settings say so.
    pub fn show(&mut self, s: &Settings, game: Option<&Fullscreen>, name: &str, level: f32, muted: bool) {
        let place = match game {
            Some(_) if s.game_mode == GameMode::Off => None,
            Some(g) => {
                // A screen that is off or unplugged falls back to the game's.
                let other = s.game_monitor.as_deref().and_then(monitors::find).filter(|m| m.bounds != g.monitor);
                let (area, dpi) = other.map_or((g.monitor, g.dpi), |m| (m.work, m.dpi));
                Some(Place {
                    style: if s.game_mode == GameMode::Compact { Style::Compact } else { Style::Desktop { name: s.show_device_name } },
                    position: s.game_position,
                    area: tuple(area),
                    dpi,
                    in_game: true,
                })
            }
            None if !s.show_overlay => None,
            None => {
                // Like Windows, always the primary screen.
                let mut work = RECT::default();
                unsafe { let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), Default::default()); }
                Some(Place { style: Style::Desktop { name: s.show_device_name }, position: s.position, area: tuple(work), dpi: unsafe { GetDpiForSystem() }, in_game: false })
            }
        };
        let Some(place) = place else {
            self.hide_now();
            return;
        };

        let now = Instant::now();
        let fresh = self.phase == Phase::Hidden;
        if (self.place != Some(place) || self.surface.is_none()) && self.lay_out(place).is_err() {
            return;
        }
        if fresh {
            self.palette = Palette::new();
            self.shown = 0.0;
            self.level = level;
            self.speaker.advance(level, muted, 10.0);
            self.last_frame = now;
        }
        self.target = level;
        self.muted = muted;
        if self.name != name {
            self.name = name.to_owned();
        }
        self.hold = now + Duration::from_millis(s.duration_ms as u64);
        self.phase = match self.phase {
            Phase::Hidden | Phase::Leave { .. } => Phase::Enter { since: now, from: self.shown },
            Phase::Enter { since, from } => Phase::Enter { since, from },
            Phase::Shown => Phase::Shown,
        };
        self.draw();
        // Fullscreen games raise themselves above other topmost windows, so go to the front again
        // each time. SWP_NOACTIVATE leaves focus with the game.
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        }
    }

    fn lay_out(&mut self, p: Place) -> Result<()> {
        let k = p.dpi as f32 / 96.0;
        let (w, h) = p.style.size();
        // Distance from the panel to the screen edge or taskbar.
        let gap = if p.style == Style::Compact { 8.0 } else { 12.0 };
        let (al, at, ar, ab) = p.area;
        // In a corner the shadow is cut at the screen edge, or it would fall on the next screen.
        let column = p.position.column();
        let side = if column == 1 { SHADOW } else { gap };
        let (ww, wh) = (((w + SHADOW + side) * k).ceil() as i32, ((h + SHADOW + gap) * k).ceil() as i32);
        let x = match column {
            0 => al,
            1 => al + (ar - al - ww) / 2,
            _ => ar - ww,
        };
        // The window ends exactly at the taskbar or screen edge, so the panel slides out from behind it.
        let (y, py) = if p.position.is_top() { (at, gap) } else { (ab - wh, SHADOW) };
        self.origin = POINT { x, y };
        self.panel = Rect::new(if column == 0 { gap } else { SHADOW }, py, w, h);
        self.surface = Some(Surface::new(ww, wh)?);
        self.place = Some(p);
        // Set before the window is ever shown over a game; see the module docs.
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT.0 as i32;
            let next = if p.in_game { ex | through } else { ex & !through };
            if next != ex {
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, next);
            }
        }
        Ok(())
    }

    pub fn hide_now(&mut self) {
        if self.phase != Phase::Hidden {
            self.phase = Phase::Hidden;
            self.shown = 0.0;
            unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
        }
        self.hover = false;
        self.dragging = false;
        self.surface = None;
    }

    /// Milliseconds the thread may sleep, 0 to draw now, or `None` when nothing is on screen.
    pub fn idle_for(&self) -> Option<u32> {
        match self.phase {
            Phase::Hidden => None,
            Phase::Shown if self.settled() => {
                if self.hover || self.dragging {
                    return Some(250);
                }
                Some(self.hold.saturating_duration_since(Instant::now()).as_millis() as u32)
            }
            _ => Some(0),
        }
    }

    fn settled(&self) -> bool {
        let mut s = self.speaker;
        self.level == self.target && !s.advance(self.target, self.muted, 0.0)
    }

    /// Advances the animation by one frame and waits for the compositor.
    pub fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        match self.phase {
            Phase::Hidden => return,
            Phase::Enter { since, from } => {
                let t = (now - since).as_secs_f32() / ENTER;
                self.shown = from + (1.0 - from) * decelerate(t);
                if t >= 1.0 {
                    self.shown = 1.0;
                    self.phase = Phase::Shown;
                }
            }
            Phase::Shown => {
                if self.hover || self.dragging {
                    self.hold = self.hold.max(now + Duration::from_millis(600));
                } else if now >= self.hold {
                    self.phase = Phase::Leave { since: now };
                }
            }
            Phase::Leave { since } => {
                let t = (now - since).as_secs_f32() / LEAVE;
                self.shown = 1.0 - accelerate(t);
                if t >= 1.0 {
                    return self.hide_now();
                }
            }
        }
        ease(&mut self.level, self.target, dt, 0.035);
        self.speaker.advance(self.target, self.muted, dt);
        self.draw();
        self.clock.wait();
    }

    /// Slider rectangle at rest.
    fn slider(&self) -> Rect {
        let p = self.panel;
        match self.place.map(|p| p.style) {
            Some(Style::Compact) => Rect::new(p.x + 30.0, p.y + p.h / 2.0 - 1.5, p.w - 66.0, 3.0),
            Some(Style::Desktop { name: true }) => Rect::new(p.x + 46.0, p.y + 37.0, p.w - 96.0, 4.0),
            _ => Rect::new(p.x + 42.0, p.y + p.h / 2.0 - 2.0, p.w - 82.0, 4.0),
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let place = self.place?;
        let k = place.dpi as f32 / 96.0;
        let p = (x as f32 / k, y as f32 / k);
        let s = self.slider();
        if self.dragging || Rect::new(s.x - 6.0, s.y - 10.0, s.w + 12.0, 24.0).contains(p) {
            return Some(Hit::Slider(((p.0 - s.x) / s.w).clamp(0.0, 1.0)));
        }
        (self.panel.contains(p) && p.0 < s.x).then_some(Hit::Speaker)
    }

    fn draw(&mut self) {
        let (Some(surface), Some(place)) = (&self.surface, self.place) else { return };
        let (w, h) = (surface.size.cx, surface.size.cy);
        let k = place.dpi as f32;
        let c = &self.canvas;
        let pal = &self.palette;
        let compact = place.style == Style::Compact;

        // The desktop panel travels its full height; the game pill moves a little and fades.
        let away = 1.0 - self.shown;
        let travel = if compact { 14.0 } else { h as f32 * 96.0 / k };
        let dy = away * travel * if place.position.is_top() { -1.0 } else { 1.0 };
        let alpha = if compact { (self.shown * 1.4).min(1.0) } else { (self.shown * 5.0).min(1.0) };

        let p = self.panel.offset(0.0, dy);
        let s = self.slider().offset(0.0, dy);
        let result = unsafe {
            if self.rt.BindDC(surface.dc, &RECT { left: 0, top: 0, right: w, bottom: h }).is_err() {
                return;
            }
            self.rt.SetDpi(k, k);
            self.rt.BeginDraw();
            self.rt.Clear(None);
            let radius = if compact { p.h / 2.0 } else { 8.0 };
            // Soft shadow from stacked translucent outlines.
            let (rings, strength) = if compact { (6, 0.022) } else { (14, 0.014) };
            for i in (1..=rings).rev() {
                let d = i as f32;
                c.fill(p.inflate(d).offset(0.0, if compact { 1.0 } else { 3.0 }), radius + d, rgba(0, strength));
            }
            c.fill(p, radius, Color { a: if compact { 0.93 } else { 0.98 }, ..pal.panel });
            c.border(p, radius, pal.border, 96.0 / k * (k / 96.0).floor().max(1.0));

            let mid = p.y + p.h / 2.0;
            let icon = if compact { 15.0 } else { 18.0 };
            let ix = p.x + if compact { 9.0 } else { 14.0 };
            c.speaker((ix, mid - icon / 2.0), icon, &self.speaker, pal.text);

            c.fill(s, s.h / 2.0, pal.track);
            let filled = Rect { w: s.w * self.level, ..s };
            if filled.w > 0.5 {
                c.fill(filled, s.h / 2.0, if self.muted { mix(pal.track, pal.fill, 0.35) } else { pal.fill });
            }
            let number = format!("{}", (self.target * 100.0).round() as i32);
            let (font, nx, nw) = if compact { (&self.fonts[2], p.x + p.w - 36.0, 26.0) } else { (&self.fonts[0], s.x + s.w + 4.0, p.x + p.w - 13.0 - s.x - s.w - 4.0) };
            let numbers = if matches!(place.style, Style::Desktop { name: true }) { Rect::new(nx, s.y - 9.0, nw, 20.0) } else { Rect::new(nx, mid - 11.0, nw, 21.0) };
            c.text(&number, font, numbers, Align::Right, if self.muted { pal.dim } else { pal.text });
            if place.style == (Style::Desktop { name: true }) {
                c.text(&self.name, &self.fonts[1], Rect::new(s.x, p.y + 10.0, p.x + p.w - 14.0 - s.x, 16.0), Align::Left, pal.dim);
            }
            self.rt.EndDraw(None, None)
        };
        if result.is_err() {
            return;
        }
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd, None, Some(&self.origin), Some(&surface.size), Some(surface.dc), Some(&POINT::default()), COLORREF(0),
                Some(&BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: (alpha * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() }),
                ULW_ALPHA,
            );
        }
    }
}

fn tuple(r: RECT) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.right, r.bottom)
}

/// cubic-bezier(0, 0, 0, 1), Windows' curve for things that appear.
fn decelerate(t: f32) -> f32 {
    let s = t.clamp(0.0, 1.0).cbrt();
    s * s * (3.0 - 2.0 * s)
}

/// cubic-bezier(1, 0, 1, 1), Windows' curve for things that leave.
fn accelerate(t: f32) -> f32 {
    let s = 1.0 - (1.0 - t.clamp(0.0, 1.0)).cbrt();
    s * s * (3.0 - 2.0 * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_and_end_in_place() {
        for f in [decelerate, accelerate] {
            assert_eq!((f(0.0), f(1.0), f(2.0)), (0.0, 1.0, 1.0));
        }
        assert!(decelerate(0.1) > 0.4 && accelerate(0.5) < 0.2);
    }
}
