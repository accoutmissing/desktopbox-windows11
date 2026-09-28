//! Normal, activating modal dialogs. Never inherit the desktop host's NOACTIVATE
//! style: the native EDIT control owns IME, caret, selection and text rendering.
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, WPARAM},
        Graphics::Dwm::{
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DwmSetWindowAttribute,
        },
        Graphics::Gdi::{
            CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
            DeleteObject, GetStockObject, HBRUSH, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
            SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
        },
        System::SystemServices::SS_RIGHT,
        UI::{
            Controls::{
                ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, SetWindowTheme,
                TBM_SETPOS, TBM_SETRANGEMAX, TBM_SETRANGEMIN, TBS_AUTOTICKS, TRACKBAR_CLASSW,
            },
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};
use windows_core::BOOL;

const SLIDER_ID: i32 = 100;
const SLIDER_VALUE_ID: i32 = 101;
const SLIDER_DESCRIPTION_ID: i32 = 103;
const SLIDER_LOW_LABEL_ID: i32 = 104;
const SLIDER_HIGH_LABEL_ID: i32 = 105;
const TBM_GETPOS: u32 = WM_USER;
const DIALOG_BACKGROUND: COLORREF = COLORREF(0x0020_2020);
const DIALOG_TEXT: COLORREF = COLORREF(0x00f5_f5f5);
const DIALOG_SECONDARY_TEXT: COLORREF = COLORREF(0x00c2_c2c2);

