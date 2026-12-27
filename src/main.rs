//! U92Knob: the keyboard volume knob controls the device you actually hear.
#![windows_subsystem = "windows"]

mod audio;
mod autostart;
mod fullscreen;
mod gfx;
mod hook;
mod monitors;
mod overlay;
mod settings;
mod settings_ui;
mod sonar;
mod tray;
mod worker;

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Console::*, Threading::CreateMutexW},
        UI::WindowsAndMessaging::*,
    },
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("--settings") => report(settings_ui::run()),
        Some("--probe") => {
            unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
            println!("\n{}", worker::probe());
            0
        }
        Some("--quit") => {
            tray::post(WM_CLOSE);
            0
        }
        _ => run(),
    };
    std::process::exit(code);
}

fn run() -> i32 {
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("U92Knob_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Starting it again opens the settings of the running copy.
            tray::post(tray::WM_OPEN_SETTINGS);
            return 0;
        }
        autostart::migrate();
        report(tray::run())
    }
}

fn report(r: Result<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            let text = HSTRING::from(format!("U92Knob could not start.\n\n{e}"));
            unsafe { MessageBoxW(None, &text, w!("U92Knob"), MB_ICONERROR) };
            1
        }
    }
}
