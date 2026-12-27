//! Small Direct2D toolkit shared by the overlay and the settings window.
//! Rendering is done in software: the surfaces are tiny, and loading a GPU driver costs far more memory.

use windows::{
    core::*,
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
        },
        System::Registry::*,
    },
};
use windows_numerics::{Matrix3x2, Vector2};

pub type Color = D2D1_COLOR_F;

pub const fn rgb(hex: u32) -> Color {
    rgba(hex, 1.0)
}

pub const fn rgba(hex: u32, a: f32) -> Color {
    Color { r: (hex >> 16 & 255) as f32 / 255.0, g: (hex >> 8 & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let f = |x: f32, y: f32| x + (y - x) * t;
    Color { r: f(a.r, b.r), g: f(a.g, b.g), b: f(a.b, b.b), a: f(a.a, b.a) }
}

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn inflate(&self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..*self }
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Device-independent resources.
pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    family: HSTRING,
    round: ID2D1StrokeStyle,
    speaker: ID2D1PathGeometry,
    waves: [ID2D1PathGeometry; 3],
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Windows 11's UI font, or Windows 10's.
            let mut fonts = None;
            dwrite.GetSystemFontCollection(&mut fonts, false)?;
            let (mut i, mut found) = (0, BOOL(0));
            if let Some(f) = &fonts {
                let _ = f.FindFamilyName(w!("Segoe UI Variable Text"), &mut i, &mut found);
            }
            let family = if found.as_bool() { "Segoe UI Variable Text" } else { "Segoe UI" }.into();
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            // Speaker body on a 20 x 20 grid.
            let speaker = path(&d2d, &[(2.2, 7.6), (5.2, 7.6), (9.3, 4.0), (9.3, 16.0), (5.2, 12.4), (2.2, 12.4)], true)?;
            let waves = [arc(&d2d, (8.6, 10.0), 3.6, -38.0, 38.0)?, arc(&d2d, (8.6, 10.0), 6.4, -42.0, 42.0)?, arc(&d2d, (8.6, 10.0), 9.2, -44.0, 44.0)?];
            Ok(Self { d2d, dwrite, family, round, speaker, waves })
        }
    }

    pub fn font(&self, size: f32, weight: i32) -> Result<IDWriteTextFormat> {
        unsafe {
            let f = self.dwrite.CreateTextFormat(&self.family, None, DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &ellipsis)?;
            Ok(f)
        }
    }
}

