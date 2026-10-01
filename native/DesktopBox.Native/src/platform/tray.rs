//! Event-driven notification icon; Explorer restart re-registers it.
use super::dialogs::ModalGuard;
#[cfg(debug_assertions)]
use windows::Win32::Foundation::GetLastError;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{LIM_SMALL, LoadIconMetric},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};
pub const MESSAGE: u32 = WM_APP + 20;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
pub const SHOW: i32 = 10001;
pub const HIDE: i32 = 10002;
pub const RECOVER: i32 = 10003;
pub const NEW_BOX: i32 = 10004;
pub const EXIT: i32 = 10005;
const APP_ICON_RESOURCE_ID: usize = 101;
pub struct TrayIcon {
    data: NOTIFYICONDATAW,
    registered: std::cell::Cell<bool>,
}
impl TrayIcon {
    pub fn new(owner: HWND) -> Result<Self> {
        let module = unsafe { GetModuleHandleW(PCWSTR::null())? };
        let icon = unsafe {
            LoadIconMetric(
                Some(HINSTANCE(module.0)),
                PCWSTR(APP_ICON_RESOURCE_ID as *const u16),
                LIM_SMALL,
            )?
        };
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: MESSAGE,
            hIcon: icon,
            ..Default::default()
        };
        for (to, from) in data
            .szTip
            .iter_mut()
            .zip("DesktopBox Native — 双击显示盒子，右键管理".encode_utf16())
        {
            *to = from;
        }
        let tray = Self {
            data,
            registered: std::cell::Cell::new(false),
        };
        tray.restore();
        Ok(tray)
    }
    pub fn restore(&self) {
        unsafe {
            let added = Shell_NotifyIconW(NIM_ADD, &self.data).as_bool();
            #[cfg(debug_assertions)]
            let add_error = if added { None } else { Some(GetLastError()) };
            let modified = !added && Shell_NotifyIconW(NIM_MODIFY, &self.data).as_bool();
            let registered = added || modified;
            #[cfg(debug_assertions)]
            if !registered {
                eprintln!(
                    "托盘图标注册失败：owner={:?}, icon={:?}, NIM_ADD error={add_error:?}, NIM_MODIFY error={:?}",
                    self.data.hWnd,
                    self.data.hIcon,
                    GetLastError()
                );
            }
            self.registered.set(registered);
            if registered {
                let mut data = self.data;
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
        }
    }
    pub fn available(&self) -> bool {
        self.registered.get()
    }
    pub fn command(&self, wp: WPARAM, lp: LPARAM, hidden: bool) -> Result<i32> {
        let event = lp.0 as u32 & 0xffff;
        if matches!(event, NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONDBLCLK) {
            return Ok(SHOW);
        }
        if event != WM_CONTEXTMENU && event != WM_RBUTTONUP {
            return Ok(0);
        }
        let menu = unsafe { CreatePopupMenu()? };
        struct Menu(HMENU);
        impl Drop for Menu {
            fn drop(&mut self) {
                unsafe {
                    let _ = DestroyMenu(self.0);
                }
            }
        }
        let _menu = Menu(menu);
        let _modal = ModalGuard::enter();
        unsafe {
            AppendMenuW(menu, MF_STRING, SHOW as usize, w!("显示全部盒子"))?;
            AppendMenuW(
                menu,
                MF_STRING | if hidden { MF_CHECKED } else { MF_STRING },
                HIDE as usize,
                w!("隐藏全部盒子"),
            )?;
            AppendMenuW(
                menu,
                MF_STRING,
                RECOVER as usize,
                w!("找回盒子（移回可见工作区）"),
            )?;
            AppendMenuW(menu, MF_STRING, NEW_BOX as usize, w!("新建盒子…"))?;
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(menu, MF_STRING, 200, w!("半透明磨砂样式"))?;
            AppendMenuW(menu, MF_STRING, 201, w!("实色样式"))?;
            AppendMenuW(menu, MF_STRING, 207, w!("液态玻璃（预览）"))?;
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(menu, MF_STRING, EXIT as usize, w!("退出 DesktopBox Native"))?;
            let _ = SetForegroundWindow(self.data.hWnd);
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                wp.0 as i16 as i32,
                (wp.0 >> 16) as i16 as i32,
                None,
                self.data.hWnd,
                None,
            )
            .0;
            let _ = PostMessageW(Some(self.data.hWnd), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(command)
        }
    }
}
impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = DestroyIcon(self.data.hIcon);
        }
    }
}
