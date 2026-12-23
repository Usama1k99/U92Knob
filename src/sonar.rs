//! Reads which physical device SteelSeries Sonar plays to.
//!
//! Sonar keeps its settings in a SQLite database. Windows ships SQLite as `winsqlite3.dll`,
//! so the database is read (strictly read-only) without bundling an engine.

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::PathBuf,
    ptr::{null, null_mut},
    time::SystemTime,
};

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "C" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_column_text(st: *mut c_void, col: c_int) -> *const c_char;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
}

const SQLITE_OPEN_READONLY: c_int = 1;
const SQLITE_ROW: c_int = 100;

fn db_path() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default())
        .join(r"SteelSeries\GG\apps\sonar\db\database.db")
}

/// Changes whenever Sonar writes its database (including the write-ahead log).
pub fn stamp() -> [Option<SystemTime>; 2] {
    let db = db_path();
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    [db, wal.into()].map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

/// Endpoint ids Sonar may be playing to, best match first.
pub fn output_ids() -> Vec<String> {
    let rows = read_keys().unwrap_or_default();
    pick(&rows)
}

fn pick(rows: &[(String, String)]) -> Vec<String> {
    let get = |k: &str| rows.iter().find(|(key, _)| key == k).map(|(_, v)| v.trim());
    let streaming = get("MODE").is_some_and(|m| m.eq_ignore_ascii_case("stream"));
    let stream = ["MONITORING_STREAM_MODE_DEVICE_ID", "STREAMING_STREAM_MODE_DEVICE_ID"];
    let classic = ["LAST_SELECTED_GAME", "LAST_SELECTED_MEDIA", "LAST_SELECTED_CHAT_RENDER", "LAST_SELECTED_AUX"];
    let mut ids: Vec<String> = Vec::new();
    for key in stream.iter().filter(|_| streaming).chain(&classic) {
        if let Some(v) = get(key).filter(|v| !v.is_empty()) {
            if !ids.iter().any(|i| i == v) {
                ids.push(v.to_owned());
            }
        }
    }
    ids
}

fn read_keys() -> Option<Vec<(String, String)>> {
    let path = db_path();
    if !path.exists() {
        return None;
    }
    let file = CString::new(path.to_str()?).ok()?;
    let sql = c"SELECT key, value FROM key_value WHERE key IN ('MODE',\
        'MONITORING_STREAM_MODE_DEVICE_ID','STREAMING_STREAM_MODE_DEVICE_ID',\
        'LAST_SELECTED_GAME','LAST_SELECTED_MEDIA','LAST_SELECTED_CHAT_RENDER','LAST_SELECTED_AUX')";
    let mut rows = Vec::new();
    unsafe {
        let (mut db, mut st) = (null_mut(), null_mut());
        if sqlite3_open_v2(file.as_ptr(), &mut db, SQLITE_OPEN_READONLY, null()) == 0 {
            sqlite3_busy_timeout(db, 50);
            if sqlite3_prepare_v2(db, sql.as_ptr(), -1, &mut st, null_mut()) == 0 {
                while sqlite3_step(st) == SQLITE_ROW {
                    let text = |i| {
                        let p = sqlite3_column_text(st, i);
                        if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
                    };
                    rows.push((text(0), text(1)));
                }
            }
            sqlite3_finalize(st);
        }
        sqlite3_close(db);
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[(&str, &str)]) -> Vec<(String, String)> {
        r.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn classic_mode_prefers_game() {
        let r = rows(&[("MODE", "Classic"), ("LAST_SELECTED_MEDIA", "m"), ("LAST_SELECTED_GAME", "g"), ("MONITORING_STREAM_MODE_DEVICE_ID", "s")]);
        assert_eq!(pick(&r), ["g", "m"]);
    }

    #[test]
    fn streamer_mode_prefers_monitoring() {
        let r = rows(&[("MODE", "stream"), ("LAST_SELECTED_GAME", "g"), ("MONITORING_STREAM_MODE_DEVICE_ID", "s")]);
        assert_eq!(pick(&r), ["s", "g"]);
    }
}
