//! Finds the output device to control and changes its volume the way Windows does.

use crate::sonar;
use std::{ptr::null, time::SystemTime};
use windows::{
    core::*,
    Win32::{
        Devices::FunctionDiscovery::*,
        Foundation::*,
        Media::Audio::{Endpoints::*, *},
        System::{Com::*, Threading::*},
        UI::WindowsAndMessaging::PostMessageW,
    },
};

const SONAR_PREFIX: &str = "SteelSeries Sonar";
const SONAR_PROCESSES: [&str; 3] = ["steelseriessonar.exe", "steelseriesengine.exe", "steelseriesgg.exe"];

pub struct Endpoint {
    pub id: String,
    /// Short name, such as "Speakers".
    pub name: String,
    /// Adapter name, such as "Realtek(R) Audio".
    pub adapter: String,
    pub virtual_sonar: bool,
    volume: IAudioEndpointVolume,
}

impl Endpoint {
    fn open(dev: &IMMDevice) -> Result<Self> {
        unsafe {
            if dev.GetState()? != DEVICE_STATE_ACTIVE {
                return Err(E_FAIL.into());
            }
            let props = dev.OpenPropertyStore(STGM_READ)?;
            let text = |key| props.GetValue(key).map(|v| v.to_string()).unwrap_or_default();
            let full = text(&PKEY_Device_FriendlyName);
            let name = text(&PKEY_Device_DeviceDesc);
            Ok(Self {
                id: device_id(dev)?,
                adapter: text(&PKEY_DeviceInterface_FriendlyName),
                virtual_sonar: full.starts_with(SONAR_PREFIX),
                name: if name.is_empty() { full } else { name },
                volume: dev.Activate(CLSCTX_ALL, None)?,
            })
        }
    }

    pub fn state(&self) -> Result<(f32, bool)> {
        unsafe { Ok((self.volume.GetMasterVolumeLevelScalar()?, self.volume.GetMute()?.as_bool())) }
    }

    /// One knob detent. Windows moves on a fixed grid instead of adding a percentage: from 31%
    /// it goes up to 34 and down to 30. Turning up unmutes, turning down leaves mute alone.
    pub fn step(&self, up: bool, percent: u32) -> Result<()> {
        unsafe {
            if percent == 2 {
                if up { self.volume.VolumeStepUp(null())? } else { self.volume.VolumeStepDown(null())? }
            } else {
                let now = self.volume.GetMasterVolumeLevelScalar()?;
                self.volume.SetMasterVolumeLevelScalar(grid_step(now, up, percent), null())?;
            }
            if up && self.volume.GetMute()?.as_bool() {
                self.volume.SetMute(false, null())?;
            }
        }
        Ok(())
    }

    pub fn set(&self, level: f32) -> Result<()> {
        unsafe {
            self.volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), null())?;
            if level > 0.0 && self.volume.GetMute()?.as_bool() {
                self.volume.SetMute(false, null())?;
            }
        }
        Ok(())
    }

    pub fn toggle_mute(&self) -> Result<()> {
        unsafe { self.volume.SetMute(!self.volume.GetMute()?.as_bool(), null()) }
    }
}

/// Windows' stepping rule for any step size: round to the nearest step, then move one.
fn grid_step(level: f32, up: bool, percent: u32) -> f32 {
    let n = percent as f32;
    let index = (level * 100.0 / n).round() + if up { 1.0 } else { -1.0 };
    (index * n / 100.0).clamp(0.0, 1.0)
}

unsafe fn device_id(dev: &IMMDevice) -> Result<String> {
    let p = dev.GetId()?;
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    Ok(s)
}

pub struct Audio {
    devices: IMMDeviceEnumerator,
    current: Option<Endpoint>,
    manual: Option<String>,
    stamp: [Option<SystemTime>; 2],
    _notify: Option<IMMNotificationClient>,
}

impl Audio {
    pub fn new(manual: Option<String>) -> Result<Self> {
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let mut a = Self { devices, current: None, manual, stamp: Default::default(), _notify: None };
        a.refresh();
        Ok(a)
    }

    /// Posts `msg` to `hwnd` whenever output devices appear, vanish or change role.
    pub fn watch(&mut self, hwnd: HWND, msg: u32) {
        let client: IMMNotificationClient = Watcher { hwnd: hwnd.0 as isize, msg }.into();
        if unsafe { self.devices.RegisterEndpointNotificationCallback(&client) }.is_ok() {
            self._notify = Some(client);
        }
    }

