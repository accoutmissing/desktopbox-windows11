//! Desktop membership shared by the input and live-backdrop HWNDs.
use crate::geometry::RectI32;
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HINSTANCE, HWND, LPARAM,
            LRESULT, SetLastError, WPARAM,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, EnumWindows, FindWindowExW, GWLP_HWNDPARENT,
                GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP, RegisterClassExW, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
                SetWindowPos, WM_DPICHANGED, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_POPUP,
            },
        },
    },
    core::{BOOL, PCWSTR, Result, w},
};

pub(super) struct ForegroundHook(windows::Win32::UI::Accessibility::HWINEVENTHOOK);

impl ForegroundHook {
    pub(super) fn install() -> Result<Self> {
        use windows::Win32::UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            WindowsAndMessaging::{EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT},
        };
        unsafe extern "system" fn changed(
            _: HWINEVENTHOOK,
            _: u32,
            _: HWND,
            _: i32,
            _: i32,
            _: u32,
            _: u32,
        ) {
            // OUTOFCONTEXT delivers on our UI thread, so no foreign thread
            // touches the composition tree or the monitor registry.
            super::win32::request_desktop_refresh();
        }
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Self(hook))
        }
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::UI::Accessibility::UnhookWinEvent(self.0);
        }
    }
}

/// Explorer membership can change the effective HWND awareness. All host
/// calculations still use physical screen pixels and per-monitor rendering DPI.
pub(super) struct PhysicalPixels(DPI_AWARENESS_CONTEXT);
impl PhysicalPixels {
    pub(super) fn enter() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

/// An invisible 1-pixel popup retains the monitor's real DPI even while the
/// rendering HWND belongs to Explorer's desktop. Windows notifies it on scale changes;
/// it has no composition target, timers or input region.
pub(super) unsafe fn create_dpi_watcher(instance: HINSTANCE, bounds: RectI32) -> Result<HWND> {
    const CLASS: PCWSTR = w!("DesktopBox.Native.DpiWatcher");
    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_DPICHANGED {
            super::win32::request_display_rebuild();
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        hInstance: instance,
        lpszClassName: CLASS,
        lpfnWndProc: Some(procedure),
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(windows::core::Error::from_thread());
    }
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            CLASS,
            PCWSTR::null(),
            WS_POPUP,
            bounds.left,
            bounds.top,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

/// Use the actual icon container, not a wallpaper-only WorkerW or a Progman
/// placeholder during sign-in. A popup fallback is retried once Explorer is ready.
pub(super) unsafe fn find() -> Result<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        if let Ok(view) =
            unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
        {
            if !view.is_invalid() {
                unsafe { *(data.0 as *mut HWND) = hwnd };
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut desktop = HWND::default();
    let enumeration =
        unsafe { EnumWindows(Some(visit), LPARAM(&mut desktop as *mut HWND as isize)) };
    // The callback intentionally stops enumeration. windows-rs reports that
    // FALSE as an error even when we have already found the requested window.
    if desktop.is_invalid() {
        enumeration?;
    }
    Ok(desktop)
}

/// Keep GPU targets top-level. Explorer's cross-process child composition can
/// render black during Show Desktop even though the HWND remains visible.
/// Desktop ownership exempts the popup from ordinary application minimization;
/// foreground events restore its position above the desktop, below applications.
pub(super) unsafe fn set_owner(hwnd: HWND, owner: HWND, bounds: RectI32) -> Result<()> {
    let _pixels = PhysicalPixels::enter();
    if unsafe { GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT) } != owner.0 as isize {
        unsafe { SetLastError(ERROR_SUCCESS) };
        let previous = unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize) };
        if previous == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
            return Err(windows::core::Error::from_thread());
        }
    }
    unsafe {
        SetWindowPos(
            hwnd,
            (!owner.is_invalid()).then_some(HWND_NOTOPMOST),
            bounds.left,
            bounds.top,
            bounds.width(),
            bounds.height(),
            SWP_NOACTIVATE
                | SWP_NOOWNERZORDER
                | if !owner.is_invalid() {
                    Default::default()
                } else {
                    SWP_NOZORDER
                },
        )?;
    }
    Ok(())
}

pub(super) unsafe fn restore_z_order(hwnd: HWND, desktop: HWND) -> Result<()> {
    use windows::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{
            GW_HWNDPREV, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindow,
            GetWindowThreadProcessId, IsChild, WS_EX_NOREDIRECTIONBITMAP,
        },
    };
    if desktop.is_invalid() {
        return Ok(());
    }
    let foreground = unsafe { GetForegroundWindow() };
    let mut class = [0u16; 64];
    let length = unsafe { GetClassNameW(foreground, &mut class) }.max(0) as usize;
    let class = String::from_utf16_lossy(&class[..length]);
    let mut desktop_pid = 0;
    let mut foreground_pid = 0;
    unsafe {
        GetWindowThreadProcessId(desktop, Some(&mut desktop_pid));
        GetWindowThreadProcessId(foreground, Some(&mut foreground_pid));
    }
    let showing_desktop = foreground == desktop
        || unsafe { IsChild(desktop, foreground).as_bool() }
        || (desktop_pid == foreground_pid && matches!(class.as_str(), "Progman" | "WorkerW"));
    let mut after = if showing_desktop {
        HWND_TOP
    } else {
        unsafe { GetWindow(desktop, GW_HWNDPREV).ok() }.unwrap_or(HWND_TOP)
    };
    // Skip our own monitor/backdrop windows so repeated refreshes preserve the
    // relative layer order rather than rotating the same pair forever.
    while after != HWND_TOP && !after.is_invalid() {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(after, Some(&mut pid)) };
        if pid != unsafe { GetCurrentProcessId() }
            || unsafe { GetWindowLongPtrW(after, GWL_EXSTYLE) }
                & WS_EX_NOREDIRECTIONBITMAP.0 as isize
                == 0
        {
            break;
        }
        after = unsafe { GetWindow(after, GW_HWNDPREV).ok() }.unwrap_or(HWND_TOP);
    }
    unsafe {
        SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        )?;
    }
    Ok(())
}
