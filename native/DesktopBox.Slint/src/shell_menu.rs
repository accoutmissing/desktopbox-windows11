//! Native Windows Shell right-click context menu on a dedicated STA thread,
//! with fallback actions for virtual/non-filesystem entries and custom box commands.
use std::{
    cell::RefCell,
    mem::size_of,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM,
            LRESULT, S_FALSE, S_OK, WPARAM,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::{
            Shell::{
                CMF_NORMAL, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, Common::ITEMIDLIST,
                IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, SEE_MASK_UNICODE,
                SHBindToParent, SHParseDisplayName, ShellExecuteW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, HMENU, MF_SEPARATOR, MF_STRING, RegisterClassW, SW_SHOWNORMAL,
                SetForegroundWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenuEx, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{Interface, PCSTR, PCWSTR, w},
};

const CMD_FIRST: u32 = 1;
const CMD_LAST: u32 = 0x6FFF;
const ID_REMOVE: u32 = 0x7000;
const ID_OPEN_LOCATION: u32 = 0x7001;
const ID_COPY_PATH: u32 = 0x7002;
const ID_OPEN_FALLBACK: u32 = 0x7003;
const CF_UNICODETEXT_FMT: u32 = 13;

static MENU_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_open() -> bool {
    MENU_ACTIVE.load(Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileMenuAction {
    None,
    RemoveFromBox,
    OpenLocation(String),
    CopyPath(String),
}

struct ActiveGuard;
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        MENU_ACTIVE.store(false, Ordering::Release);
    }
}

struct ComStaGuard(bool);
impl ComStaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr == S_OK || hr == S_FALSE)
    }
}
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct PidlGuard(*mut ITEMIDLIST);
impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

struct MenuGuard(HMENU);
impl Drop for MenuGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }
}

struct HookWindow(HWND);
impl Drop for HookWindow {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
}

type ActionCallback = Rc<dyn Fn(usize, FileMenuAction)>;

thread_local! {
    static ACTIVE_CM2: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
    static ACTIVE_CM3: RefCell<Option<IContextMenu3>> = const { RefCell::new(None) };
    static ACTION_HANDLER: RefCell<Option<ActionCallback>> = const { RefCell::new(None) };
}

pub fn set_handler(handler: ActionCallback) {
    ACTION_HANDLER.with(|slot| *slot.borrow_mut() = Some(handler));
}

pub fn clear_handler() {
    ACTION_HANDLER.with(|slot| *slot.borrow_mut() = None);
}

struct HandlerClearGuard;
impl Drop for HandlerClearGuard {
    fn drop(&mut self) {
        ACTIVE_CM3.with(|slot| *slot.borrow_mut() = None);
        ACTIVE_CM2.with(|slot| *slot.borrow_mut() = None);
    }
}

unsafe extern "system" fn menu_hook_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mut result = LRESULT(0);
    let handled_cm3 = ACTIVE_CM3.with(|slot| {
        if let Some(cm3) = slot.borrow().as_ref() {
            unsafe { cm3.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result)) }.is_ok()
        } else {
            false
        }
    });
    if handled_cm3 {
        return result;
    }
    let handled_cm2 = ACTIVE_CM2.with(|slot| {
        if let Some(cm2) = slot.borrow().as_ref() {
            unsafe { cm2.HandleMenuMsg(msg, wparam, lparam) }.is_ok()
        } else {
            false
        }
    });
    if handled_cm2 {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn create_hook_window() -> Option<HookWindow> {
    let class_name = w!("DesktopBox.Slint.ContextMenuHook");
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }.ok()?.0);
    let wc = WNDCLASSW {
        hInstance: instance,
        lpszClassName: class_name,
        lpfnWndProc: Some(menu_hook_wndproc),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
        return None;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            PCWSTR::null(),
            WS_POPUP,
            -32000,
            -32000,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .ok()?;
    Some(HookWindow(hwnd))
}

pub fn show_async(box_index: usize, path: String, selected_count: usize, point: (i32, i32)) {
    if MENU_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("slint-shell-menu".into())
        .spawn(move || {
            let _active = ActiveGuard;
            let action = show_blocking(&path, selected_count, point);
            let _ = slint::invoke_from_event_loop(move || {
                ACTION_HANDLER.with(|slot| {
                    if let Some(handler) = slot.borrow().as_ref() {
                        handler(box_index, action);
                    }
                });
            });
        });
}

fn is_local_existing_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with("::") && !path.starts_with("http") && Path::new(path).exists()
}