    pub fn set_manual(&mut self, id: Option<String>) {
        self.manual = id;
        self.refresh();
    }

    pub fn current(&self) -> Option<&Endpoint> {
        self.current.as_ref()
    }

    /// Call before using the device: re-reads Sonar's choice only if its database changed.
    pub fn sync(&mut self) -> Option<&Endpoint> {
        if self.current.is_none() || self.stamp != sonar::stamp() {
            self.refresh();
        }
        self.current()
    }

    pub fn refresh(&mut self) {
        self.stamp = sonar::stamp();
        let next = self.resolve();
        // Keep the open handle when nothing changed.
        let same = matches!((&self.current, &next), (Some(a), Some(b)) if a.id == b.id && a.state().is_ok());
        if !same {
            self.current = next;
        }
    }

    fn resolve(&self) -> Option<Endpoint> {
        let open = |id: &str| unsafe { self.devices.GetDevice(&HSTRING::from(id)).and_then(|d| Endpoint::open(&d)).ok() };
        if let Some(e) = self.manual.as_deref().and_then(open) {
            return Some(e);
        }
        // With Sonar off, the default is a real device: control it, exactly like Windows.
        let default = unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| Endpoint::open(&d)).ok() };
        if let Some(e) = default.filter(|e| !e.virtual_sonar) {
            return Some(e);
        }
        sonar::output_ids()
            .iter()
            .filter_map(|id| open(id))
            .find(|e| !e.virtual_sonar)
            .or_else(|| self.list().into_iter().find(|e| self.has_sonar_session(&e.id)))
    }

    /// Active physical output devices.
    pub fn list(&self) -> Vec<Endpoint> {
        unsafe {
            let Ok(all) = self.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return vec![] };
            (0..all.GetCount().unwrap_or(0))
                .filter_map(|i| all.Item(i).and_then(|d| Endpoint::open(&d)).ok())
                .filter(|e| !e.virtual_sonar)
                .collect()
        }
    }

    fn has_sonar_session(&self, id: &str) -> bool {
        let check = || -> Result<bool> {
            unsafe {
                let dev = self.devices.GetDevice(&HSTRING::from(id))?;
                let sessions = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
                for i in 0..sessions.GetCount()? {
                    let pid = sessions.GetSession(i)?.cast::<IAudioSessionControl2>()?.GetProcessId().unwrap_or(0);
                    if pid != 0 && process_name(pid).is_some_and(|n| SONAR_PROCESSES.contains(&n.as_str())) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        };
        check().unwrap_or(false)
    }
}

/// Lower-case executable name of a process.
fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        ok.ok()?;
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        path.rsplit('\\').next().map(str::to_lowercase)
    }
}

#[implement(IMMNotificationClient)]
struct Watcher {
    hwnd: isize,
    msg: u32,
}

impl Watcher {
    fn post(&self) -> Result<()> {
        // Runs on a system thread, so only hand the event over.
        unsafe { PostMessageW(Some(HWND(self.hwnd as _)), self.msg, WPARAM(0), LPARAM(0)) }
    }
}

impl IMMNotificationClient_Impl for Watcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> { self.post() }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> { self.post() }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> { self.post() }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> { self.post() }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::grid_step;

    fn run(from: f32, up: bool, percent: u32) -> Vec<i32> {
        let mut v = from / 100.0;
        (0..3).map(|_| { v = grid_step(v, up, percent); (v * 100.0).round() as i32 }).collect()
    }

    /// Expected values were measured from IAudioEndpointVolume::VolumeStepUp/Down.
    #[test]
    fn matches_windows_grid() {
        for (from, up, down) in [(30.0, [32, 34, 36], [28, 26, 24]), (31.0, [34, 36, 38], [30, 28, 26]), (31.5, [34, 36, 38], [30, 28, 26]), (5.0, [8, 10, 12], [4, 2, 0]), (1.0, [4, 6, 8], [0, 0, 0])] {
            assert_eq!(run(from, true, 2), up, "up from {from}");
            assert_eq!(run(from, false, 2), down, "down from {from}");
        }
    }

    #[test]
    fn other_steps_reach_both_ends() {
        assert_eq!(run(95.0, true, 3), [99, 100, 100]);
        assert_eq!(run(5.0, false, 5), [0, 0, 0]);
    }
}
