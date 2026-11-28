//! Event-driven tray/desktop bridge. No injected keys, global input hook,
//! periodic scanning, or reparenting of the GPU window into Explorer.
use desktopbox_core::desktop_index::IndexWatcher;
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    rc::Rc,
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR, Result, w},
};
pub const SHOW: i32 = 10001;
pub const HIDE: i32 = 10002;
pub const SETTINGS: i32 = 10003;
pub const RECOVER: i32 = 10004;
pub const EXIT: i32 = 10005;
pub const TOGGLE_ICONS: i32 = 10006;
const REFRESH: u32 = WM_APP + 40;
const TRAY: u32 = WM_APP + 41;
static LISTENER: AtomicIsize = AtomicIsize::new(0);
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Desktop,
    Display,
    Index,
    FlushSession,
    EndSession,
    Command(i32),
}
type Handler = Rc<dyn Fn(Event)>;
thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static TRAY_REGISTERED: Cell<bool> = const { Cell::new(false) };
}
fn queue(event: Event) {
    EVENTS.with(|slot| {
        let mut events = slot.borrow_mut();
        // Foreground/setting bursts need just one refresh per UI dispatch.
        if !matches!(event, Event::Desktop) || !events.iter().any(|e| matches!(e, Event::Desktop)) {
            events.push(event);
        }
    });
    if !PENDING.with(|pending| pending.replace(true))
        && slint::invoke_from_event_loop(|| {
            PENDING.with(|p| p.set(false));
            let events = EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()));
            let handler = HANDLER.with(|h| h.borrow().clone());
            if let Some(handler) = handler {
                for event in events {
                    handler(event);
                }
            }
        })
        .is_err()
    {
        PENDING.with(|p| p.set(false));
    }
}
unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let hwnd = HWND(LISTENER.load(Ordering::Relaxed) as *mut _);
    if !hwnd.is_invalid() {
        let _ = unsafe { PostMessageW(Some(hwnd), REFRESH, WPARAM(0), LPARAM(0)) };
    }
}
fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let module = unsafe { GetModuleHandleW(None) }
        .ok()
        .map(|m| HINSTANCE(m.0));
    let icon = unsafe { LoadIconW(module, PCWSTR(101usize as *const u16)) }.unwrap_or_default();
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (dst, src) in data
        .szTip
        .iter_mut()
        .zip("DesktopBox Slint — 双击显示，右键管理".encode_utf16())
    {
        *dst = src;
    }
    data
}
fn register_tray(hwnd: HWND) -> bool {
    let mut data = icon_data(hwnd);
    if data.hIcon.is_invalid() {
        return false;
    }
    let okay = unsafe {
        Shell_NotifyIconW(NIM_ADD, &data).as_bool()
            || Shell_NotifyIconW(NIM_MODIFY, &data).as_bool()
    };
    if okay {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
    }
    TRAY_REGISTERED.with(|registered| registered.set(okay));
    okay
}
unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if message != 0 && message == TASKBAR_CREATED.with(Cell::get) {
        register_tray(hwnd);
        queue(Event::Desktop);
        return LRESULT(0);
    }
    match message {
        REFRESH => queue(Event::Desktop),
        WM_SETTINGCHANGE if wp.0 == 0x002f => queue(Event::Display), // SPI_SETWORKAREA
        WM_SETTINGCHANGE => queue(Event::Desktop),
        WM_DISPLAYCHANGE | WM_DPICHANGED => queue(Event::Display),
        desktopbox_core::desktop_index::READY => queue(Event::Index),
        WM_QUERYENDSESSION => {
            // Logoff may terminate us before an async UI callback is dispatched.
            // This callback only snapshots pure state and flushes the writer;
            // it must not call native windows/GPU code re-entrantly.
            let handler = HANDLER.with(|h| h.borrow().clone());
            if let Some(handler) = handler {
                handler(Event::FlushSession);
            }
            return LRESULT(1);
        }
        WM_ENDSESSION if wp.0 != 0 => queue(Event::EndSession),
        TRAY => {
            let action = (lp.0 as u32) & 0xffff;
            if matches!(action, NIN_SELECT | WM_LBUTTONDBLCLK) {
                queue(Event::Command(SHOW));
            } else if matches!(action, WM_CONTEXTMENU | WM_RBUTTONUP)
                && let Ok(menu) = unsafe { CreatePopupMenu() }
            {
                for (id, text) in [
                    (SHOW, w!("显示全部盒子")),
                    (HIDE, w!("隐藏全部盒子")),
                    (TOGGLE_ICONS, w!("隐藏/显示桌面图标")),
                    (SETTINGS, w!("外观与设置…")),
                    (RECOVER, w!("找回盒子")),
                    (EXIT, w!("保存并退出")),
                ] {
                    let _ = unsafe { AppendMenuW(menu, MF_STRING, id as usize, text) };
                }
                let mut point = windows::Win32::Foundation::POINT::default();
                let _ = unsafe { GetCursorPos(&mut point) };
                let _ = unsafe { SetForegroundWindow(hwnd) };
                let command = unsafe {
                    TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        point.x,
                        point.y,
                        None,
                        hwnd,
                        None,
                    )
                }
                .0;
                let _ = unsafe { DestroyMenu(menu) };
                if command != 0 {
                    queue(Event::Command(command));
                }
                let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
    LRESULT(0)
}
pub struct Runtime {
    watcher: Option<IndexWatcher>,
    hwnd: HWND,
    hook: HWINEVENTHOOK,
    minimize_hook: HWINEVENTHOOK,
}
impl Runtime {
    pub fn start(handler: Handler, test_roots: Option<Vec<std::path::PathBuf>>) -> Result<Self> {
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            lpszClassName: w!("DesktopBox.Slint.Listener"),
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        unsafe { RegisterClassExW(&class) };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.lpszClassName,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?
        };
        let mut runtime = Self {
            watcher: None,
            hwnd,
            hook: HWINEVENTHOOK::default(),
            minimize_hook: HWINEVENTHOOK::default(),
        };
        if LISTENER
            .compare_exchange(0, hwnd.0 as isize, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(windows::core::Error::new(
                windows::core::HRESULT(0x80004005_u32 as i32),
                "桌面桥已启动",
            ));
        }
        HANDLER.with(|h| *h.borrow_mut() = Some(handler));
        TASKBAR_CREATED.with(|t| t.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }));
        runtime.hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if runtime.hook.0.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        // A late Shell minimize can arrive after the foreground refresh. Watch
        // only this process, never all window locations or a periodic poll.
        runtime.minimize_hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZEEND,
                None,
                Some(foreground),
                windows::Win32::System::Threading::GetCurrentProcessId(),
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if runtime.minimize_hook.0.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        if !register_tray(hwnd) {
            // Explorer may still be starting at logon. Keep the accessible
            // boxes alive; bounded retries and TaskbarCreated restore the tray.
            eprintln!("托盘尚未就绪，等待 Explorer 恢复");
        }
        runtime.watcher = Some(match test_roots {
            Some(roots) => IndexWatcher::start_for_roots(hwnd, roots)?,
            None => IndexWatcher::start(hwnd)?,
        });
        Ok(runtime)
    }
    pub fn take_snapshot(&self) -> Option<desktopbox_core::index::Snapshot> {
        self.watcher.as_ref()?.latest.lock().ok()?.take()
    }
    pub fn tray_registered(&self) -> bool {
        TRAY_REGISTERED.with(Cell::get)
    }
    pub fn ensure_tray(&self) -> bool {
        self.tray_registered() || register_tray(self.hwnd)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // Stop the worker before destroying its message destination.
        self.watcher.take();
        if !self.hook.0.is_null() {
            let _ = unsafe { UnhookWinEvent(self.hook) };
        }
        if !self.minimize_hook.0.is_null() {
            let _ = unsafe { UnhookWinEvent(self.minimize_hook) };
        }
        if LISTENER
            .compare_exchange(self.hwnd.0 as isize, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            HANDLER.with(|h| *h.borrow_mut() = None);
            EVENTS.with(|e| e.borrow_mut().clear());
            TRAY_REGISTERED.with(|registered| registered.set(false));
        }
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(self.hwnd)) };
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
pub fn desktop() -> HWND {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        if let Ok(view) =
            unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            && !view.is_invalid()
        {
            unsafe { *(data.0 as *mut HWND) = hwnd };
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut result = HWND::default();
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut result as *mut HWND as isize)) };
    result
}
pub fn attach(hwnd: HWND, desktop: HWND) -> Result<()> {
    use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, SetLastError};
    if unsafe { GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT) } != desktop.0 as isize {
        unsafe {
            SetLastError(ERROR_SUCCESS);
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, desktop.0 as isize);
        }
        if unsafe { GetLastError() } != ERROR_SUCCESS {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}
