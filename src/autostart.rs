//! "Start with Windows", through the per-user Run key.

use windows::{core::*, Win32::{Foundation::ERROR_SUCCESS, System::Registry::*}};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("U92Knob");
const OLD_NAME: PCWSTR = w!("SonarKnob");

fn read(name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)) };
    (ok == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

pub fn enabled() -> bool {
    read(NAME).is_some()
}

pub fn set(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
    }
}

/// Takes over SonarKnob's entry if the program it starts no longer exists.
pub fn migrate() {
    let Some(old) = read(OLD_NAME) else { return };
    if !std::path::Path::new(old.trim_matches('"')).exists() {
        set(true);
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, OLD_NAME);
        }
    }
}
