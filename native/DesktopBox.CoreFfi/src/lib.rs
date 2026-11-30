//! Panic-safe C-ABI bridge exposing `desktopbox-core` to WinUI 3 (C# / C++).
//!
//! All returned `*mut c_char` strings are heap-allocated UTF-8 NUL-terminated JSON
//! envelopes (`{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`) and MUST
//! be freed by the caller via `dbx_free_string`.
use core_engine::{
    config::{AppConfig, BoxConfig, BoxItemConfig, OrganizeRule},
    index::{self, Snapshot},
    management::{self, SortField},
};
use serde::Serialize;
use std::{
    ffi::{CStr, CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

#[derive(Serialize)]
struct Envelope<T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn ok_json<T: Serialize>(data: T) -> *mut c_char {
    let payload = serde_json::to_string(&Envelope {
        ok: true,
        data: Some(data),
        error: None,
    })
    .unwrap_or_else(|_| r#"{"ok":false,"error":"serialize failed"}"#.to_owned());
    into_raw(payload)
}

fn err_json(msg: impl Into<String>) -> *mut c_char {
    let payload = serde_json::to_string(&Envelope::<()> {
        ok: false,
        data: None,
        error: Some(msg.into()),
    })
    .unwrap_or_else(|_| r#"{"ok":false,"error":"serialize failed"}"#.to_owned());
    into_raw(payload)
}

fn into_raw(text: String) -> *mut c_char {
    CString::new(text)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":"interior nul"}"#).unwrap())
        .into_raw()
}

unsafe fn read_str<'a>(ptr: *const c_char) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err("null string pointer".into());
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|e| format!("invalid utf-8: {e}"))
}

fn ffi_guard(f: impl FnOnce() -> *mut c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| err_json("internal panic in core"))
}

/// Frees any string returned by `dbx_*` functions.
///
/// # Safety
/// `ptr` must be null or a pointer previously returned by this library and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

/// Returns the core library semantic version.
#[unsafe(no_mangle)]
pub extern "C" fn dbx_version() -> *mut c_char {
    ffi_guard(|| ok_json(env!("CARGO_PKG_VERSION")))
}

/// Loads `boxes.json` from `path` using `desktopbox-core` schema compatibility rules.
///
/// # Safety
/// `path` must be a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_load_config(path: *const c_char) -> *mut c_char {
    ffi_guard(|| {
        let Ok(path_str) = (unsafe { read_str(path) }) else {
            return err_json("invalid path");
        };
        match core_engine::config::load(Path::new(path_str)) {
            Ok(config) => ok_json(config),
            Err(err) => err_json(err),
        }
    })
}

/// Atomically writes `config_json` (`AppConfig`) to `path`.
///
/// # Safety
/// `path` and `config_json` must be valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_save_config(
    path: *const c_char,
    config_json: *const c_char,
) -> *mut c_char {
    ffi_guard(|| {
        let path_str = match unsafe { read_str(path) } {
            Ok(s) => s,
            Err(e) => return err_json(e),
        };
        let raw_json = match unsafe { read_str(config_json) } {
            Ok(s) => s,
            Err(e) => return err_json(e),
        };
        let parsed: AppConfig = match serde_json::from_str(raw_json) {
            Ok(c) => c,
            Err(e) => return err_json(format!("invalid config json: {e}")),
        };
        let target = Path::new(path_str);
        if let Some(parent) = target.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return err_json(format!("create_dir_all failed: {e}"));
        }
        let formatted = match serde_json::to_string_pretty(&parsed) {
            Ok(s) => s,
            Err(e) => return err_json(format!("serialize failed: {e}")),
        };
        let tmp = target.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, formatted) {
            return err_json(format!("write tmp failed: {e}"));
        }
        if let Err(e) = std::fs::rename(&tmp, target) {
            let _ = std::fs::remove_file(&tmp);
            return err_json(format!("atomic rename failed: {e}"));
        }
        ok_json(true)
    })
}

/// Creates a new empty `BoxConfig`.
///
/// # Safety
/// `name` must be a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_new_box(name: *const c_char) -> *mut c_char {
    ffi_guard(|| {
        let name_str = match unsafe { read_str(name) } {
            Ok(s) => s,
            Err(e) => return err_json(e),
        };
        ok_json(management::new_box(name_str))
    })
}

/// Creates a standard Windows System Icons box (This PC, Recycle Bin, Control Panel, Network).
#[unsafe(no_mangle)]
pub extern "C" fn dbx_new_system_icons_box(english: bool) -> *mut c_char {
    ffi_guard(|| ok_json(management::new_system_icons_box(english)))
}