pub fn restore(hwnd: HWND, desktop: HWND) -> Result<()> {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    if desktop.is_invalid() {
        return Ok(());
    }
    let foreground = unsafe { GetForegroundWindow() };
    let mut desktop_pid = 0;
    let mut foreground_pid = 0;
    unsafe {
        GetWindowThreadProcessId(desktop, Some(&mut desktop_pid));
        GetWindowThreadProcessId(foreground, Some(&mut foreground_pid));
    }
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(foreground, &mut class) }.max(0) as usize;
    let shell_foreground = foreground == desktop
        || unsafe { IsChild(desktop, foreground).as_bool() }
        || (desktop_pid == foreground_pid
            && matches!(
                String::from_utf16_lossy(&class[..n]).as_str(),
                "Progman" | "WorkerW"
            ));
    let mut after = if shell_foreground {
        HWND_TOP
    } else {
        unsafe { GetWindow(desktop, GW_HWNDPREV) }.unwrap_or(HWND_TOP)
    };
    while after != HWND_TOP && !after.is_invalid() {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(after, Some(&mut pid));
        }
        if pid != unsafe { GetCurrentProcessId() } {
            break;
        }
        after = unsafe { GetWindow(after, GW_HWNDPREV) }.unwrap_or(HWND_TOP);
    }
    restore_iconic(hwnd);
    unsafe {
        SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS,
        )
    }
}
pub fn restore_iconic(hwnd: HWND) {
    if unsafe { IsIconic(hwnd).as_bool() } {
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    }
}
pub fn desktop_def_view() -> Option<HWND> {
    let host = desktop();
    if host.is_invalid() {
        return None;
    }
    unsafe { FindWindowExW(Some(host), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
        .ok()
        .filter(|hwnd| !hwnd.is_invalid())
}
pub fn desktop_icons_hidden() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    if let Some(def_view) = desktop_def_view()
        && let Ok(list) =
            unsafe { FindWindowExW(Some(def_view), None, w!("SysListView32"), PCWSTR::null()) }
        && !list.is_invalid()
    {
        return !unsafe { IsWindowVisible(list).as_bool() };
    }
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
            w!("HideIcons"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status == windows::Win32::Foundation::ERROR_SUCCESS && value != 0
}
pub fn toggle_desktop_icons() -> std::result::Result<bool, String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
    const TOGGLE_CMD: usize = 0x7073;
    let def_view = desktop_def_view().ok_or("未找到桌面图标容器")?;
    let _ = unsafe { SendMessageW(def_view, WM_COMMAND, Some(WPARAM(TOGGLE_CMD)), Some(LPARAM(0))) };
    let hidden = desktop_icons_hidden();
    let value: u32 = u32::from(hidden);
    let _ = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
            w!("HideIcons"),
            REG_DWORD.0,
            Some((&value as *const u32).cast()),
            size_of::<u32>() as u32,
        )
    };
    Ok(hidden)
}
