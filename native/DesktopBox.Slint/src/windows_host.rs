//! Narrow OS boundary. No input injection, screen polling or configuration I/O.
use crate::state::Display;
use desktopbox_core::geometry::RectI32;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit;
use std::{ffi::c_void, mem::size_of};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL},
        },
    },
    core::{BOOL, PCWSTR, w},
};

pub fn displays() -> Result<Vec<Display>, String> {
    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        parameter: LPARAM,
    ) -> BOOL {
        let output = unsafe { &mut *(parameter.0 as *mut Vec<Display>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
            let mut dpi_x = 96;
            let mut dpi_y = 96;
            let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            let rect = |r: RECT| RectI32::new(r.left, r.top, r.right, r.bottom);
            let item = Display {
                bounds: rect(info.monitorInfo.rcMonitor),
                work: rect(info.monitorInfo.rcWork),
                dpi: dpi_x.max(96),
                device: info.szDevice,
            };
            if info.monitorInfo.dwFlags & 1 != 0 {
                output.insert(0, item);
            } else {
                output.push(item);
            }
        }
        true.into()
    }
    let mut result = Vec::<Display>::new();
    if !unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(callback),
            LPARAM(&mut result as *mut _ as isize),
        )
    }
    .as_bool()
        || result.is_empty()
    {
        return Err("读取显示器工作区失败".into());
    }
    Ok(result)
}

pub fn native_handle(window: &winit::window::Window) -> Option<HWND> {
    let RawWindowHandle::Win32(raw) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut c_void))
}

pub fn is_tool_window(window: &winit::window::Window) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOOLWINDOW,
    };
    native_handle(window).is_some_and(|hwnd| unsafe {
        GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
    })
}
pub fn is_topmost(window: &winit::window::Window) -> bool {
    native_handle(window).is_some_and(is_topmost_handle)
}
pub fn is_topmost_handle(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOPMOST};
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}
pub fn set_topmost(window: &winit::window::Window, enabled: bool) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let hwnd = native_handle(window).ok_or("无法取得置顶窗口")?;
    if is_topmost_handle(hwnd) != enabled {
        unsafe {
            SetWindowPos(
                hwnd,
                Some(if enabled {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub fn set_content_visible(window: &winit::window::Window, visible: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindow,
    };
    if let Some(hwnd) = native_handle(window)
        && unsafe { IsWindowVisible(hwnd).as_bool() } != visible
    {
        let _ = unsafe { ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
        if visible {
            window.request_redraw();
        }
    }
}
pub fn set_content_position(window: &winit::window::Window, x: i32, y: i32) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let hwnd = native_handle(window).ok_or("无法取得移动窗口")?;
    // GPU owns all content: don't scroll/copy GDI's old valid pixels when the
    // canvas and window origin move together near an edge.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS,
        )
    }
    .map_err(|e| e.to_string())
}
/// Own-window clip only, rectangular at the screen edge; Slint's rounded
/// antialiasing is retained rather than replaced by a binary rounded region.
pub fn set_visible_region(
    window: &winit::window::Window,
    region: Option<RectI32>,
) -> Result<(), String> {
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn};
    let hwnd = native_handle(window).ok_or("无法取得裁切窗口")?;
    let rgn = region.map(|r| unsafe { CreateRectRgn(r.left, r.top, r.right, r.bottom) });
    if rgn.is_some_and(|r| r.is_invalid()) {
        return Err("创建边缘区域失败".into());
    }
    // Called inside the render notifier; Slint paints immediately afterwards.
    // Avoid a separate GDI erase/redraw between the new region and GPU present.
    if unsafe { SetWindowRgn(hwnd, rgn, false) } == 0 {
        if let Some(rgn) = rgn {
            let _ = unsafe { DeleteObject(HGDIOBJ(rgn.0)) };
        }
        return Err("更新边缘区域失败".into());
    }
    Ok(())
}
pub fn visible_region(window: &winit::window::Window) -> Option<RectI32> {
    visible_region_handle(native_handle(window)?)
}
pub fn visible_region_handle(hwnd: HWND) -> Option<RectI32> {
    use windows::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetRgnBox, GetWindowRgn, HGDIOBJ,
    };
    let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
    if region.is_invalid() {
        return None;
    }
    let mut rect = RECT::default();
    let result = unsafe { GetWindowRgn(hwnd, region) };
    if result.0 != 0 {
        let _ = unsafe { GetRgnBox(region, &mut rect) };
    }
    let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
    (result.0 != 0).then_some(RectI32::new(rect.left, rect.top, rect.right, rect.bottom))
}

pub fn is_per_monitor_v2() -> bool {
    use windows::Win32::UI::HiDpi::{
        AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        GetThreadDpiAwarenessContext,
    };
    unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool()
    }
}

pub fn configure_tool_window(window: &winit::window::Window) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    let hwnd = native_handle(window).ok_or("无法取得 Slint HWND")?;
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (old | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize),
        );
    }
    if !is_tool_window(window) {
        return Err("应用工具窗口样式失败".into());
    }
    Ok(())
}

pub fn configure_owned_tool_window(
    window: &winit::window::Window,
    owner: Option<HWND>,
) -> Result<(), String> {
    use windows::Win32::{
        Foundation::{ERROR_SUCCESS, GetLastError, SetLastError},
        UI::WindowsAndMessaging::{GWLP_HWNDPARENT, SetWindowLongPtrW},
    };
    configure_tool_window(window)?;
    if let Some(owner) = owner {
        let hwnd = native_handle(window).ok_or("无法读取菜单 HWND")?;
        unsafe {
            SetLastError(ERROR_SUCCESS);
            let old = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize);
            if old == 0 && GetLastError() != ERROR_SUCCESS {
                return Err("设置菜单所属窗口失败".into());
            }
        }
    }
    Ok(())
}
pub fn backdrop_frame(
    window: &winit::window::Window,
    key: usize,
) -> Option<crate::backdrop::Frame> {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
    let hwnd = native_handle(window)?;
    if unsafe { IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() } {
        return None;
    }
    let position = window.inner_position().ok()?;
    let size = window.inner_size();
    if size.width == 0 || size.height == 0 {
        return None;
    }
    Some(crate::backdrop::Frame {
        key,
        hwnd,
        rect: RectI32::from_xywh(
            position.x,
            position.y,
            size.width as i32,
            size.height as i32,
        ),
        dpi: (window.scale_factor() * 96.0).round() as u32,
        surface: RectI32::from_xywh(0, 0, size.width as i32, size.height as i32),
        region: None,
        topmost: is_topmost(window),
    })
}

pub fn open_file(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("演示条目没有文件路径".into());
    }
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        Err("Windows 无法打开该文件".into())
    } else {
        Ok(())
    }
}

pub fn cursor_position() -> Option<(i32, i32)> {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetPhysicalCursorPos};
    let mut point = POINT::default();
    unsafe { GetPhysicalCursorPos(&mut point) }
        .ok()
        .map(|_| (point.x, point.y))
}

pub fn show_error(message: &str) {
    let wide: Vec<_> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            w!("DesktopBox Slint 预览"),
            MB_OK | MB_ICONERROR,
        );
    }
}