/// Scans a local folder into sorted `BoxItemConfig` JSON array (used by Folder Portal boxes).
///
/// # Safety
/// `dir_path` must be a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_scan_directory(dir_path: *const c_char) -> *mut c_char {
    ffi_guard(|| {
        let dir_str = match unsafe { read_str(dir_path) } {
            Ok(s) => s,
            Err(e) => return err_json(e),
        };
        match index::scan_directory_items(Path::new(dir_str)) {
            Ok(items) => ok_json(items),
            Err(e) => err_json(e),
        }
    })
}

/// Reconciles an organize `BoxConfig` against a list of desktop root directories using custom wildcard rules.
///
/// # Safety
/// `box_json`, `roots_json` (`Vec<String>`), and `rules_json` (`Vec<OrganizeRule>`) must be valid UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_reconcile_roots_with_rules(
    box_json: *const c_char,
    roots_json: *const c_char,
    rules_json: *const c_char,
) -> *mut c_char {
    ffi_guard(|| {
        let mut config: BoxConfig = match unsafe { read_str(box_json) }
            .and_then(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let roots: Vec<String> = match unsafe { read_str(roots_json) }
            .and_then(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let rules: Vec<OrganizeRule> = match unsafe { read_str(rules_json) }
            .and_then(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let mut snapshot = Snapshot::default();
        for root in roots {
            let p = Path::new(&root);
            let Ok(read) = std::fs::read_dir(p) else {
                continue;
            };
            snapshot.roots.push(p.to_path_buf());
            for entry in read.flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if name.eq_ignore_ascii_case("desktop.ini")
                    || name.eq_ignore_ascii_case("thumbs.db")
                {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    snapshot.entries.push(index::Entry {
                        path,
                        directory: meta.is_dir(),
                        size: meta.len(),
                    });
                }
            }
        }
        let changed = index::reconcile_with_rules(&mut config, &snapshot, &rules);
        #[derive(Serialize)]
        struct ReconcileResult {
            changed: bool,
            config: BoxConfig,
        }
        ok_json(ReconcileResult { changed, config })
    })
}

/// Sorts a JSON array of `BoxItemConfig` by field (`1=Name, 2=Type, 3=Modified, 4=Size`).
///
/// # Safety
/// `items_json` must be a valid NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_sort_items(
    items_json: *const c_char,
    field: i32,
    descending: bool,
) -> *mut c_char {
    ffi_guard(|| {
        let mut items: Vec<BoxItemConfig> = match unsafe { read_str(items_json) }
            .and_then(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
        {
            Ok(v) => v,
            Err(e) => return err_json(e),
        };
        let Some(sort_field) = SortField::from_i32(field) else {
            return err_json("invalid sort field");
        };
        management::sort_items(&mut items, sort_field, descending);
        ok_json(items)
    })
}

/// Tests whether `text` matches wildcard `pattern` (`*` and `?`, case-insensitive).
///
/// # Safety
/// `pattern` and `text` must be valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dbx_wildcard_match(pattern: *const c_char, text: *const c_char) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(pat) = (unsafe { read_str(pattern) }) else {
            return false;
        };
        let Ok(val) = (unsafe { read_str(text) }) else {
            return false;
        };
        index::wildcard_match(pat, val)
    }))
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take_json(ptr: *mut c_char) -> serde_json::Value {
        assert!(!ptr.is_null());
        let text = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned();
        unsafe { dbx_free_string(ptr) };
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn ffi_version_and_system_icons_box_work() {
        let ver = take_json(dbx_version());
        assert_eq!(ver["ok"], true);
        assert_eq!(ver["data"], "0.6.0");

        let sys = take_json(dbx_new_system_icons_box(false));
        assert_eq!(sys["ok"], true);
        assert_eq!(sys["data"]["items"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn ffi_wildcard_and_sorting_roundtrip() {
        let pat = CString::new("*发票*").unwrap();
        let hit = CString::new("2026差旅发票.pdf").unwrap();
        let miss = CString::new("readme.md").unwrap();
        assert!(unsafe { dbx_wildcard_match(pat.as_ptr(), hit.as_ptr()) });
        assert!(!unsafe { dbx_wildcard_match(pat.as_ptr(), miss.as_ptr()) });

        let items =
            CString::new(r#"[{"id":"1","displayName":"Z.txt"},{"id":"2","displayName":"A.txt"}]"#)
                .unwrap();
        let sorted = take_json(unsafe { dbx_sort_items(items.as_ptr(), 1, false) });
        assert_eq!(sorted["ok"], true);
        assert_eq!(sorted["data"][0]["displayName"], "A.txt");
    }
}
