use crate::index::{Entry, Snapshot};
use std::{
    fs,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM},
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::{
            Com::CoTaskMemFree,
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
        UI::{
            Shell::{
                FOLDERID_Desktop, FOLDERID_PublicDesktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
            },
            WindowsAndMessaging::PostMessageW,
        },
    },
    core::{PCWSTR, Result},
};
pub const READY: u32 = 0x8007;
pub struct IndexWatcher {
    stop: HANDLE,
    thread: Option<JoinHandle<()>>,
    pub latest: Arc<Mutex<Option<Snapshot>>>,
}
impl Drop for IndexWatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe {
            let _ = CloseHandle(self.stop);
        }
    }
}
fn roots() -> Vec<PathBuf> {
    [FOLDERID_Desktop, FOLDERID_PublicDesktop]
        .into_iter()
        .filter_map(|id| unsafe {
            let ptr = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
            let value = ptr.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(ptr.0.cast()));
            value
        })
        .collect()
}
fn scan(roots: &[PathBuf]) -> Snapshot {
    let mut snapshot = Snapshot::default();
    for root in roots {
        let Ok(iterator) = fs::read_dir(root) else {
            continue;
        };
        let mut entries = Vec::new();
        let mut complete = true;
        for entry in iterator {
            let Ok(entry) = entry else {
                complete = false;
                break;
            };
            let Ok(metadata) = entry.metadata() else {
                complete = false;
                break;
            };
            if metadata.file_attributes() & 6 != 0
                || entry.file_name().eq_ignore_ascii_case("desktop.ini")
            {
                continue;
            }
            entries.push(Entry {
                path: entry.path(),
                directory: metadata.is_dir(),
                size: metadata.len(),
            });
        }
        if complete {
            snapshot.roots.push(root.clone());
            snapshot.entries.extend(entries);
        }
    }
    snapshot
        .entries
        .sort_by_key(|e| e.path.to_string_lossy().to_lowercase());
    snapshot
}
impl IndexWatcher {
    pub fn start(listener: HWND) -> Result<Self> {
        Self::start_for_roots(listener, roots())
    }
    pub fn start_for_roots(listener: HWND, roots: Vec<PathBuf>) -> Result<Self> {
        let stop = unsafe { CreateEventW(None, true, false, None)? };
        let stop_value = stop.0 as usize;
        let listener_value = listener.0 as usize;
        let latest = Arc::new(Mutex::new(None));
        let worker_latest = latest.clone();
        let thread = thread::Builder::new()
            .name("desktop-index".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let stop = HANDLE(stop_value as *mut _);
                let listener = HWND(listener_value as *mut _);
                let mut handles = vec![stop];
                for root in &roots {
                    let path: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
                    if let Ok(handle) = unsafe {
                        FindFirstChangeNotificationW(
                            PCWSTR(path.as_ptr()),
                            false,
                            FILE_NOTIFY_CHANGE_FILE_NAME
                                | FILE_NOTIFY_CHANGE_DIR_NAME
                                | FILE_NOTIFY_CHANGE_ATTRIBUTES
                                | FILE_NOTIFY_CHANGE_SIZE
                                | FILE_NOTIFY_CHANGE_LAST_WRITE,
                        )
                    } {
                        handles.push(handle);
                    }
                }
                let publish = || {
                    let next = scan(&roots);
                    if let Ok(mut latest) = worker_latest.lock() {
                        *latest = Some(next);
                    }
                    if !listener.is_invalid() {
                        let _ =
                            unsafe { PostMessageW(Some(listener), READY, WPARAM(0), LPARAM(0)) };
                    }
                };
                publish();
                'watch: loop {
                    let result = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                    let index = result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                    if index == 0 || index >= handles.len() {
                        break;
                    }
                    if unsafe { FindNextChangeNotification(handles[index]) }.is_err() {
                        break;
                    }
                    let burst = Instant::now();
                    loop {
                        let result = unsafe { WaitForMultipleObjects(&handles, false, 250) };
                        if result == WAIT_TIMEOUT {
                            break;
                        }
                        let index = result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
                        if index == 0 || index >= handles.len() {
                            break 'watch;
                        }
                        if unsafe { FindNextChangeNotification(handles[index]) }.is_err() {
                            break 'watch;
                        }
                        if burst.elapsed().as_millis() >= 1000 {
                            break;
                        }
                    }
                    publish();
                }
                for handle in handles.into_iter().skip(1) {
                    unsafe {
                        let _ = FindCloseChangeNotification(handle);
                    }
                }
            });
        match thread {
            Ok(thread) => Ok(Self {
                stop,
                thread: Some(thread),
                latest,
            }),
            Err(_) => {
                unsafe {
                    let _ = CloseHandle(stop);
                }
                Err(windows::core::Error::new(
                    windows::core::HRESULT(0x80004005_u32 as i32),
                    "无法创建索引监听线程",
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn wait_for(watcher: &IndexWatcher, expected: usize) -> Snapshot {
        let start = Instant::now();
        loop {
            if let Some(snapshot) = watcher.latest.lock().unwrap().take() {
                if snapshot.entries.len() == expected {
                    return snapshot;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "未收到目录变化通知"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
    #[test]
    fn directory_events_refresh_add_rename_remove_and_stop_cleanly() {
        let root = Fixture(std::env::temp_dir().join(format!(
            "desktopbox-index-test-{}",
            crate::management::new_id()
        )));
        fs::create_dir(&root.0).unwrap();
        let watcher = IndexWatcher::start_for_roots(HWND::default(), vec![root.0.clone()]).unwrap();
        wait_for(&watcher, 0);
        fs::write(root.0.join("before.txt"), b"test").unwrap();
        assert!(
            wait_for(&watcher, 1).entries[0]
                .path
                .ends_with("before.txt")
        );
        fs::rename(root.0.join("before.txt"), root.0.join("after.txt")).unwrap();
        assert!(wait_for(&watcher, 1).entries[0].path.ends_with("after.txt"));
        fs::remove_file(root.0.join("after.txt")).unwrap();
        wait_for(&watcher, 0);
        let stop = Instant::now();
        drop(watcher);
        assert!(stop.elapsed() < Duration::from_secs(1));
    }
}
