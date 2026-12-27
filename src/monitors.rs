//! The connected screens, with ids that survive restarts.

use windows::{
    core::*,
    Win32::{Devices::Display::*, Foundation::*, Graphics::Gdi::*, UI::HiDpi::*},
};

/// `MONITORINFOF_PRIMARY`, which the `windows` crate leaves out of `Gdi`.
const PRIMARY: u32 = 1;

#[derive(Clone, Debug)]
pub struct Monitor {
    /// Hardware path of the screen. `\\.\DISPLAY1` style names change between restarts.
    pub id: String,
    pub name: String,
    pub bounds: RECT,
    /// `bounds` without the taskbar.
    pub work: RECT,
    pub dpi: u32,
    pub primary: bool,
}

/// All screens, left to right. Takes about 0.2 ms, so there is no cache to keep up to date.
pub fn list() -> Vec<Monitor> {
    unsafe extern "system" fn add(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        (*(out.0 as *mut Vec<HMONITOR>)).push(h);
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut handles as *mut _ as isize)); }
    let names = names();
    let mut all: Vec<Monitor> = handles
        .into_iter()
        .filter_map(|h| unsafe {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(h, &mut mi as *mut _ as _).as_bool() {
                return None;
            }
            let (mut dpi, mut y) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            let source = text(&mi.szDevice);
            let (id, name) = names.iter().find(|n| n.0 == source).map(|n| (n.1.clone(), n.2.clone())).unwrap_or_default();
            Some(Monitor {
                id: if id.is_empty() { source } else { id },
                name: if name.is_empty() { "Display".into() } else { name },
                bounds: mi.monitorInfo.rcMonitor,
                work: mi.monitorInfo.rcWork,
                dpi,
                primary: mi.monitorInfo.dwFlags & PRIMARY != 0,
            })
        })
        .collect();
    all.sort_by_key(|m| (m.bounds.left, m.bounds.top));
    number_twins(&mut all);
    all
}

pub fn find(id: &str) -> Option<Monitor> {
    list().into_iter().find(|m| m.id == id)
}

/// Two screens of the same model become "Name 1" and "Name 2".
fn number_twins(all: &mut [Monitor]) {
    let names: Vec<String> = all.iter().map(|m| m.name.clone()).collect();
    for (i, m) in all.iter_mut().enumerate() {
        if names.iter().filter(|n| **n == names[i]).count() > 1 {
            m.name = format!("{} {}", names[i], names[..=i].iter().filter(|n| **n == names[i]).count());
        }
    }
}

/// (GDI name, hardware path, model name) of each active screen.
fn names() -> Vec<(String, String, String)> {
    unsafe {
        let (mut paths, mut modes): (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>) = Default::default();
        // The layout can change between the two calls, so try again.
        for _ in 0..3 {
            let (mut p, mut m) = (0, 0);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut p, &mut m) != ERROR_SUCCESS {
                return Vec::new();
            }
            paths.resize(p as usize, Default::default());
            modes.resize(m as usize, Default::default());
            let r = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut p, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None);
            paths.truncate(if r == ERROR_SUCCESS { p as usize } else { 0 });
            if r != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
        paths
            .iter()
            .filter_map(|p| {
                let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of_val(&source) as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
                let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of_val(&target) as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
                if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || DisplayConfigGetDeviceInfo(&mut target.header) != 0 {
                    return None;
                }
                let mut name = text(&target.monitorFriendlyDeviceName);
                // Laptop panels have no model name.
                if name.is_empty() && target.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL {
                    name = "Built-in display".into();
                }
                Some((text(&source.viewGdiDeviceName), text(&target.monitorDevicePath), name))
            })
            .collect()
    }
}

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_only_screens_of_the_same_model() {
        let m = |name: &str| Monitor { id: String::new(), name: name.into(), bounds: RECT::default(), work: RECT::default(), dpi: 96, primary: false };
        let mut all = [m("A"), m("B"), m("A")];
        number_twins(&mut all);
        assert_eq!(all.map(|m| m.name), ["A 1", "B", "A 2"]);
    }

    #[test]
    fn finds_every_listed_screen_again() {
        let t = std::time::Instant::now();
        let all = list();
        println!("{:?} {all:#?}", t.elapsed());
        for m in &all {
            assert_eq!(find(&m.id).unwrap().bounds, m.bounds);
        }
    }
}