fn path(d2d: &ID2D1Factory, pts: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry> {
    unsafe {
        let g = d2d.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(v2(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_FILLED);
        for p in &pts[1..] {
            s.AddLine(v2(p.0, p.1));
        }
        s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        s.Close()?;
        Ok(g)
    }
}

/// Clockwise arc, degrees, 0 = right.
pub fn arc(d2d: &ID2D1Factory, c: (f32, f32), r: f32, from: f32, to: f32) -> Result<ID2D1PathGeometry> {
    let at = |deg: f32| v2(c.0 + r * deg.to_radians().cos(), c.1 + r * deg.to_radians().sin());
    unsafe {
        let g = d2d.CreatePathGeometry()?;
        let s = g.Open()?;
        s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
        s.AddArc(&D2D1_ARC_SEGMENT {
            point: at(to),
            size: D2D_SIZE_F { width: r, height: r },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if to - from > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        });
        s.EndFigure(D2D1_FIGURE_END_OPEN);
        s.Close()?;
        Ok(g)
    }
}

/// Animated state of the speaker icon.
#[derive(Clone, Copy, Default)]
pub struct SpeakerState {
    waves: [f32; 3],
    mute: f32,
}

impl SpeakerState {
    /// Moves towards the look for `level`; returns true while still moving.
    pub fn advance(&mut self, level: f32, muted: bool, dt: f32) -> bool {
        let on = |t: f32| if level > t && !muted { 1.0 } else { 0.0 };
        let mut moving = ease(&mut self.mute, muted as u8 as f32, dt, 0.045);
        for (w, t) in self.waves.iter_mut().zip([0.004, 0.333, 0.666]) {
            moving |= ease(w, on(t), dt, 0.045);
        }
        moving
    }
}

/// Exponential approach to `target`; `tau` is the time constant in seconds.
pub fn ease(v: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    *v += (target - *v) * (1.0 - (-dt / tau).exp());
    if (target - *v).abs() < 0.002 {
        *v = target;
    }
    *v != target
}

/// A render target plus the brush everything is drawn with.
pub struct Canvas {
    pub gfx: Gfx,
    pub rt: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl Canvas {
    pub fn new(gfx: Gfx, rt: ID2D1RenderTarget) -> Result<Self> {
        let brush = unsafe { rt.CreateSolidColorBrush(&rgb(0), None)? };
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        Ok(Self { gfx, rt, brush })
    }

    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
        unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, self.ink(c)) }
    }

    /// One-pixel-style border drawn inside `r`.
    pub fn border(&self, r: Rect, radius: f32, c: Color, width: f32) {
        let r = r.inflate(-width / 2.0);
        unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, self.ink(c), width, None) }
    }

    pub fn circle(&self, c: (f32, f32), r: f32, color: Color) {
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: v2(c.0, c.1), radiusX: r, radiusY: r }, self.ink(color)) }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), c: Color, width: f32) {
        unsafe { self.rt.DrawLine(v2(a.0, a.1), v2(b.0, b.1), self.ink(c), width, &self.gfx.round) }
    }

    pub fn arc(&self, center: (f32, f32), r: f32, from: f32, to: f32, c: Color, width: f32) {
        if to - from > 0.05 {
            if let Ok(g) = arc(&self.gfx.d2d, center, r, from, to) {
                unsafe { self.rt.DrawGeometry(&g, self.ink(c), width, &self.gfx.round) }
            }
        }
    }

    pub fn text(&self, s: &str, font: &IDWriteTextFormat, r: Rect, align: Align, c: Color) {
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let _ = font.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            self.rt.DrawText(&s, font, &r.d2d(), self.ink(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Runs `draw` with everything it draws made see-through.
    pub fn faded(&self, opacity: f32, draw: impl FnOnce()) {
        const ALL: Rect = Rect { x: -1e6, y: -1e6, w: 2e6, h: 2e6 };
        self.clipped(ALL, opacity, draw);
    }

    /// Like `faded`, and cuts off what falls outside `r`.
    pub fn clipped(&self, r: Rect, opacity: f32, draw: impl FnOnce()) {
        let layer = D2D1_LAYER_PARAMETERS { contentBounds: r.d2d(), maskTransform: Matrix3x2::identity(), opacity, ..Default::default() };
        unsafe {
            self.rt.PushLayer(&layer, None);
            draw();
            self.rt.PopLayer();
        }
    }

    /// Speaker icon, `size` units square with its top-left corner at `at`.
    pub fn speaker(&self, at: (f32, f32), size: f32, st: &SpeakerState, c: Color) {
        let k = size / 20.0;
        let alpha = |a: f32| Color { a: c.a * a, ..c };
        unsafe {
            let mut base = Matrix3x2::default();
            self.rt.GetTransform(&mut base);
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.0, M32: at.1 } * base;
            self.rt.SetTransform(&m);
            self.rt.DrawGeometry(&self.gfx.speaker, self.ink(c), 1.35, &self.gfx.round);
            for (g, &on) in self.gfx.waves.iter().zip(&st.waves) {
                if on > 0.01 {
                    self.rt.DrawGeometry(g, self.ink(alpha(on)), 1.35, &self.gfx.round);
                }
            }
            if st.mute > 0.01 {
                let (cx, cy, d) = (14.9, 10.0, 2.5 * (0.6 + 0.4 * st.mute));
                self.line((cx - d, cy - d), (cx + d, cy + d), alpha(st.mute), 1.35);
                self.line((cx - d, cy + d), (cx + d, cy - d), alpha(st.mute), 1.35);
            }
            self.rt.SetTransform(&base);
        }
    }
}

fn reg_dword(name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.ok().ok()?;
    Some(v)
}

/// True if apps should use the light theme.
pub fn light_apps() -> bool {
    reg_dword(w!("AppsUseLightTheme")) == Some(1)
}

/// True if the taskbar and flyouts use the light theme.
pub fn light_system() -> bool {
    reg_dword(w!("SystemUsesLightTheme")) == Some(1)
}

/// The shade of the user's accent colour that Windows uses for sliders.
pub fn accent(light: bool) -> Option<Color> {
    let (mut p, mut n) = ([0u8; 32], 32u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("AccentPalette"), RRF_RT_REG_BINARY, None, Some(p.as_mut_ptr() as _), Some(&mut n)) }.ok().ok()?;
    let i = if light { 4 } else { 1 } * 4;
    Some(rgb((p[i] as u32) << 16 | (p[i + 1] as u32) << 8 | p[i + 2] as u32))
}

pub fn luma(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}
