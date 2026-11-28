//! Experimental low-overhead live acrylic layer.
//!
//! The existing DirectComposition HWND remains the input/content owner. A
//! click-through WUC HWND sits immediately below it and only renders rounded
//! HostBackdrop visuals. This keeps the parity UI intact while the new path is
//! measured before a complete compositor migration.

#[cfg(feature = "windows-platform")]
use super::desktop_host;
use crate::geometry::RectI32;
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    mem::size_of,
    sync::Mutex,
};
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    System::DispatcherQueueController,
    UI::Composition::{
        CompositionEffectBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
        CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
        },
        Graphics::{
            Direct2D::CLSID_D2D1GaussianBlur,
            Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
            Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, RGN_OR, SetWindowRgn},
        },
        System::WinRT::{
            Composition::ICompositorDesktopInterop,
            CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
            Graphics::Direct2D::{
                GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
                IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
            },
            RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
        },
        UI::WindowsAndMessaging::{
            CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, HTTRANSPARENT,
            IDC_ARROW, LoadCursorW, MA_NOACTIVATE, RegisterClassExW,
            SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
            ShowWindow, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW,
            WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};
use windows_collections::IIterable;
use windows_core::{BOOL, Error, GUID, HRESULT, HSTRING, Interface, PCWSTR, Result, w};
use windows_numerics::{Vector2, Vector3};

const WINDOW_CLASS: PCWSTR = w!("DesktopBox.Native.LiveBackdrop");
pub const DEFAULT_BLUR_AMOUNT: f32 = 24.0;
pub const MIN_BLUR_AMOUNT: f32 = 0.0;
pub const MAX_BLUR_AMOUNT: f32 = 96.0;
const BLUR_EFFECT_NAME: &str = "Blur";
const BLUR_PROPERTY_NAME: &str = "Blur.BlurAmount";
const CORNER_RADIUS_DIP: f32 = 16.0;
const E_INVALIDARG_HR: HRESULT = HRESULT(0x80070057u32 as i32);

struct WinRtGuard;

impl WinRtGuard {
    fn new() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        Ok(Self)
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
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
            // Speed optimization avoids DWM HostBackdrop frame flicker under animated OpenGL overlays.
            // Hard border avoids transparent sampling at the geometric clip.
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

/// One process-wide WUC compositor/effect factory. All monitor hosts reuse it.
pub struct LiveBackdropRuntime {
    compositor: Compositor,
    factory: CompositionEffectFactory,
    parameter_name: HSTRING,
    _dispatcher: DispatcherQueueController,
    // COM objects above must be released before the apartment guard.
    _winrt: WinRtGuard,
}

impl LiveBackdropRuntime {
    /// # Safety
    /// Call on the UI thread and keep the runtime/hosts on that same thread.
    pub unsafe fn new(instance: HINSTANCE) -> Result<Self> {
        unsafe { register_window_class(instance)? };
        let winrt = WinRtGuard::new()?;
        let dispatcher = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let compositor = Compositor::new()?;
        let parameter_name = HSTRING::from("Backdrop");
        let parameter = CompositionEffectSourceParameter::Create(&parameter_name)?;
        let source: IGraphicsEffectSource = parameter.cast()?;
        let effect: IGraphicsEffect = GaussianBlurEffect {
            name: Mutex::new(HSTRING::from(BLUR_EFFECT_NAME)),
            source,
            blur_amount: DEFAULT_BLUR_AMOUNT,
        }
        .into();
        let animatable = IIterable::<HSTRING>::from(vec![HSTRING::from(BLUR_PROPERTY_NAME)]);
        let factory = compositor.CreateEffectFactoryWithProperties(&effect, &animatable)?;
        Ok(Self {
            _winrt: winrt,
            _dispatcher: dispatcher,
            compositor,
            factory,
            parameter_name,
        })
    }