fn show_blocking(path: &str, selected_count: usize, point: (i32, i32)) -> FileMenuAction {
    let _com = ComStaGuard::enter();
    let Some(hook) = create_hook_window() else {
        return FileMenuAction::None;
    };
    let Ok(raw_menu) = (unsafe { CreatePopupMenu() }) else {
        return FileMenuAction::None;
    };
    let menu = MenuGuard(raw_menu);

    let trimmed = path.trim();
    let mut shell_cm: Option<(PidlGuard, IShellFolder, IContextMenu)> = None;

    if !trimmed.is_empty() && !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        let wide: Vec<u16> = trimmed.encode_utf16().chain(Some(0)).collect();
        let mut pidl = std::ptr::null_mut();
        if unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None) }.is_ok()
            && !pidl.is_null()
        {
            let pidl_guard = PidlGuard(pidl);
            let mut child_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if let Ok(parent) = unsafe {
                SHBindToParent::<IShellFolder>(pidl_guard.0 as *const ITEMIDLIST, Some(&mut child_pidl))
            } && !child_pidl.is_null()
                && let Ok(cm) = unsafe {
                    parent.GetUIObjectOf::<IContextMenu>(
                        HWND::default(),
                        &[child_pidl as *const ITEMIDLIST],
                        None,
                    )
                }
            {
                let hr = unsafe { cm.QueryContextMenu(menu.0, 0, CMD_FIRST, CMD_LAST, CMF_NORMAL) };
                if hr.is_ok() {
                    shell_cm = Some((pidl_guard, parent, cm));
                }
            }
        }
    }

    let _clear_handlers = HandlerClearGuard;
    if let Some((_, _, cm)) = &shell_cm {
        ACTIVE_CM2.with(|slot| *slot.borrow_mut() = cm.cast::<IContextMenu2>().ok());
        ACTIVE_CM3.with(|slot| *slot.borrow_mut() = cm.cast::<IContextMenu3>().ok());
        let _ = unsafe { AppendMenuW(menu.0, MF_SEPARATOR, 0, PCWSTR::null()) };
    } else if !trimmed.is_empty() {
        let _ = unsafe { AppendMenuW(menu.0, MF_STRING, ID_OPEN_FALLBACK as usize, w!("打开")) };
    }

    if is_local_existing_path(trimmed) {
        let _ = unsafe {
            AppendMenuW(
                menu.0,
                MF_STRING,
                ID_OPEN_LOCATION as usize,
                w!("打开所在位置"),
            )
        };
    }
    if !trimmed.is_empty() {
        let _ = unsafe { AppendMenuW(menu.0, MF_STRING, ID_COPY_PATH as usize, w!("复制路径")) };
    }
    let remove_label: Vec<u16> = if selected_count > 1 {
        format!("从盒子移除所选 {selected_count} 项引用")
    } else {
        "从盒子移除引用".to_owned()
    }
    .encode_utf16()
    .chain(Some(0))
    .collect();
    let _ = unsafe {
        AppendMenuW(
            menu.0,
            MF_STRING,
            ID_REMOVE as usize,
            PCWSTR(remove_label.as_ptr()),
        )
    };

    let _ = unsafe { SetForegroundWindow(hook.0) };
    let cmd = unsafe {
        TrackPopupMenuEx(
            menu.0,
            (TPM_RETURNCMD | TPM_LEFTALIGN | TPM_RIGHTBUTTON).0,
            point.0,
            point.1,
            hook.0,
            None,
        )
    }
    .0 as u32;

    if cmd == 0 {
        return FileMenuAction::None;
    }
    if cmd == ID_REMOVE {
        return FileMenuAction::RemoveFromBox;
    }
    if cmd == ID_OPEN_LOCATION {
        return FileMenuAction::OpenLocation(trimmed.to_owned());
    }
    if cmd == ID_COPY_PATH {
        return FileMenuAction::CopyPath(trimmed.to_owned());
    }
    if cmd == ID_OPEN_FALLBACK {
        let _ = crate::windows_host::open_file(trimmed);
        return FileMenuAction::None;
    }
    if (CMD_FIRST..=CMD_LAST).contains(&cmd)
        && let Some((_pidl, _parent, cm)) = &shell_cm
    {
        let verb_offset = (cmd - CMD_FIRST) as usize;
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE,
            hwnd: HWND::default(),
            lpVerb: PCSTR(verb_offset as *const u8),
            lpVerbW: PCWSTR(verb_offset as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = unsafe { cm.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO) };
    }
    FileMenuAction::None
}

pub fn open_in_explorer(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err("目标文件或目录不存在".into());
    }
    let arg = format!("/select,\"{}\"", path.replace('"', ""));
    let wide_arg: Vec<u16> = arg.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(wide_arg.as_ptr()),
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("无法打开资源管理器".into())
    } else {
        Ok(())
    }
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let utf16: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = utf16.len() * size_of::<u16>();
    let hglobal: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }.map_err(|e| e.to_string())?;
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return Err("锁定剪贴板内存失败".into());
    }
    unsafe {
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr.cast::<u16>(), utf16.len());
        let _ = GlobalUnlock(hglobal);
    }
    unsafe { OpenClipboard(None) }.map_err(|e| e.to_string())?;
    let res = (|| {
        unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
        unsafe { SetClipboardData(CF_UNICODETEXT_FMT, Some(HANDLE(hglobal.0))) }
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = unsafe { CloseClipboard() };
    res
}
