#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{ffi::c_void, mem::size_of, sync::Mutex};
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    System::DispatcherQueueController,
    UI::{
        Color,
        Composition::{
            CompositionBackdropBrush, CompositionBrush, CompositionEffectBrush,
            CompositionEffectFactory, CompositionEffectSourceParameter, CompositionGeometricClip,
            CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
            Desktop::DesktopWindowTarget, SpriteVisual,
        },
    },
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Direct2D::CLSID_D2D1GaussianBlur,
            Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::{
                Composition::ICompositorDesktopInterop,
                CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
                Graphics::Direct2D::{
                    GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
                    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
                },
                RO_INIT_SINGLETHREADED, RoInitialize,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, GWLP_USERDATA, GetClientRect, GetCursorPos, GetMessageW,
                GetWindowLongPtrW, GetWindowRect, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, MSG,
                PostQuitMessage, RegisterClassExW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
                SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
                WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP,
                WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCCREATE, WM_RBUTTONUP, WM_SIZE, WNDCLASSEXW,
                WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
};
use windows_core::{BOOL, Error, GUID, HRESULT, HSTRING, Interface, PCWSTR, Result, w};
use windows_numerics::{Vector2, Vector3};

const WINDOW_CLASS: PCWSTR = w!("DesktopBox.AcrylicProbe");
const DEFAULT_WIDTH: i32 = 520;
const DEFAULT_HEIGHT: i32 = 380;
const CORNER_RADIUS: f32 = 18.0;
const BLUR_AMOUNT: f32 = 24.0;
const E_INVALIDARG_HR: HRESULT = HRESULT(0x80070057u32 as i32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BackdropMode {
    Host,
    Local,
    Solid,
}

impl BackdropMode {
    fn from_args() -> Self {
        for argument in std::env::args().skip(1) {
            match argument.as_str() {
                "--backdrop" => return Self::Local,
                "--solid" => return Self::Solid,
                "--host" => return Self::Host,
                _ => {}
            }
        }
        Self::Host
    }

    fn next(self) -> Self {
        match self {
            Self::Host => Self::Local,
            Self::Local => Self::Solid,
            Self::Solid => Self::Host,
        }
    }

    fn status_color(self) -> Color {
        match self {
            Self::Host => color(255, 67, 197, 255),
            Self::Local => color(255, 72, 214, 151),
            Self::Solid => color(255, 255, 166, 64),
        }
    }
}

#[windows_core::implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: Mutex<HSTRING>,
    source: IGraphicsEffectSource,
    blur_amount: f32,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self
            .name
            .lock()
            .expect("effect name mutex poisoned")
            .clone())
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().expect("effect name mutex poisoned") = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        let property = unsafe { name.to_string()? };
        let property_index = match property.as_str() {
            "BlurAmount" => 0,
            "Optimization" => 1,
            "BorderMode" => 2,
            _ => return Err(Error::from_hresult(E_INVALIDARG_HR)),
        };
        unsafe {
            index.write(property_index);
            mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        let value = match index {
            0 => PropertyValue::CreateSingle(self.blur_amount)?,
            // Speed optimization and hard border avoid sampling transparent pixels
            // outside the clipped probe while keeping this experiment inexpensive.
            1 => PropertyValue::CreateUInt32(0)?,
            2 => PropertyValue::CreateUInt32(1)?,
            _ => return Err(Error::from_hresult(E_INVALIDARG_HR)),
        };
        value.cast()
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(Error::from_hresult(E_INVALIDARG_HR))
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

struct EffectResources {
    _factory: CompositionEffectFactory,
    host: CompositionEffectBrush,
    local: CompositionEffectBrush,
    solid: CompositionBrush,
}

struct ProbeState {
    _dispatcher: DispatcherQueueController,
    _compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    inner: ContainerVisual,
    background: SpriteVisual,
    tint: SpriteVisual,
    header: SpriteVisual,
    status: SpriteVisual,
    outer_clip_geometry: CompositionRoundedRectangleGeometry,
    inner_clip_geometry: CompositionRoundedRectangleGeometry,
    effects: EffectResources,
    mode: BackdropMode,
    drag_anchor: Option<(POINT, RECT)>,
}

impl ProbeState {
    unsafe fn new(hwnd: HWND, mode: BackdropMode) -> Result<Box<Self>> {
        unsafe {
            let enabled = BOOL(1);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &enabled as *const _ as *const c_void,
                size_of::<BOOL>() as u32,
            )?;
        }

        let dispatcher = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, true)? };
        let root = compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;

        let outer_border = compositor.CreateSpriteVisual()?;
        outer_border.SetBrush(&compositor.CreateColorBrushWithColor(color(58, 255, 255, 255))?)?;
        root.Children()?.InsertAtTop(&outer_border)?;

        let inner = compositor.CreateContainerVisual()?;
        inner.SetOffset(Vector3 {
            X: 1.0,
            Y: 1.0,
            Z: 0.0,
        })?;
        root.Children()?.InsertAtTop(&inner)?;

        let background = compositor.CreateSpriteVisual()?;
        inner.Children()?.InsertAtTop(&background)?;

        let tint = compositor.CreateSpriteVisual()?;
        tint.SetBrush(&compositor.CreateColorBrushWithColor(color(150, 16, 25, 39))?)?;
        inner.Children()?.InsertAtTop(&tint)?;

        let header = compositor.CreateSpriteVisual()?;
        header.SetBrush(&compositor.CreateColorBrushWithColor(color(46, 218, 231, 255))?)?;
        inner.Children()?.InsertAtTop(&header)?;

        for row in 0..2 {
            for column in 0..3 {
                let tile = compositor.CreateSpriteVisual()?;
                tile.SetOffset(Vector3 {
                    X: 36.0 + column as f32 * 150.0,
                    Y: 105.0 + row as f32 * 112.0,
                    Z: 0.0,
                })?;
                tile.SetSize(Vector2 { X: 112.0, Y: 84.0 })?;
                tile.SetBrush(&compositor.CreateColorBrushWithColor(color(30, 130, 201, 255))?)?;
                tile.SetClip(&rounded_clip(&compositor, 112.0, 84.0, 12.0)?)?;
                inner.Children()?.InsertAtTop(&tile)?;
            }
        }

        let status = compositor.CreateSpriteVisual()?;
        status.SetOffset(Vector3 {
            X: 24.0,
            Y: 27.0,
            Z: 0.0,
        })?;
        status.SetSize(Vector2 { X: 12.0, Y: 12.0 })?;
        status.SetClip(&rounded_clip(&compositor, 12.0, 12.0, 6.0)?)?;
        inner.Children()?.InsertAtTop(&status)?;

        let effects = create_effects(&compositor)?;
        let outer_clip_geometry = compositor.CreateRoundedRectangleGeometry()?;
        outer_clip_geometry.SetCornerRadius(Vector2 {
            X: CORNER_RADIUS,
            Y: CORNER_RADIUS,
        })?;
        let outer_clip = compositor.CreateGeometricClipWithGeometry(&outer_clip_geometry)?;
        root.SetClip(&outer_clip)?;

        let inner_clip_geometry = compositor.CreateRoundedRectangleGeometry()?;
        inner_clip_geometry.SetCornerRadius(Vector2 {
            X: CORNER_RADIUS - 1.0,
            Y: CORNER_RADIUS - 1.0,
        })?;
        let inner_clip = compositor.CreateGeometricClipWithGeometry(&inner_clip_geometry)?;
        inner.SetClip(&inner_clip)?;

        let mut state = Box::new(Self {
            _dispatcher: dispatcher,
            _compositor: compositor,
            _target: target,
            root,
            inner,
            background,
            tint,
            header,
            status,
            outer_clip_geometry,
            inner_clip_geometry,
            effects,
            mode,
            drag_anchor: None,
        });
        state.resize(hwnd)?;
        state.apply_mode()?;
        Ok(state)
    }

    fn apply_mode(&mut self) -> Result<()> {
        let brush = match self.mode {
            BackdropMode::Host => self.effects.host.cast::<CompositionBrush>()?,
            BackdropMode::Local => self.effects.local.cast::<CompositionBrush>()?,
            BackdropMode::Solid => self.effects.solid.clone(),
        };
        self.background.SetBrush(&brush)?;
        self.status.SetBrush(
            &self
                ._compositor
                .CreateColorBrushWithColor(self.mode.status_color())?,
        )?;
        Ok(())
    }

    fn cycle_mode(&mut self) -> Result<()> {
        self.mode = self.mode.next();
        self.apply_mode()
    }

    fn resize(&mut self, hwnd: HWND) -> Result<()> {
        let mut client = RECT::default();
        unsafe { GetClientRect(hwnd, &mut client)? };
        let width = (client.right - client.left).max(2) as f32;
        let height = (client.bottom - client.top).max(2) as f32;
        let inner_width = (width - 2.0).max(1.0);
        let inner_height = (height - 2.0).max(1.0);

        self.root.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.inner.SetSize(Vector2 {
            X: inner_width,
            Y: inner_height,
        })?;
        self.background.SetSize(Vector2 {
            X: inner_width,
            Y: inner_height,
        })?;
        self.tint.SetSize(Vector2 {
            X: inner_width,
            Y: inner_height,
        })?;
        self.header.SetSize(Vector2 {
            X: inner_width,
            Y: 66.0_f32.min(inner_height),
        })?;
        self.outer_clip_geometry.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.inner_clip_geometry.SetSize(Vector2 {
            X: inner_width,
            Y: inner_height,
        })?;
        Ok(())
    }
}