    /// # Safety
    /// All handles must be valid and owned/used on this runtime's UI thread.
    pub unsafe fn create_host(
        &self,
        instance: HINSTANCE,
        monitor: RectI32,
        content_hwnd: HWND,
        dpi: u32,
        blur_amount: f32,
    ) -> Result<LiveBackdropHost> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                WINDOW_CLASS,
                w!("DesktopBox Live Backdrop"),
                WS_POPUP | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                monitor.left,
                monitor.top,
                monitor.width(),
                monitor.height(),
                None,
                None,
                Some(instance),
                None,
            )?
        };
        let creation = (|| -> Result<LiveBackdropHost> {
            let enabled = BOOL(1);
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &enabled as *const _ as *const c_void,
                    size_of::<BOOL>() as u32,
                )?;
            }
            let interop: ICompositorDesktopInterop = self.compositor.cast()?;
            let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, true)? };
            let root = self.compositor.CreateContainerVisual()?;
            root.SetSize(Vector2 {
                X: monitor.width() as f32,
                Y: monitor.height() as f32,
            })?;
            target.SetRoot(&root)?;

            let source = self.compositor.CreateHostBackdropBrush()?;
            let brush = self.factory.CreateBrush()?;
            brush.SetSourceParameter(&self.parameter_name, &source)?;
            let blur_property = HSTRING::from(BLUR_PROPERTY_NAME);
            brush.Properties()?.InsertScalar(
                &blur_property,
                blur_amount.clamp(MIN_BLUR_AMOUNT, MAX_BLUR_AMOUNT),
            )?;
            let host = LiveBackdropHost {
                hwnd,
                _target: target,
                root,
                brush,
                blur_property,
                compositor: self.compositor.clone(),
                visuals: HashMap::new(),
                dpi,
            };
            // The standalone Slint bridge installs geometry and the Z-order
            // band before its first show. Don't expose an empty visual tree.
            #[cfg(feature = "windows-platform")]
            unsafe { host.show_behind(content_hwnd, true)? };
            #[cfg(not(feature = "windows-platform"))]
            let _ = content_hwnd;
            Ok(host)
        })();
        if creation.is_err() {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        creation
    }
}

struct LiveBoxVisual {
    container: ContainerVisual,
    background: SpriteVisual,
    clip_geometry: CompositionRoundedRectangleGeometry,
    rect: RectI32,
    dpi: u32,
}

pub struct LiveBackdropHost {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    brush: CompositionEffectBrush,
    blur_property: HSTRING,
    compositor: Compositor,
    visuals: HashMap<String, LiveBoxVisual>,
    dpi: u32,
}