#[repr(C, align(4))]
struct EmptyTemplate([u16; 12]);
thread_local! { static MODAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub fn active() -> bool {
    MODAL.with(|v| v.get())
}
pub struct ModalGuard(bool);
impl ModalGuard {
    pub fn enter() -> Self {
        Self(MODAL.with(|v| v.replace(true)))
    }
}
impl Drop for ModalGuard {
    fn drop(&mut self) {
        MODAL.with(|v| v.set(self.0));
    }
}

struct InputState {
    title: Vec<u16>,
    text: Vec<u16>,
    result: Option<String>,
    font: Option<HFONT>,
}

struct SliderState {
    title: Vec<u16>,
    initial: i32,
    current: i32,
    minimum: i32,
    maximum: i32,
    result: Option<i32>,
    font: Option<HFONT>,
    title_font: Option<HFONT>,
    background_brush: Option<HBRUSH>,
    preview_context: *mut std::ffi::c_void,
    preview: unsafe fn(*mut std::ffi::c_void, i32),
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub fn input(owner: HWND, title: &str, initial: &str) -> Option<String> {
    let _modal = ModalGuard::enter();
    let style = (WS_POPUP | WS_CAPTION | WS_SYSMENU).0 | DS_MODALFRAME as u32 | DS_CENTER as u32;
    let template = EmptyTemplate([
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        260,
        90,
        0,
        0,
        0,
    ]);
    let mut state = InputState {
        title: wide(title),
        text: wide(initial),
        result: None,
        font: None,
    };
    unsafe {
        DialogBoxIndirectParamW(
            None,
            template.0.as_ptr().cast(),
            Some(owner),
            Some(input_proc),
            LPARAM((&mut state as *mut InputState) as isize),
        );
    }
    if let Some(font) = state.font {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    state.result
}

/// Opens a normal activating slider dialog and previews every position change.
/// Cancelling restores the original value before returning.
pub fn slider<F>(
    owner: HWND,
    title: &str,
    initial: i32,
    minimum: i32,
    maximum: i32,
    mut preview: F,
) -> Option<i32>
where
    F: FnMut(i32),
{
    unsafe fn invoke<F: FnMut(i32)>(context: *mut std::ffi::c_void, value: i32) {
        unsafe { (&mut *(context as *mut F))(value) };
    }

    let _modal = ModalGuard::enter();
    let controls = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    };
    unsafe {
        let _ = InitCommonControlsEx(&controls);
    }
    let style = (WS_POPUP | WS_CAPTION | WS_SYSMENU).0 | DS_MODALFRAME as u32 | DS_CENTER as u32;
    let template = EmptyTemplate([
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        300,
        125,
        0,
        0,
        0,
    ]);
    let minimum = minimum.min(maximum);
    let maximum = maximum.max(minimum);
    let initial = initial.clamp(minimum, maximum);
    let mut state = SliderState {
        title: wide(title),
        initial,
        current: initial,
        minimum,
        maximum,
        result: None,
        font: None,
        title_font: None,
        background_brush: None,
        preview_context: (&mut preview as *mut F).cast(),
        preview: invoke::<F>,
    };
    unsafe {
        DialogBoxIndirectParamW(
            None,
            template.0.as_ptr().cast(),
            Some(owner),
            Some(slider_proc),
            LPARAM((&mut state as *mut SliderState) as isize),
        );
    }
    if let Some(font) = state.font {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    if let Some(font) = state.title_font {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    if let Some(brush) = state.background_brush {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }
    state.result
}

pub fn confirm(owner: HWND, message: &str) -> bool {
    let _modal = ModalGuard::enter();
    unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(wide(message).as_ptr()),
            w!("DesktopBox"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    }
}
pub fn inform(owner: HWND, message: &str) {
    let _modal = ModalGuard::enter();
    unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(wide(message).as_ptr()),
            w!("DesktopBox"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

unsafe extern "system" fn input_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if message == WM_INITDIALOG {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
            let state = &mut *(lp.0 as *mut InputState);
            let _ = SetWindowTextW(hwnd, PCWSTR(state.title.as_ptr()));
            let dpi = GetDpiForWindow(hwnd).max(96);
            let p = |v: i32| (v as i64 * dpi as i64 / 96) as i32;
            let font = CreateFontW(
                -p(13),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            if !font.is_invalid() {
                state.font = Some(font);
            }
            let _ = SetWindowPos(hwnd, None, 0, 0, p(420), p(164), SWP_NOMOVE | SWP_NOZORDER);
            let child = |class: PCWSTR,
                         title: PCWSTR,
                         style: WINDOW_STYLE,
                         id: usize,
                         x,
                         y,
                         width,
                         height| {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    class,
                    title,
                    WS_CHILD | WS_VISIBLE | style,
                    p(x),
                    p(y),
                    p(width),
                    p(height),
                    Some(hwnd),
                    Some(HMENU(id as *mut _)),
                    None,
                    None,
                )
            };
            let edit = child(
                w!("EDIT"),
                PCWSTR(state.text.as_ptr()),
                WS_TABSTOP | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                100,
                16,
                18,
                370,
                30,
            );
            let ok = child(
                w!("BUTTON"),
                w!("确定"),
                WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                1,
                214,
                68,
                80,
                30,
            );
            let cancel = child(w!("BUTTON"), w!("取消"), WS_TABSTOP, 2, 306, 68, 80, 30);
            for control in [edit.as_ref(), ok.as_ref(), cancel.as_ref()]
                .into_iter()
                .flatten()
            {
                SendMessageW(
                    *control,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            let _ = SetForegroundWindow(hwnd);
            if let Ok(edit) = edit {
                let _ = SetFocus(Some(edit));
                SendMessageW(
                    edit,
                    0x00B1, /* EM_SETSEL */
                    Some(WPARAM(0)),
                    Some(LPARAM(-1)),
                );
            }
        }
        return 0; // we explicitly assigned keyboard focus
    }
    match message {
        WM_COMMAND if wp.0 & 0xffff == 1 => {
            let state =
                unsafe { &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut InputState) };
            let mut buffer = [0u16; 1024];
            let count = unsafe { GetDlgItemTextW(hwnd, 100, &mut buffer) } as usize;
            let name = String::from_utf16_lossy(&buffer[..count]).trim().to_owned();
            if name.is_empty() {
                return 1;
            }
            state.result = Some(name);
            let _ = unsafe { EndDialog(hwnd, 1) };
            1
        }
        WM_COMMAND if wp.0 & 0xffff == 2 => {
            let _ = unsafe { EndDialog(hwnd, 0) };
            1
        }
        WM_CLOSE => {
            let _ = unsafe { EndDialog(hwnd, 0) };
            1
        }
        WM_CTLCOLOREDIT => {
            // A stock white brush and explicit black text avoid inheriting an
            // invisible foreground from the translucent desktop window.
            unsafe {
                SetTextColor(HDC(wp.0 as *mut _), COLORREF(0));
                SetBkColor(HDC(wp.0 as *mut _), COLORREF(0x00ffffff));
                GetStockObject(windows::Win32::Graphics::Gdi::WHITE_BRUSH).0 as isize
            }
        }
        _ => 0,
    }
}

unsafe extern "system" fn slider_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if message == WM_INITDIALOG {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
            let state = &mut *(lp.0 as *mut SliderState);
            let _ = SetWindowTextW(hwnd, PCWSTR(state.title.as_ptr()));
            let dark_mode = BOOL(1);
            let corners = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_mode as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corners as *const _ as *const std::ffi::c_void,
                std::mem::size_of_val(&corners) as u32,
            );
            let dpi = GetDpiForWindow(hwnd).max(96);
            let p = |value: i32| (value as i64 * dpi as i64 / 96) as i32;
            let font = CreateFontW(
                -p(11),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI Variable Text"),
            );
            if !font.is_invalid() {
                state.font = Some(font);
            }
            let title_font = CreateFontW(
                -p(15),
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI Variable Display"),
            );
            if !title_font.is_invalid() {
                state.title_font = Some(title_font);
            }
            let background_brush = CreateSolidBrush(DIALOG_BACKGROUND);
            if !background_brush.is_invalid() {
                state.background_brush = Some(background_brush);
            }
            let _ = SetWindowTheme(hwnd, w!("DarkMode_Explorer"), PCWSTR::null());
            let _ = SetWindowPos(hwnd, None, 0, 0, p(500), p(260), SWP_NOMOVE | SWP_NOZORDER);
            let child = |class: PCWSTR,
                         title: PCWSTR,
                         style: WINDOW_STYLE,
                         id: usize,
                         x,
                         y,
                         width,
                         height| {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    class,
                    title,
                    WS_CHILD | WS_VISIBLE | style,
                    p(x),
                    p(y),
                    p(width),
                    p(height),
                    Some(hwnd),
                    Some(HMENU(id as *mut _)),
                    None,
                    None,
                )
            };
            let caption = child(
                w!("STATIC"),
                w!("背景模糊强度"),
                WINDOW_STYLE::default(),
                102,
                24,
                20,
                330,
                30,
            );
            let value_text = wide(&format!("{}", state.initial));
            let value = child(
                w!("STATIC"),
                PCWSTR(value_text.as_ptr()),
                WINDOW_STYLE(SS_RIGHT.0),
                SLIDER_VALUE_ID as usize,
                408,
                22,
                48,
                28,
            );
            let description = child(
                w!("STATIC"),
                w!("拖动滑块即可实时预览，数值越大背景越柔和。"),
                WINDOW_STYLE::default(),
                SLIDER_DESCRIPTION_ID as usize,
                24,
                52,
                432,
                22,
            );
            let track = child(
                TRACKBAR_CLASSW,
                PCWSTR::null(),
                WS_TABSTOP | WINDOW_STYLE(TBS_AUTOTICKS),
                SLIDER_ID as usize,
                18,
                78,
                444,
                40,
            );
            let low_label = child(
                w!("STATIC"),
                w!("较清晰"),
                WINDOW_STYLE::default(),
                SLIDER_LOW_LABEL_ID as usize,
                24,
                116,
                120,
                20,
            );
            let high_label = child(
                w!("STATIC"),
                w!("较模糊"),
                WINDOW_STYLE(SS_RIGHT.0),
                SLIDER_HIGH_LABEL_ID as usize,
                336,
                116,
                120,
                20,
            );
            let ok = child(
                w!("BUTTON"),
                w!("确定"),
                WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                1,
                276,
                162,
                88,
                32,
            );
            let cancel = child(w!("BUTTON"), w!("取消"), WS_TABSTOP, 2, 372, 162, 88, 32);
            for control in [
                caption.as_ref(),
                value.as_ref(),
                description.as_ref(),
                track.as_ref(),
                low_label.as_ref(),
                high_label.as_ref(),
                ok.as_ref(),
                cancel.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                SendMessageW(
                    *control,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            if let Ok(caption) = caption {
                SendMessageW(
                    caption,
                    WM_SETFONT,
                    Some(WPARAM(title_font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            if let Ok(track) = track {
                let _ = SetWindowTheme(track, w!("DarkMode_Explorer"), PCWSTR::null());
                SendMessageW(
                    track,
                    TBM_SETRANGEMIN,
                    Some(WPARAM(1)),
                    Some(LPARAM(state.minimum as isize)),
                );
                SendMessageW(
                    track,
                    TBM_SETRANGEMAX,
                    Some(WPARAM(1)),
                    Some(LPARAM(state.maximum as isize)),
                );
                SendMessageW(
                    track,
                    TBM_SETPOS,
                    Some(WPARAM(1)),
                    Some(LPARAM(state.initial as isize)),
                );
                let _ = SetFocus(Some(track));
            }
            for button in [ok, cancel].into_iter().flatten() {
                let _ = SetWindowTheme(button, w!("DarkMode_Explorer"), PCWSTR::null());
            }
            let _ = SetForegroundWindow(hwnd);
        }
        return 0;
    }
    let state_pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SliderState };
    if state_pointer.is_null() {
        return 0;
    }
    match message {
        WM_HSCROLL => {
            let state = unsafe { &mut *state_pointer };
            if let Ok(track) = unsafe { GetDlgItem(Some(hwnd), SLIDER_ID) } {
                let position = unsafe { SendMessageW(track, TBM_GETPOS, None, None) }.0 as i32;
                let position = position.clamp(state.minimum, state.maximum);
                if position != state.current {
                    state.current = position;
                    let value = wide(&position.to_string());
                    let _ =
                        unsafe { SetDlgItemTextW(hwnd, SLIDER_VALUE_ID, PCWSTR(value.as_ptr())) };
                    unsafe { (state.preview)(state.preview_context, position) };
                }
            }
            1
        }
        WM_COMMAND if wp.0 & 0xffff == 1 => {
            let state = unsafe { &mut *state_pointer };
            state.result = Some(state.current);
            let _ = unsafe { EndDialog(hwnd, 1) };
            1
        }
        WM_COMMAND if wp.0 & 0xffff == 2 => {
            let state = unsafe { &mut *state_pointer };
            if state.current != state.initial {
                unsafe { (state.preview)(state.preview_context, state.initial) };
            }
            let _ = unsafe { EndDialog(hwnd, 0) };
            1
        }
        WM_CLOSE => {
            let state = unsafe { &mut *state_pointer };
            if state.current != state.initial {
                unsafe { (state.preview)(state.preview_context, state.initial) };
            }
            let _ = unsafe { EndDialog(hwnd, 0) };
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORDLG => {
            let state = unsafe { &mut *state_pointer };
            let Some(brush) = state.background_brush else {
                return 0;
            };
            let dc = HDC(wp.0 as *mut _);
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                let control_id = if message == WM_CTLCOLORSTATIC {
                    GetDlgCtrlID(HWND(lp.0 as *mut _))
                } else {
                    0
                };
                SetTextColor(
                    dc,
                    if [
                        SLIDER_DESCRIPTION_ID,
                        SLIDER_LOW_LABEL_ID,
                        SLIDER_HIGH_LABEL_ID,
                    ]
                    .contains(&control_id)
                    {
                        DIALOG_SECONDARY_TEXT
                    } else {
                        DIALOG_TEXT
                    },
                );
            }
            brush.0 as isize
        }
        _ => 0,
    }
}