fn create_effects(compositor: &Compositor) -> Result<EffectResources> {
    let parameter_name = HSTRING::from("Backdrop");
    let parameter = CompositionEffectSourceParameter::Create(&parameter_name)?;
    let effect_source: IGraphicsEffectSource = parameter.cast()?;
    let effect: IGraphicsEffect = GaussianBlurEffect {
        name: Mutex::new(HSTRING::from("DesktopBoxProbeBlur")),
        source: effect_source,
        blur_amount: BLUR_AMOUNT,
    }
    .into();

    let factory = compositor.CreateEffectFactory(&effect)?;
    let host_source = compositor.CreateHostBackdropBrush()?;
    let local_source = compositor.CreateBackdropBrush()?;
    let host = bind_effect_brush(&factory, &parameter_name, &host_source)?;
    let local = bind_effect_brush(&factory, &parameter_name, &local_source)?;
    let solid = compositor
        .CreateColorBrushWithColor(color(255, 27, 38, 54))?
        .cast()?;
    Ok(EffectResources {
        _factory: factory,
        host,
        local,
        solid,
    })
}

fn bind_effect_brush(
    factory: &CompositionEffectFactory,
    parameter_name: &HSTRING,
    source: &CompositionBackdropBrush,
) -> Result<CompositionEffectBrush> {
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(parameter_name, source)?;
    Ok(brush)
}