impl LiveBackdropHost {
    pub fn is_window(&self) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(self.hwnd)).as_bool() }
    }

    #[cfg(all(debug_assertions, feature = "windows-platform"))]
    pub(super) fn owner(&self) -> HWND {
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetParent(self.hwnd).ok() }
            .unwrap_or_default()
    }

    #[cfg(feature = "windows-platform")]
    pub(super) unsafe fn set_desktop_owner(&self, owner: HWND, bounds: RectI32) -> Result<()> {
        unsafe { desktop_host::set_owner(self.hwnd, owner, bounds) }
    }

    pub fn sync_boxes<'a>(
        &mut self,
        boxes: impl IntoIterator<Item = (&'a str, RectI32)>,
    ) -> Result<()> {
        self.sync_visuals(boxes, true)
    }

    /// Standalone non-interactive backdrop: the target stays inside its home
    /// display and the compositor clips translated visuals to that target.
    /// Do not resize/reclip the HWND each animation frame. Both HWNDs must
    /// receive their settled activation-strip region separately: disabled and
    /// HTTRANSPARENT windows are not general cross-process click-through.
    #[cfg(feature = "native-backdrop")]
    pub fn sync_surface(&mut self, surface: RectI32) -> Result<()> {
        self.sync_visuals([("surface", surface)], false)
    }

    /// Standalone host region, in physical window-local coordinates. Call only
    /// when entering/leaving a transition or settling at an edge, not each tick.
    /// None restores the complete drawable without resizing the GPU target.
    #[cfg(feature = "native-backdrop")]
    pub fn set_surface_region(&self, region: Option<RectI32>) -> Result<()> {
        if let Some(region) = region {
            unsafe { self.sync_window_region([region]) }
        } else if unsafe { SetWindowRgn(self.hwnd, None, false) } == 0 {
            Err(Error::from_thread())
        } else {
            Ok(())
        }
    }

    fn sync_visuals<'a>(
        &mut self,
        boxes: impl IntoIterator<Item = (&'a str, RectI32)>,
        update_region: bool,
    ) -> Result<()> {
        let boxes: Vec<_> = boxes.into_iter().collect();
        let live_ids: HashSet<_> = boxes.iter().map(|(id, _)| *id).collect();
        let removed: Vec<_> = self
            .visuals
            .keys()
            .filter(|id| !live_ids.contains(id.as_str()))
            .cloned()
            .collect();
        for id in removed {
            if let Some(visual) = self.visuals.remove(&id) {
                self.root.Children()?.Remove(&visual.container)?;
            }
        }

        for &(id, rect) in &boxes {
            if !self.visuals.contains_key(id) {
                let container = self.compositor.CreateContainerVisual()?;
                let background = self.compositor.CreateSpriteVisual()?;
                background.SetBrush(&self.brush)?;
                container.Children()?.InsertAtTop(&background)?;
                let geometry = self.compositor.CreateRoundedRectangleGeometry()?;
                let clip = self.compositor.CreateGeometricClipWithGeometry(&geometry)?;
                container.SetClip(&clip)?;
                self.root.Children()?.InsertAtTop(&container)?;
                self.visuals.insert(
                    id.to_owned(),
                    LiveBoxVisual {
                        container,
                        background,
                        clip_geometry: geometry,
                        rect: RectI32::from_xywh(0, 0, 0, 0),
                        dpi: 0,
                    },
                );
            }
            let visual = self
                .visuals
                .get_mut(id)
                .expect("刚创建的实时背景 visual 不存在");
            let width = rect.width().max(1) as f32;
            let height = rect.height().max(1) as f32;
            let radius = CORNER_RADIUS_DIP * self.dpi as f32 / 96.0;
            if visual.rect != rect {
                visual.container.SetOffset(Vector3 {
                    X: rect.left as f32,
                    Y: rect.top as f32,
                    Z: 0.0,
                })?;
            }
            if visual.rect.width() != rect.width()
                || visual.rect.height() != rect.height()
                || visual.dpi != self.dpi
            {
                let size = Vector2 {
                    X: width,
                    Y: height,
                };
                visual.container.SetSize(size)?;
                visual.background.SetSize(size)?;
                visual.clip_geometry.SetSize(size)?;
                visual.clip_geometry.SetCornerRadius(Vector2 {
                    X: radius,
                    Y: radius,
                })?;
            }
            visual.rect = rect;
            visual.dpi = self.dpi;
        }
        if update_region {
            unsafe {
                self.sync_window_region(boxes.iter().map(|(_, rect)| *rect))?;
            }
        }
        Ok(())
    }

    /// Limits the physical HWND to the same sparse rectangles as the content
    /// host. Transparent pixels outside all boxes therefore do not participate
    /// in desktop hit testing, even on Windows versions where
    /// `WS_EX_TRANSPARENT` alone only forwards within the current thread.
    unsafe fn sync_window_region(&self, rects: impl IntoIterator<Item = RectI32>) -> Result<()> {
        let combined = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if combined.is_invalid() {
            return Err(Error::from_thread());
        }
        for rect in rects {
            #[cfg(all(feature = "native-backdrop", not(feature = "windows-platform")))]
            let rect = {
                let size = self.root.Size()?;
                let Some(rect) = rect.intersection(RectI32::from_xywh(0, 0, size.X.round() as i32, size.Y.round() as i32)) else { continue };
                rect
            };
            let region = unsafe {
                CreateRectRgn(
                    rect.left,
                    rect.top,
                    rect.right.max(rect.left + 1),
                    rect.bottom.max(rect.top + 1),
                )
            };
            if region.is_invalid() {
                let _ = unsafe { DeleteObject(HGDIOBJ(combined.0)) };
                return Err(Error::from_thread());
            }
            unsafe {
                CombineRgn(Some(combined), Some(combined), Some(region), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(region.0));
            }
        }
        // Ownership transfers to the window only when SetWindowRgn succeeds.
        if unsafe { SetWindowRgn(self.hwnd, Some(combined), false) } == 0 {
            let _ = unsafe { DeleteObject(HGDIOBJ(combined.0)) };
            return Err(Error::from_thread());
        }
        Ok(())
    }

    /// Updates the shared GPU effect property for every box on this monitor.
    /// No brush, visual, or backdrop source is recreated while the slider moves.
    pub fn set_blur_amount(&self, amount: f32) -> Result<()> {
        self.brush.Properties()?.InsertScalar(
            &self.blur_property,
            amount.clamp(MIN_BLUR_AMOUNT, MAX_BLUR_AMOUNT),
        )
    }

    /// # Safety
    /// `content_hwnd` must remain valid on the creating UI thread.
    pub unsafe fn show_behind(&self, content_hwnd: HWND, visible: bool) -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GW_HWNDNEXT, GetWindow, IsWindowVisible, SWP_NOOWNERZORDER,
        };
        if visible {
            if unsafe { IsWindowVisible(self.hwnd).as_bool() }
                && unsafe { GetWindow(content_hwnd, GW_HWNDNEXT).ok() } == Some(self.hwnd)
            {
                return Ok(());
            }
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(content_hwnd),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                )?;
            }
        } else {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        Ok(())
    }

    /// Update a small standalone host without recreating its target/brush.
    /// # Safety
    /// Called on the creating UI thread; coordinates are physical screen pixels.
    #[cfg(feature = "native-backdrop")]
    pub unsafe fn set_bounds(&mut self, bounds: RectI32, dpi: u32) -> Result<()> {
        self.dpi = dpi.max(1);
        self.root.SetSize(Vector2 { X: bounds.width().max(1) as f32, Y: bounds.height().max(1) as f32 })?;
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.width().max(1),
                bounds.height().max(1),
                SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            )?;
        }
        Ok(())
    }

    /// Move a fixed-size standalone target without issuing a resize/root-size
    /// update. The compositor visual owns the animation within that target.
    /// # Safety
    /// Called on the creating UI thread; coordinates are physical pixels.
    #[cfg(feature = "native-backdrop")]
    pub unsafe fn set_position(&self, x: i32, y: i32) -> Result<()> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            )?;
        }
        Ok(())
    }

    /// Read the actual composition property for development verification.
    #[cfg(feature = "native-backdrop")]
    pub fn blur_amount(&self) -> Result<f32> {
        let mut value = 0.0;
        let status = self.brush.Properties()?.TryGetScalar(&self.blur_property, &mut value)?;
        if status != windows::UI::Composition::CompositionGetValueStatus::Succeeded {
            return Err(Error::from_hresult(E_INVALIDARG_HR));
        }
        Ok(value)
    }
    #[cfg(feature = "native-backdrop")]
    pub fn window_identity(&self) -> usize { self.hwnd.0 as usize }

    /// Keeps the backdrop and content in the same Z-order band, with content
    /// immediately above the backdrop. Promoting only the content HWND leaves
    /// HostBackdropBrush behind normal application windows on some systems.
    /// # Safety
    /// `content_hwnd` must remain valid on this backdrop's UI thread.
    #[cfg(any(feature = "windows-platform", feature = "native-backdrop"))]
    pub unsafe fn set_topmost_behind(
        &self,
        content_hwnd: HWND,
        topmost: bool,
    ) -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{HWND_NOTOPMOST, HWND_TOPMOST};
        let band = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(band),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
            SetWindowPos(
                content_hwnd,
                Some(band),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
        }
        Ok(())
    }

    #[cfg(all(debug_assertions, feature = "windows-platform"))]
    pub(super) unsafe fn is_topmost(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOPMOST,
        };
        (unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize) != 0
    }
}

impl Drop for LiveBackdropHost {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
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
    if unsafe { RegisterClassExW(&class) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(Error::from_thread());
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}
