//! Independent profile, one sleeping writer, debounced by the UI. Imports stay
//! read-only; neither startup nor migration silently touches the installed app.
use desktopbox_core::config::AppConfig;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

fn index_ids(value: &Value, ids: &mut HashMap<String, Value>) {
    match value {
        Value::Object(object) => {
            if let Some(id) = object.get("id").and_then(Value::as_str) {
                ids.insert(id.to_owned(), value.clone());
            }
            for child in object.values() {
                index_ids(child, ids);
            }
        }
        Value::Array(items) => {
            for item in items {
                index_ids(item, ids);
            }
        }
        _ => {}
    }
}
fn merge(old: &Value, new: &Value, ids: &HashMap<String, Value>) -> Value {
    match new {
        Value::Object(next) => {
            let base = next
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| ids.get(id))
                .unwrap_or(old);
            let mut result = base.as_object().cloned().unwrap_or_default();
            for (key, value) in next {
                let previous = result.get(key).unwrap_or(&Value::Null);
                let value = merge(previous, value, ids);
                result.insert(key.clone(), value);
            }
            Value::Object(result)
        }
        Value::Array(next) => Value::Array(
            next.iter()
                .map(|item| merge(&Value::Null, item, ids))
                .collect(),
        ),
        _ => new.clone(),
    }
}
pub fn document(config: &AppConfig) -> Result<Value, String> {
    let previous = config.source_document.as_ref().cloned().unwrap_or_default();
    let mut ids = HashMap::new();
    index_ids(&previous, &mut ids);
    let next = serde_json::to_value(config).map_err(|e| e.to_string())?;
    let mut result = merge(&previous, &next, &ids);
    // Ownership metadata must follow cross-box index moves, not the old ID owner.
    if let Some(boxes) = result.get_mut("boxes").and_then(Value::as_array_mut) {
        for b in boxes {
            let id = b["id"].clone();
            if let Some(items) = b.get_mut("items").and_then(Value::as_array_mut) {
                for item in items {
                    item["boxId"] = id.clone();
                }
            }
            if let Some(tabs) = b.get_mut("tabs").and_then(Value::as_array_mut) {
                for tab in tabs {
                    if let Some(items) = tab.get_mut("items").and_then(Value::as_array_mut) {
                        for item in items {
                            item["boxId"] = id.clone();
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}

fn write_atomic(path: &Path, value: &Value, expected: &Option<Value>) -> Result<(), String> {
    use windows::{
        Win32::Storage::FileSystem::{
            MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        },
        core::PCWSTR,
    };
    let current = match fs::read(path) {
        Ok(bytes) => Some(
            serde_json::from_slice::<Value>(&bytes)
                .map_err(|_| "磁盘配置已损坏，拒绝覆盖".to_string())?,
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    if &current != expected {
        return Err("配置被其他程序修改，拒绝覆盖；请重新启动读取".into());
    }
    let temporary = path.with_extension("json.slint-tmp");
    let backup = path.with_extension("json.bak");
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| format!("创建临时配置失败：{e}"))?;
    let result = (|| {
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        drop(file);
        if current.is_some() {
            fs::copy(path, &backup).map_err(|e| format!("备份失败，未替换配置：{e}"))?;
        }
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let src = wide(&temporary);
        let dest = wide(path);
        unsafe {
            MoveFileExW(
                PCWSTR(src.as_ptr()),
                PCWSTR(dest.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| e.to_string())
    })();
    // Only remove our own freshly created temporary file, never a prior orphan.
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

enum Job {
    Wake,
    Flush(mpsc::SyncSender<Result<(), String>>),
    Stop,
}
pub struct Writer {
    tx: mpsc::Sender<Job>,
    latest: Arc<Mutex<Option<Value>>>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    _lock: File,
}
impl Writer {
    pub fn start(path: PathBuf, original: Option<Value>) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(path.with_extension("json.slint-lock"))
            .map_err(|e| format!("配置已被另一实例占用或无法锁定：{e}"))?;
        let (tx, rx) = mpsc::channel();
        let latest: Arc<Mutex<Option<Value>>> = Arc::default();
        let error: Arc<Mutex<Option<String>>> = Arc::default();
        let pending = latest.clone();
        let errors = error.clone();
        let thread = thread::Builder::new()
            .name("slint-config-writer".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut previous = original;
                while let Ok(job) = rx.recv() {
                    if matches!(job, Job::Stop) {
                        break;
                    }
                    let value = pending.lock().ok().and_then(|mut slot| slot.take());
                    let had_value = value.is_some();
                    let result = if let Some(value) = value {
                        if previous.as_ref() == Some(&value) {
                            // A failed external-change check is not made safe
                            // merely by submitting an older in-memory value.
                            errors
                                .lock()
                                .ok()
                                .and_then(|e| e.clone())
                                .map_or(Ok(()), Err)
                        } else {
                            write_atomic(&path, &value, &previous).map(|()| previous = Some(value))
                        }
                    } else {
                        Ok(())
                    };
                    if let Ok(mut error) = errors.lock() {
                        if let Err(e) = &result {
                            *error = Some(e.clone());
                        } else if had_value {
                            *error = None;
                        }
                    }
                    if let Job::Flush(reply) = job {
                        let result = errors
                            .lock()
                            .ok()
                            .and_then(|e| e.clone())
                            .map_or(Ok(()), Err);
                        let _ = reply.send(result);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            latest,
            error,
            thread: Some(thread),
            _lock: lock,
        })
    }
    pub fn submit(&self, value: Value) {
        if let Ok(mut slot) = self.latest.lock() {
            *slot = Some(value);
        }
        let _ = self.tx.send(Job::Wake);
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }
    pub fn flush(&self) -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx.send(Job::Flush(tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "等待配置保存超时".to_owned())?
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.flush();
        let _ = self.tx.send(Job::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktopbox_core::management;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("slint-profile-test-{}", management::new_id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn unknown_metadata_survives_cross_box_move() {
        let mut first = management::new_box("first");
        let mut second = management::new_box("second");
        let item = desktopbox_core::config::BoxItemConfig {
            id: "item".into(),
            display_name: "file".into(),
            ..Default::default()
        };
        first.items.push(item.clone());
        let mut config = AppConfig {
            boxes: vec![first, second.clone()],
            ..Default::default()
        };
        let mut original = serde_json::to_value(&config).unwrap();
        original["vendor"] = serde_json::json!({"retained": true});
        original["settings"]["future"] = serde_json::json!(7);
        original["boxes"][0]["items"][0]["extra"] = serde_json::json!("keep");
        config.source_document = Some(original);
        config.boxes[0].items.clear();
        second.items.push(item);
        config.boxes[1] = second;
        let saved = document(&config).unwrap();
        assert_eq!(saved["vendor"]["retained"], true);
        assert_eq!(saved["settings"]["future"], 7);
        assert_eq!(saved["boxes"][1]["items"][0]["extra"], "keep");
        assert_eq!(saved["boxes"][1]["items"][0]["boxId"], config.boxes[1].id);
    }
    #[test]
    fn writer_roundtrip_backup_lock_and_external_change_protection() {
        let root = Fixture::new();
        let path = root.0.join("boxes.json");
        let writer = Writer::start(path.clone(), None).unwrap();
        assert!(Writer::start(path.clone(), None).is_err());
        let first = serde_json::json!({"boxes": [], "settings": {"blur": 24}});
        writer.submit(first.clone());
        writer.flush().unwrap();
        let second = serde_json::json!({"boxes": [], "settings": {"blur": 48}});
        writer.submit(second.clone());
        writer.flush().unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path.with_extension("json.bak")).unwrap())
                .unwrap(),
            first
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            second
        );
        fs::write(&path, b"{\"external\":true}").unwrap();
        writer.submit(serde_json::json!({"boxes": [1]}));
        assert!(writer.flush().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{\"external\":true}");
        writer.submit(second);
        assert!(writer.flush().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{\"external\":true}");
        drop(writer);
    }
    #[test]
    fn failed_backup_and_existing_temp_do_not_replace_original() {
        let root = Fixture::new();
        let path = root.0.join("boxes.json");
        let original = serde_json::json!({"boxes":[]});
        fs::write(&path, original.to_string()).unwrap();
        fs::create_dir(path.with_extension("json.bak")).unwrap();
        assert!(
            write_atomic(
                &path,
                &serde_json::json!({"boxes":[1]}),
                &Some(original.clone())
            )
            .is_err()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            original
        );
        fs::write(path.with_extension("json.slint-tmp"), b"orphan").unwrap();
        assert!(write_atomic(&path, &original, &Some(original.clone())).is_err());
        assert_eq!(
            fs::read(path.with_extension("json.slint-tmp")).unwrap(),
            b"orphan"
        );
    }
}