fn rounded_clip(
    compositor: &Compositor,
    width: f32,
    height: f32,
    radius: f32,
) -> Result<CompositionGeometricClip> {
    let geometry = compositor.CreateRoundedRectangleGeometry()?;
    geometry.SetSize(Vector2 {
        X: width,
        Y: height,
    })?;
    geometry.SetCornerRadius(Vector2 {
        X: radius,
        Y: radius,
    })?;
    compositor.CreateGeometricClipWithGeometry(&geometry)
}

const fn color(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

fn main() {
    if let Err(error) = unsafe { run() } {
        show_error(&format!("DesktopBox Acrylic Probe 启动失败：\n{error}"));
    }
}

unsafe fn run() -> Result<()> {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };

    let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
    unsafe { register_window_class(instance)? };
    let mode = BackdropMode::from_args();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW,
            WINDOW_CLASS,
            w!("DesktopBox Acrylic Probe"),
            WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            120,
            120,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            None,
            None,
            Some(instance),
            None,
        )?
    };

    let state = unsafe { ProbeState::new(hwnd, mode)? };
    let state_ptr = Box::into_raw(state);
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };

    let mut message = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 == -1 {
            unsafe { drop(Box::from_raw(state_ptr)) };
            return Err(Error::from_thread());
        }
        if status.0 == 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    unsafe { drop(Box::from_raw(state_ptr)) };
    Ok(())
}

unsafe fn register_window_class(instance: HINSTANCE) -> Result<()> {
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: Default::default(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: WINDOW_CLASS,
        hIconSm: Default::default(),
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(Error::from_thread());
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    _wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if !create.lpCreateParams.is_null() {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize) };
        }
        return LRESULT(1);
    }

    let state_pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ProbeState };
    let state = unsafe { state_pointer.as_mut() };
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_LBUTTONDOWN => {
            if let Some(state) = state {
                let mut cursor = POINT::default();
                let mut bounds = RECT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok()
                    && unsafe { GetWindowRect(hwnd, &mut bounds) }.is_ok()
                {
                    state.drag_anchor = Some((cursor, bounds));
                    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd) };
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if let Some((anchor, bounds)) = state.as_ref().and_then(|s| s.drag_anchor) {
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    let x = bounds.left + cursor.x - anchor.x;
                    let y = bounds.top + cursor.y - anchor.y;
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        )
                    };
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if let Some(state) = state {
                state.drag_anchor = None;
            }
            let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture() };
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            if let Some(state) = state {
                let _ = state.cycle_mode();
            }
            return LRESULT(0);
        }
        WM_MBUTTONUP => {
            let _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        WM_SIZE => {
            if let Some(state) = state {
                let _ = state.resize(hwnd);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, message, WPARAM(0), lparam) }
}

fn show_error(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let title = HSTRING::from("DesktopBox Acrylic Probe");
    let body = HSTRING::from(message);
    unsafe {
        let _ = MessageBoxW(None, &body, &title, MB_OK | MB_ICONERROR);
    }
}
