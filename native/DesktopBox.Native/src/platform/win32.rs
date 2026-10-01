use super::index_watcher::{self, IndexWatcher};
use super::live_acrylic::{
    LiveBackdropHost, LiveBackdropRuntime, MAX_BLUR_AMOUNT, MIN_BLUR_AMOUNT,
};
use super::ole_drag;
use super::tray::{self, TrayIcon};
use super::{desktop_host, dialogs};
use crate::management;
use crate::theme::{Color, GlassTone, MaterialStyle, Palette};
use crate::{
    config::{AppConfig, BoxConfig, BoxItemConfig, BoxPlacement},
    geometry::{RectI32, monitor_with_largest_overlap, snap_rect_to_neighbors},
    layout::{self, ResizeEdges},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::c_void,
    fs,
    io::Write,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{
            COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GENERIC_READ, GetLastError, HANDLE,
            HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
        },
        Graphics::{
            Direct2D::{
                CLSID_D2D1GaussianBlur,
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_HARD,
                    D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_GRADIENT_STOP,
                    D2D1_PIXEL_FORMAT,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_TARGET,
                D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
                D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
                D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT, D2D1_ROUNDED_RECT,
                D2D1CreateDevice, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext,
                ID2D1LinearGradientBrush, ID2D1RenderTarget,
            },
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device,
            },
            DirectComposition::{
                DCompositionCreateDevice3, IDCompositionAnimation, IDCompositionDesktopDevice,
                IDCompositionRectangleClip, IDCompositionSurface, IDCompositionTarget,
                IDCompositionVisual2,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
                IDXGIDevice,
            },
            Gdi::{
                CombineRgn, CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, HDC,
                HGDIOBJ, HMONITOR, MONITORINFOEXW, RGN_OR, SetWindowRgn,
            },
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICFormatConverter,
                IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
                WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad, WICRect,
            },
        },
        Storage::FileSystem::{
            FILE_FLAGS_AND_ATTRIBUTES, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            MoveFileExW,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree},
            LibraryLoader::GetModuleHandleW,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL},
            Shell::{
                DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
                DWPOS_TILE, DesktopWallpaper, DragFinish, DragQueryFileW, DragQueryPoint, HDROP,
                IDesktopWallpaper, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
                ShellExecuteW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CREATESTRUCTW, CS_DBLCLKS, CallNextHookEx, CreatePopupMenu,
                CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow,
                DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GWLP_USERDATA,
                GetClassNameW, GetMessageW, GetParent, GetPhysicalCursorPos as GetCursorPos,
                GetWindowLongPtrW, GetWindowThreadProcessId, HHOOK, HMENU, HTCLIENT,
                HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
                IDC_SIZEWE, KillTimer, LoadCursorW, MA_NOACTIVATE, MF_CHECKED, MF_POPUP,
                MF_SEPARATOR, MF_STRING, MSG, MSLLHOOKSTRUCT, PostMessageW, PostQuitMessage,
                RegisterClassExW, RegisterWindowMessageW, SW_SHOWNORMAL, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, SetCursor, SetForegroundWindow, SetTimer,
                SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx, WH_MOUSE_LL, WM_COMMAND,
                WM_CONTEXTMENU, WM_DESTROY, WM_DROPFILES, WM_ERASEBKGND, WM_LBUTTONDBLCLK,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
                WM_NCCREATE, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW,
                WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_POPUP, WindowFromPoint,
            },
        },
    },
    core::{BOOL, HRESULT, Interface, PCWSTR, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

#[path = "material_preview.rs"]
mod material_preview;
pub use material_preview::run as run_material_preview;

const WINDOW_CLASS: PCWSTR = w!("DesktopBox.Native.MonitorHost");
const CORNER_RADIUS_DIP: i32 = layout::CORNER;
const HEADER_HEIGHT_DIP: i32 = layout::HEADER;
const WORK_AREA_INSET_DIP: i32 = 12;
const MIN_BOX_WIDTH_DIP: i32 = layout::MIN_WIDTH;
const SNAP_THRESHOLD_DIP: i32 = 16;
const SNAP_GAP_DIP: i32 = 12;
const BACKDROP_DOWNSAMPLE: i32 = 6;
const SHELL_RETRY_TIMER_ID: usize = 1;
const TRAY_RETRY_INTERVAL_MS: u32 = 5000;
const TAB_TRANSITION_TIMER_ID: usize = 2;
const TAB_TRANSITION_SECONDS: f64 = 0.28;
const LAYOUT_TIMER_ID: usize = 3;
const LAYOUT_SECONDS: f64 = 0.24;
const INDEX_RETRY_TIMER_ID: usize = 4;
const START_FILE_DRAG: u32 = 0x8015;
const RECEIVE_FILE_DRAG: u32 = 0x8016;
const RECONFIGURE_DISPLAYS: u32 = 0x8017;
const SHOW_ALL_BOXES: u32 = 0x8018;
const CONFIG_SAVE_ERROR_MESSAGE: u32 = 0x8019;
const RESTORE_DESKTOP_LAYER: u32 = 0x801a;
const DISPLAY_TIMER_ID: usize = 5;
const EDGE_HOVER_TIMER_ID: usize = 6;
const EDGE_ANIMATION_TIMER_ID: usize = 7;
const CONFIG_SAVE_ERROR_TIMER_ID: usize = 8;
const DESKTOP_LAYER_TIMER_ID: usize = 9;
const EDGE_ANIMATION_SECONDS: f64 = 0.18;
const EDGE_HIDE_DELAY_SECONDS: f64 = 0.65;
const EDGE_REVEAL_DIP: i32 = 8;
const EDGE_TRIGGER_DIP: i32 = 32;
const EDGE_HOVER_PADDING_DIP: i32 = 10;
const ICON_CACHE_CAPACITY: usize = 256;
static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);
static ITEM_SEQUENCE: AtomicU32 = AtomicU32::new(1);
static EDGE_GROUP_SEQUENCE: AtomicU32 = AtomicU32::new(1);

thread_local! {
    /// HWND 与 DComp 对象只在 UI 线程访问。稳定 Box 地址用于跨屏迁移 visual。
    static MONITOR_HOSTS: RefCell<Vec<*mut MonitorHost>> = const { RefCell::new(Vec::new()) };
    static DESKTOP_MARQUEE: RefCell<DesktopMarqueeState> = const {
        RefCell::new(DesktopMarqueeState::new())
    };
    static CONFIG_PERSISTENCE: RefCell<Option<ConfigPersistence>> = const { RefCell::new(None) };
    static CONFIG_SAVE_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    static LAST_CONFIG_SAVE_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
    static ICON_CACHE: RefCell<IconCache> = RefCell::new(IconCache::default());
    static INDEX_WATCHER: RefCell<Option<IndexWatcher>> = const { RefCell::new(None) };
    static TRAY_ICON: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    static BOXES_HIDDEN: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    static PENDING_FILE_DRAG: RefCell<Option<FileDragSource>> = const {RefCell::new(None)};
    static ACTIVE_FILE_DRAG: RefCell<Option<FileDragSource>> = const {RefCell::new(None)};
    static PENDING_DROP: RefCell<Option<FileDrop>> = const {RefCell::new(None)};
    static SHELL_LISTENER: std::cell::Cell<isize> = const {std::cell::Cell::new(0)};
    static REBUILD_REQUESTED: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    static HOST_DISPATCH_DEPTH: std::cell::Cell<u32> = const {std::cell::Cell::new(0)};
}

/// Shell calls can pump messages while a host is borrowed by its input handler.
/// A foreground notification may queue a refresh, but must not reborrow that
/// host until the outer handler has returned.
struct HostDispatchGuard;
impl HostDispatchGuard {
    fn enter() -> Self {
        HOST_DISPATCH_DEPTH.with(|depth| depth.set(depth.get() + 1));
        Self
    }
}
impl Drop for HostDispatchGuard {
    fn drop(&mut self) {
        HOST_DISPATCH_DEPTH.with(|depth| depth.set(depth.get() - 1));
    }
}

#[derive(Default)]
struct IconCache {
    entries: HashMap<String, (Option<ID2D1Bitmap1>, u64)>,
    clock: u64,
}

impl IconCache {
    fn get(&mut self, key: &str) -> Option<Option<ID2D1Bitmap1>> {
        let entry = self.entries.get_mut(key)?;
        self.clock = self.clock.wrapping_add(1);
        entry.1 = self.clock;
        Some(entry.0.clone())
    }

    fn insert(&mut self, key: String, bitmap: Option<ID2D1Bitmap1>) {
        self.clock = self.clock.wrapping_add(1);
        if self.entries.len() >= ICON_CACHE_CAPACITY && !self.entries.contains_key(&key) {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(key, _)| key.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(key, (bitmap, self.clock));
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }
}

#[derive(Clone)]
struct FileDragSource {
    box_id: String,
    tab_id: Option<String>,
    items: Vec<BoxItemConfig>,
}
struct FileDrop {
    target_box: String,
    target_tab: Option<String>,
    source: Option<FileDragSource>,
    items: Vec<BoxItemConfig>,
    copy: bool,
}

#[derive(Debug, Clone, Copy)]
struct MonitorLayout {
    bounds: RectI32,
    work: RectI32,
    device: [u16; 32],
}

impl MonitorLayout {
    fn device_name(self) -> String {
        let end = self
            .device
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(self.device.len());
        String::from_utf16_lossy(&self.device[..end])
    }
}

#[derive(Clone, Copy)]
struct HostSettings {
    material: MaterialStyle,
    live_acrylic: bool,
    acrylic_blur_radius: f32,
    box_snap: bool,
    resize_follow: bool,
}

#[derive(Clone, Copy)]
struct BackdropResources<'a> {
    wallpaper: Option<&'a WallpaperCatalog>,
    live: Option<&'a LiveBackdropRuntime>,
}

#[derive(Clone)]
struct WallpaperEntry {
    monitor: RectI32,
    path: PathBuf,
}

#[derive(Clone)]
struct WallpaperCatalog {
    entries: Vec<WallpaperEntry>,
    position: DESKTOP_WALLPAPER_POSITION,
    background: COLORREF,
    virtual_bounds: RectI32,
}

struct ConfigPersistence {
    path: PathBuf,
    document: serde_json::Value,
}

struct BackdropVisual {
    _surface: IDCompositionSurface,
    scale: Matrix3x2,
    tone: GlassTone,
}

struct SelectionOverlay {
    _fill_surface: IDCompositionSurface,
    _border_surface: IDCompositionSurface,
    fill: IDCompositionVisual2,
    top: IDCompositionVisual2,
    right: IDCompositionVisual2,
    bottom: IDCompositionVisual2,
    left: IDCompositionVisual2,
}

#[derive(Clone, Copy)]
struct DesktopMarqueeState {
    tracking: bool,
    origin: POINT,
}

impl DesktopMarqueeState {
    const fn new() -> Self {
        Self {
            tracking: false,
            origin: POINT { x: 0, y: 0 },
        }
    }
}

struct MouseHookGuard(HHOOK);

impl Drop for MouseHookGuard {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

struct WindowGuard(HWND);

struct MenuGuard(HMENU);
impl Drop for MenuGuard {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

struct SurfaceDrawGuard<'a> {
    surface: &'a IDCompositionSurface,
    ended: bool,
}
impl SurfaceDrawGuard<'_> {
    unsafe fn finish(&mut self) -> Result<()> {
        self.ended = true;
        unsafe { self.surface.EndDraw() }
    }
}
impl Drop for SurfaceDrawGuard<'_> {
    fn drop(&mut self) {
        if !self.ended {
            let _ = unsafe { self.surface.EndDraw() };
        }
    }
}

impl Drop for WindowGuard {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct SingleInstanceGuard(HANDLE);

impl SingleInstanceGuard {
    unsafe fn acquire() -> Result<Option<Self>> {
        let isolated = std::env::var_os("DESKTOPBOX_NATIVE_ISOLATED_INSTANCE").is_some();
        let cross_monitor_self_test =
            std::env::var_os("DESKTOPBOX_NATIVE_CROSS_MONITOR_SELF_TEST").is_some();
        let mutex_name = if cross_monitor_self_test {
            w!("Local\\DesktopBox.Native.CrossMonitorSelfTest")
        } else if isolated {
            w!("Local\\DesktopBox.Native.LiveAcrylicTest")
        } else {
            w!("Local\\DesktopBox.Native.SingleInstance")
        };
        let handle = unsafe { CreateMutexW(None, false, mutex_name)? };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(handle) };
            if !isolated {
                if let Ok(listener) =
                    unsafe { FindWindowW(WINDOW_CLASS, w!("DesktopBox Native Shell Listener")) }
                {
                    unsafe {
                        let _ = PostMessageW(Some(listener), SHOW_ALL_BOXES, WPARAM(0), LPARAM(0));
                    }
                }
            }
            Ok(None)
        } else {
            Ok(Some(Self(handle)))
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl WallpaperCatalog {
    unsafe fn load(monitors: &[MonitorLayout]) -> Result<Self> {
        let desktop: IDesktopWallpaper =
            // Explorer provides the wallpaper object out-of-process on current Windows.
            // Restricting activation to in-process silently disabled acrylic at startup.
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)? };
        let position = unsafe { desktop.GetPosition()? };
        let background = unsafe { desktop.GetBackgroundColor()? };
        let count = unsafe { desktop.GetMonitorDevicePathCount()? };
        let mut entries = Vec::with_capacity(count as usize);

        for index in 0..count {
            let monitor_id = unsafe { desktop.GetMonitorDevicePathAt(index)? };
            let monitor_pcwstr = PCWSTR(monitor_id.0);
            let monitor_rect = unsafe { desktop.GetMonitorRECT(monitor_pcwstr) };
            let wallpaper_ptr = unsafe { desktop.GetWallpaper(monitor_pcwstr) };
            unsafe { CoTaskMemFree(Some(monitor_id.0.cast())) };

            let Ok(wallpaper_ptr) = wallpaper_ptr else {
                continue;
            };
            let wallpaper_path = unsafe { wallpaper_ptr.to_string() };
            unsafe { CoTaskMemFree(Some(wallpaper_ptr.0.cast())) };
            let (Ok(monitor_rect), Ok(wallpaper_path)) = (monitor_rect, wallpaper_path) else {
                continue;
            };
            if !wallpaper_path.is_empty() {
                entries.push(WallpaperEntry {
                    monitor: from_win32_rect(monitor_rect),
                    path: PathBuf::from(wallpaper_path),
                });
            }
        }

        Ok(Self {
            entries,
            position,
            background,
            virtual_bounds: virtual_bounds(monitors),
        })
    }

    fn entry_for(&self, monitor: RectI32) -> Option<&WallpaperEntry> {
        if self.position == DWPOS_SPAN {
            return self.entries.first();
        }
        self.entries
            .iter()
            .max_by_key(|entry| monitor.intersection_area(entry.monitor))
    }
}

#[derive(Clone)]
struct GraphicsDevice {
    _d3d_device: ID3D11Device,
    _d2d_device: ID2D1Device,
    composition: IDCompositionDesktopDevice,
    text_factory: IDWriteFactory,
    wic_factory: IWICImagingFactory,
}

struct BoxVisual {
    #[allow(dead_code)]
    id: String,
    rect: RectI32,
    // Visual 只保存 IUnknown 引用；保留 surface 的强引用可让显存生命周期明确。
    #[allow(dead_code)]
    surface: IDCompositionSurface,
    // 容器 visual 负责位置、缩放和固定边界裁切；主内容 visual 只负责换 surface。
    visual: IDCompositionVisual2,
    content_visual: IDCompositionVisual2,
    clip: IDCompositionRectangleClip,
    backdrop_visual: Option<IDCompositionVisual2>,
    render_dpi: u32,
    config: BoxConfig,
    active_tab: usize,
    selected_ids: HashSet<String>,
    transitions: Vec<TransitionLayer>,
    scroll: i32,
    tab_rects: Vec<RectI32>,
    edge_dock: Option<EdgeDockState>,
}

#[derive(Clone, Copy)]
struct EdgeDockState {
    group_id: u32,
    shown_rect: RectI32,
    hidden_rect: RectI32,
    revealed: bool,
}

struct EdgeAnimation {
    started: Instant,
    origins: Vec<(usize, RectI32)>,
    targets: Vec<(usize, RectI32)>,
    revealing: bool,
}

struct LayoutAnimation {
    started: Instant,
    origins: Vec<RectI32>,
    targets: Vec<RectI32>,
    active: usize,
    collapse: bool,
}

struct TransitionLayer {
    _surface: IDCompositionSurface,
    visual: IDCompositionVisual2,
}

struct BoxDrawContext<'a> {
    text_factory: &'a IDWriteFactory,
    title_format: &'a IDWriteTextFormat,
    item_format: &'a IDWriteTextFormat,
    wic_factory: &'a IWICImagingFactory,
    material: MaterialStyle,
    glass_tone: GlassTone,
    dpi: u32,
    layer: BoxSurfaceLayer,
    scroll: i32,
    tab_rects: &'a [RectI32],
}

impl BoxDrawContext<'_> {
    fn palette(&self) -> Palette {
        self.material.palette_for_tone(self.glass_tone)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoxSurfaceLayer {
    Full,
    Chrome,
    Items,
}

#[derive(Clone, Copy)]
enum DragKind {
    Move,
    Resize(ResizeEdges),
}

#[derive(Clone, Copy)]
struct DragState {
    box_index: usize,
    kind: DragKind,
    start_pointer: (i32, i32),
    start_rect: RectI32,
    edge_candidate: Option<layout::ScreenEdge>,
}

#[derive(Clone, Copy)]
enum ContentDragState {
    Marquee {
        box_index: usize,
        origin: (i32, i32),
        current: (i32, i32),
    },
    Items {
        box_index: usize,
        start_pointer: (i32, i32),
    },
}

struct MonitorHost {
    hwnd: HWND,
    drop_registration: Option<ole_drag::Registration>,
    dpi: u32,
    monitor: MonitorLayout,
    desktop_attached: bool,
    _dpi_watcher: WindowGuard,
    graphics: GraphicsDevice,
    target: Option<IDCompositionTarget>,
    root: Option<IDCompositionVisual2>,
    backdrop: Option<BackdropVisual>,
    live_backdrop: Option<RefCell<LiveBackdropHost>>,
    selection: Option<SelectionOverlay>,
    box_selection: Option<SelectionOverlay>,
    boxes: Vec<BoxVisual>,
    pending_boxes: Vec<BoxConfig>,
    material: MaterialStyle,
    glass_tone: GlassTone,
    live_acrylic: bool,
    acrylic_blur_radius: f32,
    box_snap: bool,
    resize_follow: bool,
    resize_followers: Vec<layout::ResizeFollower>,
    drag_group: Vec<usize>,
    drag: Option<DragState>,
    content_drag: Option<ContentDragState>,
    marquee_base: HashSet<String>,
    layout_animation: Option<LayoutAnimation>,
    edge_animation: Option<EdgeAnimation>,
    edge_leave_started: HashMap<u32, Instant>,
}

impl Drop for MonitorHost {
    fn drop(&mut self) {
        self.drop_registration.take();
        self.live_backdrop.take();
        if !self.hwnd.is_invalid() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

pub fn run(config: AppConfig) -> Result<()> {
    #[cfg(debug_assertions)]
    let config = if std::env::var_os("DESKTOPBOX_NATIVE_DESKTOP_SELF_TEST").is_some() {
        AppConfig {
            source_path: None,
            ..config
        }
    } else {
        config
    };
    let Some(_single_instance) = (unsafe { SingleInstanceGuard::acquire()? }) else {
        return Ok(());
    };
    unsafe {
        if let Err(error) = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            // The embedded application manifest now establishes PMv2 before
            // main. Windows returns E_ACCESSDENIED when a process tries to set
            // the same awareness again; that is the expected modern path.
            && error.code() != HRESULT(0x80070005u32 as i32)
        {
            return Err(windows::core::Error::new(
                error.code(),
                format!("启用 Per-Monitor V2 DPI失败：{error}"),
            ));
        }
        with_context(
            windows::Win32::System::Ole::OleInitialize(None),
            "初始化 OLE",
        )?;
    }

    let result = unsafe { run_message_loop(config) };
    unsafe { windows::Win32::System::Ole::OleUninitialize() };
    result
}

unsafe fn run_message_loop(config: AppConfig) -> Result<()> {
    if let Some(path) = config.source_path.clone() {
        let document = config
            .source_document
            .clone()
            .or_else(|| serde_json::to_value(&config).ok())
            .unwrap_or_else(|| serde_json::json!({ "boxes": [], "settings": {} }));
        CONFIG_PERSISTENCE.with(|slot| {
            *slot.borrow_mut() = Some(ConfigPersistence { path, document });
        });
    }
    let detected_monitors = enumerate_monitors();
    #[cfg(debug_assertions)]
    let monitors = if std::env::var_os("DESKTOPBOX_NATIVE_CROSS_MONITOR_SELF_TEST").is_some()
        && detected_monitors.len() == 1
    {
        eprintln!("副屏当前未启用：Debug 自检临时将主屏拆成两个 DComp target");
        split_monitor_for_composition_self_test(detected_monitors[0])
    } else {
        detected_monitors
    };
    #[cfg(not(debug_assertions))]
    let monitors = detected_monitors;
    #[cfg(debug_assertions)]
    eprintln!("检测到 {} 块显示器：{monitors:?}", monitors.len());
    if monitors.is_empty() {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "没有找到可用的显示器",
        ));
    }

    let instance = HINSTANCE(with_context(unsafe { GetModuleHandleW(None) }, "获取程序模块")?.0);
    with_context(
        unsafe { register_window_class(instance) },
        "注册显示器宿主窗口类",
    )?;
    TASKBAR_CREATED_MESSAGE.store(
        unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        Ordering::Relaxed,
    );
    let graphics = with_context(unsafe { GraphicsDevice::new() }, "初始化 GPU 合成设备")?;
    let desktop_host = with_context(unsafe { desktop_host::find() }, "定位 Windows 桌面宿主")?;
    let material = config.settings.effective_material_style();
    let use_acrylic_style = material.is_translucent();
    let enable_box_snap = config.settings.enable_box_snap;
    let enable_live_acrylic_interaction =
        config.settings.enable_live_acrylic_interaction && use_acrylic_style;
    let live_backdrop_runtime = if enable_live_acrylic_interaction {
        match unsafe { LiveBackdropRuntime::new(instance) } {
            Ok(runtime) => Some(runtime),
            Err(_error) => {
                #[cfg(debug_assertions)]
                eprintln!("实时 HostBackdrop 初始化失败，改用静态磨砂：{_error}");
                None
            }
        }
    } else {
        None
    };
    let wallpaper = if use_acrylic_style {
        unsafe { WallpaperCatalog::load(&monitors).ok() }
    } else {
        None
    };
    let grouped = group_boxes_by_monitor(config.boxes, &monitors);
    let host_settings = HostSettings {
        material,
        live_acrylic: live_backdrop_runtime.is_some(),
        acrylic_blur_radius: config
            .settings
            .acrylic_blur_radius
            .clamp(MIN_BLUR_AMOUNT, MAX_BLUR_AMOUNT),
        box_snap: enable_box_snap,
        resize_follow: config.settings.enable_resize_follow,
    };
    #[cfg(debug_assertions)]
    eprintln!(
        "各显示器盒子数：{:?}",
        grouped.iter().map(Vec::len).collect::<Vec<_>>()
    );

    let mut hosts: Vec<Box<MonitorHost>> = Vec::with_capacity(monitors.len());
    for (index, monitor) in monitors.iter().copied().enumerate() {
        let host = with_context(
            unsafe {
                MonitorHost::create(
                    desktop_host,
                    instance,
                    monitor,
                    graphics.clone(),
                    grouped[index].clone(),
                    host_settings,
                    BackdropResources {
                        wallpaper: wallpaper.as_ref(),
                        live: live_backdrop_runtime.as_ref(),
                    },
                )
            },
            "创建显示器桌面宿主",
        )?;
        #[cfg(debug_assertions)]
        eprintln!("显示器 {index} 宿主 HWND={:?}", host.hwnd);
        hosts.push(host);
        let pointer =
            (&mut **hosts.last_mut().expect("刚插入的显示器宿主不存在")) as *mut MonitorHost;
        MONITOR_HOSTS.with(|registry| registry.borrow_mut().push(pointer));
    }
    // Migrate only legacy boxes that were not displaced by startup clamping.
    // A missing secondary monitor can therefore return without losing its
    // original absolute position.
    if capture_visible_placements(false) {
        persist_config_best_effort();
    }

    #[cfg(debug_assertions)]
    if std::env::var_os("DESKTOPBOX_NATIVE_DESKTOP_SELF_TEST").is_some() {
        let listener = WindowGuard(unsafe { create_shell_listener(instance)? });
        SHELL_LISTENER.with(|slot| slot.set(listener.0.0 as isize));
        let _foreground_hook = desktop_host::ForegroundHook::install()?;
        let result = unsafe {
            run_desktop_self_test(
                &mut hosts,
                &graphics,
                instance,
                live_backdrop_runtime.as_ref(),
            )
        };
        MONITOR_HOSTS.with(|registry| registry.borrow_mut().clear());
        CONFIG_PERSISTENCE.with(|slot| slot.borrow_mut().take());
        SHELL_LISTENER.with(|slot| slot.set(0));
        drop(hosts);
        return result;
    }

    #[cfg(debug_assertions)]
    if std::env::var_os("DESKTOPBOX_NATIVE_CROSS_MONITOR_SELF_TEST").is_some() {
        let result = (|| unsafe {
            run_cross_monitor_self_test(&mut hosts)?;
            let expected: HashSet<_> = snapshot_boxes().into_iter().map(|b| b.id).collect();
            // Rebuild from two test composition targets back to the actual
            // topology without changing Windows display settings.
            rebuild_display_hosts(
                &mut hosts,
                &graphics,
                instance,
                live_backdrop_runtime.as_ref(),
            )?;
            let actual: HashSet<_> = snapshot_boxes().into_iter().map(|b| b.id).collect();
            if expected != actual
                || hosts.iter().any(|h| {
                    h.boxes
                        .iter()
                        .any(|b| b.rect.clamp_inside(h.inset_work(), 0) != b.rect)
                })
            {
                return Err(windows::core::Error::new(
                    HRESULT(0x80004005u32 as i32),
                    "显示器重建丢失盒子或超出工作区",
                ));
            }
            let listener = WindowGuard(create_shell_listener(instance)?);
            let icon = TrayIcon::new(listener.0)?;
            if !icon.available() {
                eprintln!("当前 Shell 拒绝托盘注册；继续验证盒子，托盘单独标记为未通过");
            }
            handle_tray_command(listener.0, tray::HIDE)?;
            if hosts
                .iter()
                .any(|h| windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h.hwnd).as_bool())
            {
                return Err(windows::core::Error::new(
                    HRESULT(0x80004005u32 as i32),
                    "隐藏盒子命令失败",
                ));
            }
            handle_tray_command(listener.0, tray::SHOW)?;
            if hosts.iter().any(|h| {
                !windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h.hwnd).as_bool()
            }) {
                return Err(windows::core::Error::new(
                    HRESULT(0x80004005u32 as i32),
                    "显示盒子命令失败",
                ));
            }
            handle_tray_command(listener.0, tray::RECOVER)?;
            eprintln!(
                "显示器重建、盒子归属/边界及隐藏/显示/找回自检通过；托盘注册：{}",
                if icon.available() {
                    "通过"
                } else {
                    "未通过"
                }
            );
            Ok(())
        })();
        MONITOR_HOSTS.with(|registry| registry.borrow_mut().clear());
        CONFIG_PERSISTENCE.with(|slot| slot.borrow_mut().take());
        drop(hosts);
        return result;
    }

    let shell_listener = WindowGuard(with_context(
        unsafe { create_shell_listener(instance) },
        "创建 Explorer 重启监听窗口",
    )?);
    if !ensure_tray_icon(shell_listener.0, false) {
        unsafe {
            SetTimer(
                Some(shell_listener.0),
                SHELL_RETRY_TIMER_ID,
                TRAY_RETRY_INTERVAL_MS,
                None,
            );
        }
    }
    SHELL_LISTENER.with(|slot| slot.set(shell_listener.0.0 as isize));
    let _foreground_hook = desktop_host::ForegroundHook::install()?;
    if CONFIG_SAVE_ERROR.with(|slot| slot.borrow().is_some()) {
        unsafe {
            let _ = PostMessageW(
                Some(shell_listener.0),
                CONFIG_SAVE_ERROR_MESSAGE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    if hosts.iter().any(|host| {
        host.boxes
            .iter()
            .any(|item| item.config.key.as_deref() == Some("box.organize"))
    }) {
        match IndexWatcher::start(shell_listener.0) {
            Ok(watcher) => INDEX_WATCHER.with(|slot| *slot.borrow_mut() = Some(watcher)),
            Err(error) => eprintln!("启动桌面索引监听失败：{error}"),
        }
    }
    if hosts.iter().any(|host| !host.desktop_attached) {
        unsafe {
            SetTimer(Some(shell_listener.0), SHELL_RETRY_TIMER_ID, 1000, None);
        }
    }

    // A true HostBackdrop already samples Explorer's marquee. The hook is only
    // retained as a static-backdrop fallback, avoiding duplicate outlines.
    let _mouse_hook = if enable_live_acrylic_interaction && live_backdrop_runtime.is_none() {
        let hook = unsafe { install_desktop_mouse_hook(instance) };
        #[cfg(debug_assertions)]
        if let Err(error) = &hook {
            eprintln!("桌面框选透视层未启用：{error}");
        }
        hook.ok()
    } else {
        None
    };

    let mut message = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 == -1 {
            TRAY_ICON.with(|slot| slot.borrow_mut().take());
            INDEX_WATCHER.with(|slot| slot.borrow_mut().take());
            MONITOR_HOSTS.with(|registry| registry.borrow_mut().clear());
            CONFIG_PERSISTENCE.with(|slot| slot.borrow_mut().take());
            drop(hosts);
            return Err(windows::core::Error::from_thread());
        }
        if status.0 == 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if REBUILD_REQUESTED.with(|v| v.replace(false)) {
            if let Err(error) = unsafe {
                rebuild_display_hosts(
                    &mut hosts,
                    &graphics,
                    instance,
                    live_backdrop_runtime.as_ref(),
                )
            } {
                eprintln!("重新适配显示器失败，保留原窗口：{error}");
            }
        }
    }
    INDEX_WATCHER.with(|slot| slot.borrow_mut().take());
    TRAY_ICON.with(|slot| slot.borrow_mut().take());
    MONITOR_HOSTS.with(|registry| registry.borrow_mut().clear());
    CONFIG_PERSISTENCE.with(|slot| slot.borrow_mut().take());
    drop(hosts);
    Ok(())
}

#[cfg(debug_assertions)]
#[allow(clippy::vec_box)] // Rebuilding preserves the stable addresses registered with Win32.
unsafe fn run_desktop_self_test(
    hosts: &mut Vec<Box<MonitorHost>>,
    graphics: &GraphicsDevice,
    instance: HINSTANCE,
    live_runtime: Option<&LiveBackdropRuntime>,
) -> Result<()> {
    use windows::Win32::{
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::{
            Shell::{IShellDispatch4, Shell},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GWL_STYLE, GetWindowRect, IsIconic, IsWindowVisible, PM_REMOVE,
                PeekMessageW, WM_QUIT, WS_CHILD, WS_EX_TOPMOST,
            },
        },
    };
    fn require(condition: bool, message: &str) -> Result<()> {
        if condition {
            Ok(())
        } else {
            Err(windows::core::Error::new(
                HRESULT(0x80004005u32 as i32),
                message,
            ))
        }
    }
    unsafe fn settle() {
        let until = Instant::now() + std::time::Duration::from_millis(700);
        while Instant::now() < until {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() } {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    let desktop = unsafe { desktop_host::find()? };
    require(!desktop.is_invalid(), "自检未找到桌面图标宿主")?;
    for host in hosts.iter_mut().filter(|host| host.boxes.is_empty()) {
        let work = host.inset_work();
        let mut config = management::new_box("桌面层副屏自检");
        config.x = (host.monitor.bounds.left + work.left + 32) as f64;
        config.y = (host.monitor.bounds.top + work.top + 32) as f64;
        config.width = 420.0;
        config.height = 260.0;
        config.expanded_height = config.height;
        unsafe {
            host.insert_box(config)?;
        }
    }
    for host in hosts.iter() {
        require(
            unsafe { GetParent(host.hwnd).ok() } == Some(desktop),
            "内容窗口未进入桌面层",
        )?;
        require(
            unsafe { GetWindowLongPtrW(host.hwnd, GWL_STYLE) } & WS_CHILD.0 as isize == 0,
            "GPU 内容窗口不应成为 Explorer 子窗口",
        )?;
        let mut bounds = RECT::default();
        unsafe { GetWindowRect(host.hwnd, &mut bounds)? };
        eprintln!(
            "desktop {:?}: bounds={bounds:?}, expected={:?}, render dpi={}, HWND dpi={}",
            host.hwnd,
            host.monitor.bounds,
            host.dpi,
            unsafe { GetDpiForWindow(host.hwnd) }
        );
        require(
            bounds.left == host.monitor.bounds.left && bounds.top == host.monitor.bounds.top,
            "桌面挂接改变了显示器物理坐标",
        )?;
        require(
            bounds.right == host.monitor.bounds.right
                && bounds.bottom == host.monitor.bounds.bottom
                && unsafe { GetDpiForWindow(host._dpi_watcher.0) } == host.dpi,
            "桌面挂接改变了显示器尺寸或渲染 DPI",
        )?;
        if let Some(backdrop) = &host.live_backdrop {
            require(
                backdrop.borrow().owner() == desktop,
                "实时背景与内容窗口不属于同一桌面层",
            )?;
        }
    }
    // Exercise Explorer's Show Desktop command rather than imitating a minimize
    // message. Always pair toggles, including the failure path.
    let shell: IShellDispatch4 =
        unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)? };
    // Start each Show Desktop transition from a foreground window owned by
    // this isolated test, rather than assuming the user's current toggle state.
    let activator = WindowGuard(unsafe {
        CreateWindowExW(
            Default::default(),
            WINDOW_CLASS,
            w!("DesktopBox Show Desktop regression"),
            windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW,
            hosts[0].monitor.bounds.left + hosts[0].boxes[0].rect.left,
            hosts[0].monitor.bounds.top + hosts[0].boxes[0].rect.top,
            320,
            200,
            None,
            None,
            Some(instance),
            None,
        )?
    });
    for iteration in 0..3 {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(activator.0, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(activator.0);
            SetWindowPos(
                activator.0,
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )?;
            settle();
            eprintln!(
                "Before Show Desktop foreground={:?}",
                windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
            );
            require(
                WindowFromPoint(POINT {
                    x: hosts[0].monitor.bounds.left + hosts[0].boxes[0].rect.left + 28,
                    y: hosts[0].monitor.bounds.top + hosts[0].boxes[0].rect.top + 33,
                }) != hosts[0].hwnd,
                "普通应用窗口不能被盒子盖住",
            )?;
            shell.ToggleDesktop()?;
            settle();
        }
        let visible = (|| -> Result<()> {
            for host in hosts.iter() {
                let mut cloaked = 0u32;
                unsafe {
                    DwmGetWindowAttribute(
                        host.hwnd,
                        DWMWA_CLOAKED,
                        &mut cloaked as *mut _ as *mut c_void,
                        size_of::<u32>() as u32,
                    )?
                };
                require(
                    !unsafe { IsIconic(host.hwnd).as_bool() }
                        && cloaked == 0
                        && unsafe { IsWindowVisible(host.hwnd).as_bool() },
                    "显示桌面后盒子被最小化、隐藏或 cloak",
                )?;
                for item in &host.boxes {
                    let point = POINT {
                        x: host.monitor.bounds.left + item.rect.left + 24,
                        y: host.monitor.bounds.top + item.rect.top + 24,
                    };
                    let hit = unsafe { WindowFromPoint(point) };
                    let mut hit_class = [0u16; 128];
                    let hit_class_length = unsafe { GetClassNameW(hit, &mut hit_class) };
                    eprintln!(
                        "Show Desktop {}: content={:?}, hit={hit:?}, dpi={}, cloak={cloaked}",
                        iteration + 1,
                        host.hwnd,
                        host.dpi
                    );
                    eprintln!(
                        "hit class={}, foreground={:?}",
                        String::from_utf16_lossy(&hit_class[..hit_class_length.max(0) as usize]),
                        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
                    );
                    // Visibility and hit testing alone both pass for a black
                    // DirectComposition child. Inspect our own opaque accent
                    // pixel in the actual desktop composition as well.
                    let dc = unsafe { GetDC(None) };
                    let pixel = unsafe {
                        GetPixel(
                            dc,
                            host.monitor.bounds.left
                                + item.rect.left
                                + (18.5 * host.dpi as f32 / 96.0).round() as i32,
                            host.monitor.bounds.top + item.rect.top + dip_to_px(22, host.dpi),
                        )
                    };
                    unsafe { ReleaseDC(None, dc) };
                    eprintln!("Show Desktop {}: accent pixel={pixel:?}", iteration + 1);
                    require(hit == host.hwnd, "显示桌面后盒子被其他桌面层遮挡")?;
                    let red = (pixel.0 & 255) as i32;
                    let green = ((pixel.0 >> 8) & 255) as i32;
                    let blue = ((pixel.0 >> 16) & 255) as i32;
                    require(
                        (red - 96).abs() <= 12 && (green - 205).abs() <= 12 && blue >= 240,
                        "显示桌面后 GPU 内容未显示：标题强调色像素不正确",
                    )?;
                }
            }
            Ok(())
        })();
        unsafe {
            shell.ToggleDesktop()?;
            settle();
        }
        visible?;
    }
    for host in hosts.iter_mut().filter(|host| !host.boxes.is_empty()) {
        eprintln!("Testing edge dock on {:?}", host.hwnd);
        let work = host.inset_work();
        let original = host.boxes[0].rect;
        host.boxes[0].rect =
            RectI32::from_xywh(work.left, work.top, original.width(), original.height())
                .clamp_inside(work, 0);
        unsafe {
            with_context(
                host.dock_edge_group(0, &[0], layout::ScreenEdge::Left),
                "桌面自检：收边",
            )?;
            with_context(host.finish_edge_animation(), "桌面自检：完成收边动画")?;
        }
        require(
            unsafe { GetParent(host.hwnd).ok() }.is_none(),
            "收边窗口未退出桌面层",
        )?;
        require(
            unsafe { GetWindowLongPtrW(host.hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0,
            "收边窗口未全局置顶",
        )?;
        if let Some(backdrop) = &host.live_backdrop {
            require(
                backdrop.borrow().owner().is_invalid() && unsafe { backdrop.borrow().is_topmost() },
                "收边时背景与内容层级不一致",
            )?;
        }
        unsafe {
            shell.ToggleDesktop()?;
            settle();
        }
        let strip = POINT {
            x: host.monitor.work.left + dip_to_px(EDGE_REVEAL_DIP, host.dpi) / 2,
            y: host.monitor.bounds.top + host.boxes[0].rect.top + 24,
        };
        let edge_visible = unsafe { WindowFromPoint(strip) } == host.hwnd
            && !unsafe { IsIconic(host.hwnd).as_bool() };
        unsafe {
            shell.ToggleDesktop()?;
            settle();
        }
        require(edge_visible, "显示桌面时收边唤醒条被隐藏")?;
        unsafe {
            host.undock_all_edge_groups()?;
        }
        let restored_desktop = unsafe { desktop_host::find()? };
        eprintln!(
            "Undock owner={:?}, original desktop={desktop:?}, current desktop={restored_desktop:?}, attached={}, edged={}",
            unsafe { GetParent(host.hwnd).ok() },
            host.desktop_attached,
            host.boxes.iter().any(|item| item.edge_dock.is_some())
        );
        require(
            !restored_desktop.is_invalid()
                && unsafe { GetParent(host.hwnd).ok() } == Some(restored_desktop),
            "取消收边后未回到桌面层",
        )?;
        require(
            unsafe { GetWindowLongPtrW(host.hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize == 0,
            "取消收边后仍残留全局置顶标记",
        )?;
    }
    let expected: HashSet<_> = snapshot_boxes().into_iter().map(|item| item.id).collect();
    unsafe {
        DestroyWindow(hosts[0].hwnd)?;
    }
    let mut quit = MSG::default();
    require(
        !unsafe { PeekMessageW(&mut quit, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() },
        "桌面子窗口销毁导致整个程序退出",
    )?;
    unsafe {
        rebuild_display_hosts(hosts, graphics, instance, live_runtime)?;
    }
    require(
        expected == snapshot_boxes().into_iter().map(|item| item.id).collect(),
        "桌面窗口重建丢失盒子",
    )?;
    require(
        hosts.iter().all(|host| {
            host.desktop_attached
                && unsafe {
                    windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(host.hwnd)).as_bool()
                }
        }),
        "桌面窗口重建未恢复桌面层",
    )?;
    eprintln!("桌面层、3 次显示桌面、物理坐标/DPI、收边置顶/恢复及窗口销毁重建自检通过");
    Ok(())
}

#[cfg(debug_assertions)]
fn split_monitor_for_composition_self_test(monitor: MonitorLayout) -> Vec<MonitorLayout> {
    let middle = monitor.bounds.left + monitor.bounds.width() / 2;
    let work_middle = middle.clamp(monitor.work.left, monitor.work.right);
    vec![
        MonitorLayout {
            bounds: RectI32::new(
                monitor.bounds.left,
                monitor.bounds.top,
                middle,
                monitor.bounds.bottom,
            ),
            work: RectI32::new(
                monitor.work.left,
                monitor.work.top,
                work_middle,
                monitor.work.bottom,
            ),
            device: [0; 32],
        },
        MonitorLayout {
            bounds: RectI32::new(
                middle,
                monitor.bounds.top,
                monitor.bounds.right,
                monitor.bounds.bottom,
            ),
            work: RectI32::new(
                work_middle,
                monitor.work.top,
                monitor.work.right,
                monitor.work.bottom,
            ),
            device: [0; 32],
        },
    ]
}

#[cfg(debug_assertions)]
unsafe fn run_cross_monitor_self_test(hosts: &mut [Box<MonitorHost>]) -> Result<()> {
    if hosts.len() < 2 {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "跨屏自检至少需要两块显示器",
        ));
    }
    let source_index = hosts
        .iter()
        .position(|host| !host.boxes.is_empty())
        .ok_or_else(|| {
            windows::core::Error::new(HRESULT(0x80004005u32 as i32), "跨屏自检没有可迁移盒子")
        })?;
    let target_index = (0..hosts.len())
        .find(|index| *index != source_index)
        .expect("已确认至少有两块显示器");

    let (source, target) = two_hosts_mut(hosts, source_index, target_index);
    let source_count = source.boxes.len();
    let target_count = target.boxes.len();
    let moved_id = source.boxes[0].id.clone();
    let source_rect = source.boxes[0].rect;
    source.drag = Some(DragState {
        box_index: 0,
        kind: DragKind::Move,
        start_pointer: (source_rect.left + 24, source_rect.top + 24),
        start_rect: source_rect,
        edge_candidate: None,
    });

    let destination = RectI32::from_xywh(
        target.monitor.work.left + 32,
        target.monitor.work.top + 32,
        source_rect.width(),
        source_rect.height(),
    );
    unsafe {
        source.transfer_drag_to(
            &mut **target as *mut MonitorHost,
            target.monitor.work.left + 64,
            target.monitor.work.top + 64,
            destination,
        )?;
        target.pointer_up(0, 0)?;
        target.graphics.composition.WaitForCommitCompletion()?;
        update_desktop_marquee(Some(RectI32::new(
            target.monitor.bounds.left + 20,
            target.monitor.bounds.top + 20,
            target.monitor.bounds.left + 260,
            target.monitor.bounds.top + 220,
        )))?;
        target.graphics.composition.WaitForCommitCompletion()?;
        update_desktop_marquee(None)?;
        target.graphics.composition.WaitForCommitCompletion()?;
    }

    if source.boxes.len() != source_count - 1
        || target.boxes.len() != target_count + 1
        || target.boxes.last().map(|item| item.id.as_str()) != Some(moved_id.as_str())
    {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "跨屏 visual 迁移后的盒子归属不正确",
        ));
    }
    let moved_index = target_count;
    let work = target.inset_work();
    let original = target.boxes[moved_index].rect;
    let shown = RectI32::from_xywh(work.left, original.top, original.width(), original.height())
        .clamp_inside(work, 0);
    target.boxes[moved_index].rect = shown;
    unsafe {
        target.boxes[moved_index]
            .visual
            .SetOffsetX2(shown.left as f32)?;
        target.boxes[moved_index]
            .visual
            .SetOffsetY2(shown.top as f32)?;
        target.update_window_region();
        target.dock_edge_group(moved_index, &[moved_index], layout::ScreenEdge::Left)?;
        target.finish_edge_animation()?;
    }
    let host_topmost = unsafe {
        GetWindowLongPtrW(
            target.hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
        )
    } & windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST.0 as isize
        != 0;
    let backdrop_topmost = target
        .live_backdrop
        .as_ref()
        .is_none_or(|backdrop| unsafe { backdrop.borrow().is_topmost() });
    if !host_topmost || !backdrop_topmost {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "收边后内容窗口与实时背景没有同时进入全局置顶层",
        ));
    }
    let expected_right = target.local_work().left + dip_to_px(EDGE_REVEAL_DIP, target.dpi);
    let saved = snapshot_boxes()
        .into_iter()
        .find(|item| item.id == moved_id)
        .expect("收边自检盒子应存在于配置快照");
    if target.boxes[moved_index].rect.right != expected_right
        || saved.x.round() as i32 != target.monitor.bounds.left + shown.left
        || saved.y.round() as i32 != target.monitor.bounds.top + shown.top
    {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "收边位置或可见位置持久化不正确",
        ));
    }
    unsafe { target.undock_all_edge_groups()? };
    if target.boxes[moved_index].rect != shown {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "收边恢复未回到原可见位置",
        ));
    }
    let host_topmost = unsafe {
        GetWindowLongPtrW(
            target.hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
        )
    } & windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST.0 as isize
        != 0;
    let backdrop_topmost = target
        .live_backdrop
        .as_ref()
        .is_some_and(|backdrop| unsafe { backdrop.borrow().is_topmost() });
    if host_topmost || backdrop_topmost {
        return Err(windows::core::Error::new(
            HRESULT(0x80004005u32 as i32),
            "收边解除后仍残留全局置顶窗口",
        ));
    }
    eprintln!(
        "跨屏与收边自检通过：{} -> {}，盒子 {} 复用原 surface 并正确收边/恢复",
        source_index, target_index, moved_id
    );
    Ok(())
}

#[cfg(debug_assertions)]
fn two_hosts_mut(
    hosts: &mut [Box<MonitorHost>],
    first: usize,
    second: usize,
) -> (&mut Box<MonitorHost>, &mut Box<MonitorHost>) {
    if first < second {
        let (left, right) = hosts.split_at_mut(second);
        (&mut left[first], &mut right[0])
    } else {
        let (left, right) = hosts.split_at_mut(first);
        (&mut right[0], &mut left[second])
    }
}

impl GraphicsDevice {
    unsafe fn new() -> Result<Self> {
        let mut d3d_device = None;
        unsafe {
            with_context(
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device),
                    None,
                    None,
                ),
                "创建 D3D11 设备",
            )?;
        }
        let d3d_device = d3d_device.expect("D3D11CreateDevice 未返回设备");
        let dxgi_device: IDXGIDevice = with_context(d3d_device.cast(), "获取 DXGI 设备")?;
        let d2d_device = with_context(
            unsafe { D2D1CreateDevice(&dxgi_device, None) },
            "创建 Direct2D 设备",
        )?;
        let composition: IDCompositionDesktopDevice = with_context(
            unsafe { DCompositionCreateDevice3(&d2d_device) },
            "创建 DirectComposition 3 设备",
        )?;
        let text_factory: IDWriteFactory = with_context(
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) },
            "创建 DirectWrite 工厂",
        )?;
        let wic_factory: IWICImagingFactory = with_context(
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) },
            "创建 WIC 图像工厂",
        )?;
        Ok(Self {
            _d3d_device: d3d_device,
            _d2d_device: d2d_device,
            composition,
            text_factory,
            wic_factory,
        })
    }

    unsafe fn text_format(&self, dpi: u32) -> Result<IDWriteTextFormat> {
        let format = unsafe {
            self.text_factory.CreateTextFormat(
                w!("Segoe UI Variable Display"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0 * dpi as f32 / 96.0,
                w!("zh-CN"),
            )?
        };
        unsafe {
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.trim_text(&format)?;
        }
        Ok(format)
    }

    unsafe fn item_text_format(&self, dpi: u32) -> Result<IDWriteTextFormat> {
        let format = unsafe {
            self.text_factory.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0 * dpi as f32 / 96.0,
                w!("zh-CN"),
            )?
        };
        unsafe {
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            self.trim_text(&format)?;
        }
        Ok(format)
    }

    unsafe fn trim_text(&self, format: &IDWriteTextFormat) -> Result<()> {
        unsafe {
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = self.text_factory.CreateEllipsisTrimmingSign(format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                },
                &ellipsis,
            )?;
        }
        Ok(())
    }

    unsafe fn tab_rects(&self, config: &BoxConfig, dpi: u32) -> Result<Vec<RectI32>> {
        let format = unsafe { self.item_text_format(dpi)? };
        let mut left = dip_to_px(2, dpi);
        let mut result = Vec::new();
        for tab in &config.tabs {
            let text: Vec<_> = tab.display_name().encode_utf16().collect();
            let text_layout = unsafe {
                self.text_factory
                    .CreateTextLayout(&text, &format, 10000.0, 1000.0)?
            };
            let mut metrics = Default::default();
            unsafe { text_layout.GetMetrics(&mut metrics)? };
            let width = metrics.widthIncludingTrailingWhitespace.ceil() as i32 + dip_to_px(20, dpi);
            result.push(RectI32::from_xywh(
                left,
                dip_to_px(HEADER_HEIGHT_DIP + 3, dpi),
                width,
                dip_to_px(22, dpi),
            ));
            left += width + dip_to_px(4, dpi);
        }
        Ok(result)
    }
}

impl SelectionOverlay {
    unsafe fn create(graphics: &GraphicsDevice, root: &IDCompositionVisual2) -> Result<Self> {
        let fill_surface = unsafe {
            create_solid_surface(
                graphics,
                D2D1_COLOR_F {
                    r: 0.18,
                    g: 0.66,
                    b: 1.0,
                    a: 0.16,
                },
            )?
        };
        let border_surface = unsafe {
            create_solid_surface(
                graphics,
                D2D1_COLOR_F {
                    r: 0.36,
                    g: 0.78,
                    b: 1.0,
                    a: 0.92,
                },
            )?
        };
        let fill = unsafe { create_content_visual(graphics, root, &fill_surface)? };
        let top = unsafe { create_content_visual(graphics, root, &border_surface)? };
        let right = unsafe { create_content_visual(graphics, root, &border_surface)? };
        let bottom = unsafe { create_content_visual(graphics, root, &border_surface)? };
        let left = unsafe { create_content_visual(graphics, root, &border_surface)? };

        Ok(Self {
            _fill_surface: fill_surface,
            _border_surface: border_surface,
            fill,
            top,
            right,
            bottom,
            left,
        })
    }

    unsafe fn set_global_rect(
        &self,
        global_rect: Option<RectI32>,
        monitor: RectI32,
        dpi: u32,
    ) -> Result<()> {
        let Some(rect) = global_rect.and_then(|rect| rect.intersection(monitor)) else {
            return unsafe { self.set_visible(false) };
        };
        let local = rect.offset(-monitor.left, -monitor.top);
        let border = dip_to_px(1, dpi)
            .max(1)
            .min(local.width().min(local.height()));

        unsafe {
            set_visual_rect(&self.fill, local)?;
            set_visual_rect(
                &self.top,
                RectI32::from_xywh(local.left, local.top, local.width(), border),
            )?;
            set_visual_rect(
                &self.right,
                RectI32::from_xywh(local.right - border, local.top, border, local.height()),
            )?;
            set_visual_rect(
                &self.bottom,
                RectI32::from_xywh(local.left, local.bottom - border, local.width(), border),
            )?;
            set_visual_rect(
                &self.left,
                RectI32::from_xywh(local.left, local.top, border, local.height()),
            )?;
            self.set_visible(true)
        }
    }

    unsafe fn set_visible(&self, visible: bool) -> Result<()> {
        if visible {
            return Ok(());
        }
        for visual in [&self.fill, &self.top, &self.right, &self.bottom, &self.left] {
            unsafe { hide_visual(visual)? };
        }
        Ok(())
    }
}

unsafe fn create_solid_surface(
    graphics: &GraphicsDevice,
    color: D2D1_COLOR_F,
) -> Result<IDCompositionSurface> {
    let surface = unsafe {
        graphics.composition.CreateSurface(
            1,
            1,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )?
    };
    let mut offset = POINT::default();
    let context: ID2D1DeviceContext = unsafe { surface.BeginDraw(None, &mut offset)? };
    unsafe {
        context.Clear(Some(&color));
        surface.EndDraw()?;
    }
    Ok(surface)
}

unsafe fn create_content_visual(
    graphics: &GraphicsDevice,
    root: &IDCompositionVisual2,
    surface: &IDCompositionSurface,
) -> Result<IDCompositionVisual2> {
    let visual = unsafe { graphics.composition.CreateVisual()? };
    unsafe {
        visual.SetContent(surface)?;
        hide_visual(&visual)?;
        // NULL reference 时 false 才是最高层；true 会插到底层。
        root.AddVisual(&visual, false, None)?;
    }
    Ok(visual)
}

unsafe fn hide_visual(visual: &IDCompositionVisual2) -> Result<()> {
    unsafe {
        visual.SetTransform2(&Matrix3x2 {
            M11: 0.0,
            M12: 0.0,
            M21: 0.0,
            M22: 0.0,
            M31: 0.0,
            M32: 0.0,
        })?;
    }
    Ok(())
}

unsafe fn set_visual_rect(visual: &IDCompositionVisual2, rect: RectI32) -> Result<()> {
    unsafe {
        visual.SetOffsetX2(rect.left as f32)?;
        visual.SetOffsetY2(rect.top as f32)?;
        visual.SetTransform2(&Matrix3x2 {
            M11: rect.width().max(1) as f32,
            M12: 0.0,
            M21: 0.0,
            M22: rect.height().max(1) as f32,
            M31: 0.0,
            M32: 0.0,
        })?;
    }
    Ok(())
}

unsafe fn set_visual_clip(visual: &IDCompositionVisual2, width: i32, height: i32) -> Result<()> {
    let clip = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: width.max(1) as f32,
        bottom: height.max(1) as f32,
    };
    unsafe { visual.SetClip2(&clip)? };
    Ok(())
}

fn active_items(config: &BoxConfig, active_tab: usize) -> &[BoxItemConfig] {
    config
        .tabs
        .get(active_tab)
        .map_or(&config.items, |tab| &tab.items)
}

unsafe fn update_box_clip(item: &BoxVisual, dpi: u32) -> Result<()> {
    let radius = (dip_to_px(CORNER_RADIUS_DIP, dpi) as f32)
        .min(item.rect.width() as f32 / 2.0)
        .min(item.rect.height() as f32 / 2.0);
    unsafe {
        item.clip.SetLeft2(0.0)?;
        item.clip.SetTop2(0.0)?;
        item.clip.SetRight2(item.rect.width() as f32)?;
        item.clip.SetBottom2(item.rect.height() as f32)?;
        item.clip.SetTopLeftRadiusX2(radius)?;
        item.clip.SetTopLeftRadiusY2(radius)?;
        item.clip.SetTopRightRadiusX2(radius)?;
        item.clip.SetTopRightRadiusY2(radius)?;
        item.clip.SetBottomLeftRadiusX2(radius)?;
        item.clip.SetBottomLeftRadiusY2(radius)?;
        item.clip.SetBottomRightRadiusX2(radius)?;
        item.clip.SetBottomRightRadiusY2(radius)?;
        item.visual.SetClip(&item.clip)?;
        if let Some(backdrop) = &item.backdrop_visual {
            backdrop.SetOffsetX2(-item.rect.left as f32)?;
            backdrop.SetOffsetY2(-item.rect.top as f32)?;
        }
    }
    Ok(())
}

fn active_items_mut(config: &mut BoxConfig, active_tab: usize) -> &mut Vec<BoxItemConfig> {
    if active_tab < config.tabs.len() {
        &mut config.tabs[active_tab].items
    } else {
        &mut config.items
    }
}

fn marquee_selection(base: &HashSet<String>, hits: HashSet<String>) -> HashSet<String> {
    base.symmetric_difference(&hits).cloned().collect()
}

fn item_tile_rects(
    config: &BoxConfig,
    active_tab: usize,
    width: i32,
    height: i32,
    dpi: u32,
    scroll: i32,
) -> Vec<(usize, RectI32)> {
    if config.is_collapsed {
        return Vec::new();
    }
    layout::visible_items(
        active_items(config, active_tab).len(),
        config.view_mode,
        layout::content_rect(width, height, !config.tabs.is_empty(), dpi),
        scroll,
        dpi,
    )
}

unsafe fn create_slide_animation(
    graphics: &GraphicsDevice,
    start: f32,
    end: f32,
) -> Result<IDCompositionAnimation> {
    let animation = unsafe { graphics.composition.CreateAnimation()? };
    let duration = TAB_TRANSITION_SECONDS as f32;
    let delta = end - start;
    unsafe {
        // smoothstep: start + delta * (3t² - 2t³)，首尾速度均为 0。
        animation.AddCubic(
            0.0,
            start,
            0.0,
            delta * 3.0 / duration.powi(2),
            delta * -2.0 / duration.powi(3),
        )?;
        animation.End(TAB_TRANSITION_SECONDS, end)?;
    }
    Ok(animation)
}

impl MonitorHost {
    unsafe fn context_menu(&mut self, global_x: i32, global_y: i32) -> Result<()> {
        unsafe {
            self.finish_layout_animation()?;
            self.clear_tab_transitions()?;
        }
        let x = global_x - self.monitor.bounds.left;
        let y = global_y - self.monitor.bounds.top;
        let Some(index) = self.boxes.iter().rposition(|item| item.rect.contains(x, y)) else {
            return Ok(());
        };
        let menu_guard = MenuGuard(unsafe { CreatePopupMenu()? });
        let views_guard = MenuGuard(unsafe { CreatePopupMenu()? });
        let styles_guard = MenuGuard(unsafe { CreatePopupMenu()? });
        let menu = menu_guard.0;
        let views = views_guard.0;
        let styles = styles_guard.0;
        let checked = |value: bool| MF_STRING | if value { MF_CHECKED } else { MF_STRING };
        let result = (|| -> Result<i32> {
            unsafe {
                for (mode, label) in [
                    w!("大图标"),
                    w!("中等图标"),
                    w!("小图标"),
                    w!("列表"),
                    w!("详细信息"),
                    w!("平铺"),
                ]
                .into_iter()
                .enumerate()
                {
                    AppendMenuW(
                        views,
                        checked(self.boxes[index].config.view_mode == mode as i32),
                        100 + mode,
                        label,
                    )?;
                }
                AppendMenuW(menu, MF_POPUP, views.0 as usize, w!("查看"))?;
                std::mem::forget(views_guard); // parent menu now owns the submenu
                AppendMenuW(
                    styles,
                    checked(self.material == MaterialStyle::Acrylic),
                    200,
                    w!("半透明磨砂"),
                )?;
                AppendMenuW(
                    styles,
                    checked(self.material == MaterialStyle::Solid),
                    201,
                    w!("实色"),
                )?;
                AppendMenuW(
                    styles,
                    checked(self.material == MaterialStyle::LiquidGlass),
                    207,
                    w!("液态玻璃（预览）"),
                )?;
                if self.live_acrylic {
                    AppendMenuW(styles, MF_SEPARATOR, 0, None)?;
                    AppendMenuW(styles, MF_STRING, 206, w!("调整实时模糊度…"))?;
                }
                AppendMenuW(menu, MF_POPUP, styles.0 as usize, w!("主题样式"))?;
                std::mem::forget(styles_guard);
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, checked(self.box_snap), 202, w!("盒子吸附"))?;
                AppendMenuW(menu, checked(self.resize_follow), 203, w!("联动调整"))?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(
                    menu,
                    MF_STRING,
                    204,
                    if self.boxes[index].config.is_collapsed {
                        w!("展开")
                    } else {
                        w!("收缩")
                    },
                )?;
                AppendMenuW(menu, MF_STRING, 205, w!("刷新图标"))?;
                AppendMenuW(menu, MF_STRING, 311, w!("全选当前内容"))?;
                if !self.boxes[index].selected_ids.is_empty() {
                    AppendMenuW(menu, MF_STRING, 312, w!("移除选中索引…"))?;
                }
                AppendMenuW(menu, MF_STRING, 313, w!("清空当前内容索引…"))?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                for (id, label) in [
                    (300, w!("新建盒子…")),
                    (301, w!("重命名盒子…")),
                    (302, w!("删除盒子…")),
                    (303, w!("新建标签…")),
                ] {
                    AppendMenuW(menu, MF_STRING, id, label)?;
                }
                if !self.boxes[index].config.tabs.is_empty() {
                    for (id, label) in [
                        (304, w!("重命名标签…")),
                        (305, w!("删除空标签")),
                        (306, w!("标签左移")),
                        (307, w!("标签右移")),
                        (309, w!("转换为普通盒子")),
                        (310, w!("按标签拆分盒子…")),
                    ] {
                        AppendMenuW(menu, MF_STRING, id, label)?;
                    }
                } else {
                    AppendMenuW(menu, MF_STRING, 308, w!("转换为标签盒子"))?;
                }
                if self.boxes.len() > 1 {
                    let merge_menu = MenuGuard(CreatePopupMenu()?);
                    for (other, item) in self.boxes.iter().enumerate().filter(|(i, _)| *i != index)
                    {
                        let name: Vec<u16> = item
                            .config
                            .display_name()
                            .encode_utf16()
                            .chain(Some(0))
                            .collect();
                        AppendMenuW(merge_menu.0, MF_STRING, 1000 + other, PCWSTR(name.as_ptr()))?;
                    }
                    AppendMenuW(
                        menu,
                        MF_POPUP,
                        merge_menu.0.0 as usize,
                        w!("合并其他盒子到此处"),
                    )?;
                    std::mem::forget(merge_menu);
                }
                let _ = SetForegroundWindow(self.hwnd);
                let _modal = dialogs::ModalGuard::enter();
                Ok(TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    global_x,
                    global_y,
                    None,
                    self.hwnd,
                    None,
                )
                .0)
            }
        })();
        drop(menu_guard);
        let command = result?;
        #[cfg(debug_assertions)]
        eprintln!("菜单命令：{command}");
        match command {
            command @ (100..=105 | 200..=203 | 207) => unsafe {
                self.apply_setting(command)?;
            },
            204 => unsafe {
                self.toggle_collapse(index)?;
            },
            205 => {
                ICON_CACHE.with(|cache| cache.borrow_mut().clear());
                unsafe {
                    self.redraw_box(index)?;
                    self.graphics.composition.Commit()?;
                }
            }
            206 => unsafe {
                self.adjust_live_blur()?;
            },
            300..=313 | 1000..=9999 => unsafe {
                let tab = self
                    .tab_hit_test(x, y)
                    .map(|(_, tab)| tab)
                    .unwrap_or(self.boxes[index].active_tab);
                self.manage_box(index, tab, command)?;
            },
            _ => {}
        }
        Ok(())
    }

    unsafe fn insert_box(&mut self, config: BoxConfig) -> Result<usize> {
        let rect = RectI32::from_xywh(
            config.x.round() as i32 - self.monitor.bounds.left,
            config.y.round() as i32 - self.monitor.bounds.top,
            config.width.round() as i32,
            config.height.round() as i32,
        )
        .clamp_inside(self.inset_work(), 0);
        let surface = unsafe {
            self.graphics.composition.CreateSurface(
                rect.width() as u32,
                rect.height() as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?
        };
        let visual = unsafe { self.graphics.composition.CreateVisual()? };
        let content_visual = unsafe { self.graphics.composition.CreateVisual()? };
        let clip = unsafe { self.graphics.composition.CreateRectangleClip()? };
        unsafe {
            content_visual.SetContent(&surface)?;
            visual.AddVisual(&content_visual, true, None)?;
            visual.SetOffsetX2(rect.left as f32)?;
            visual.SetOffsetY2(rect.top as f32)?;
            visual.SetClip(&clip)?;
        }
        let index = self.boxes.len();
        self.boxes.push(BoxVisual {
            id: config.id.clone(),
            rect,
            surface,
            visual,
            content_visual,
            clip,
            backdrop_visual: None,
            render_dpi: self.dpi,
            config,
            active_tab: 0,
            selected_ids: HashSet::new(),
            transitions: vec![],
            scroll: 0,
            tab_rects: vec![],
            edge_dock: None,
        });
        unsafe {
            self.redraw_box(index)?;
            self.attach_box_backdrop(index)?;
            let root = self.root.as_ref().expect("missing root");
            if let Some(selection) = &self.box_selection {
                root.AddVisual(&self.boxes[index].visual, false, &selection.fill)?;
            } else {
                root.AddVisual(&self.boxes[index].visual, false, None)?;
            }
            self.update_window_region();
            self.graphics.composition.Commit()?;
        }
        Ok(index)
    }

    unsafe fn remove_box(&mut self, index: usize) -> Result<()> {
        unsafe { self.undock_edge_group_by_index(index)? };
        let item = &self.boxes[index];
        unsafe {
            self.root
                .as_ref()
                .expect("missing root")
                .RemoveVisual(&item.visual)?;
        }
        self.boxes.remove(index);
        unsafe {
            self.update_window_region();
            self.update_edge_topmost()?;
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn manage_box(&mut self, index: usize, tab: usize, command: i32) -> Result<()> {
        if command == 311 {
            let item = &mut self.boxes[index];
            item.selected_ids = active_items(&item.config, item.active_tab)
                .iter()
                .map(|i| i.id.clone())
                .collect();
            unsafe {
                self.redraw_box(index)?;
                self.graphics.composition.Commit()?;
            }
            return Ok(());
        }
        match command {
            312 | 313 => {
                if !dialogs::confirm(
                    self.hwnd,
                    "仅移除当前内容中的索引，不会删除磁盘文件。桌面整理中的条目可能在下次同步时重新出现。继续？",
                ) {
                    return Ok(());
                }
                let item = &mut self.boxes[index];
                let items = active_items_mut(&mut item.config, item.active_tab);
                if command == 313 {
                    items.clear();
                } else {
                    items.retain(|i| !item.selected_ids.contains(&i.id));
                }
                for (order, item) in items.iter_mut().enumerate() {
                    item.order = order as i32;
                }
            }
            300 => {
                if let Some(name) = dialogs::input(self.hwnd, "新建盒子", "新盒子") {
                    let mut config = management::new_box(&name);
                    config.x = (self.monitor.bounds.left
                        + self.boxes[index].rect.left
                        + dip_to_px(30, self.dpi)) as f64;
                    config.y = (self.monitor.bounds.top
                        + self.boxes[index].rect.top
                        + dip_to_px(30, self.dpi)) as f64;
                    config.width = dip_to_px(360, self.dpi) as f64;
                    config.height = dip_to_px(300, self.dpi) as f64;
                    config.expanded_height = config.height;
                    config.view_mode = self.boxes[index].config.view_mode;
                    unsafe {
                        self.insert_box(config)?;
                    }
                }
            }
            301 => {
                if let Some(name) = dialogs::input(
                    self.hwnd,
                    "重命名盒子",
                    self.boxes[index].config.display_name(),
                ) {
                    management::rename_box(&mut self.boxes[index].config, &name);
                }
            }
            302 => {
                // Until tray management is available, retain one access point.
                if self.boxes.len() <= 1
                    && TRAY_ICON
                        .with(|slot| slot.borrow().as_ref().is_none_or(|icon| !icon.available()))
                {
                    dialogs::inform(self.hwnd, "请保留至少一个盒子，避免失去管理入口。");
                    return Ok(());
                }
                if dialogs::confirm(self.hwnd, "删除此盒子及其中的索引？不会删除磁盘中的文件。")
                {
                    unsafe {
                        self.remove_box(index)?;
                    }
                    persist_config_best_effort();
                    return Ok(());
                }
            }
            303 => {
                if let Some(name) = dialogs::input(self.hwnd, "新建标签", "标签") {
                    let item = &mut self.boxes[index];
                    item.active_tab = management::add_tab(&mut item.config, &name);
                }
            }
            304 => {
                if let Some(current) = self.boxes[index].config.tabs.get(tab) {
                    if let Some(name) =
                        dialogs::input(self.hwnd, "重命名标签", current.display_name())
                    {
                        management::rename_tab(&mut self.boxes[index].config.tabs[tab], &name);
                    }
                }
            }
            305 => {
                let item = &mut self.boxes[index];
                if item.config.tabs.len() <= 1 || !item.config.tabs[tab].items.is_empty() {
                    dialogs::inform(self.hwnd, "只能删除空标签，并且至少保留一个标签。");
                    return Ok(());
                }
                item.config.tabs.remove(tab);
                item.active_tab = tab.min(item.config.tabs.len() - 1);
            }
            306 | 307 => {
                let item = &mut self.boxes[index];
                let last = item.config.tabs.len().saturating_sub(1);
                let to = if command == 306 {
                    tab.saturating_sub(1)
                } else {
                    (tab + 1).min(last)
                };
                if management::reorder_tab(&mut item.config, tab, to) {
                    item.active_tab = to;
                }
            }
            308 => management::convert_to_tabs(&mut self.boxes[index].config),
            309 => {
                management::flatten(&mut self.boxes[index].config);
                self.boxes[index].active_tab = 0;
            }
            310 => {
                if dialogs::confirm(
                    self.hwnd,
                    "将每个标签拆分为独立盒子？不会移动磁盘中的文件。",
                ) {
                    let mut config = self.boxes[index].config.clone();
                    config.x = (self.monitor.bounds.left + self.boxes[index].rect.left) as f64;
                    config.y = (self.monitor.bounds.top + self.boxes[index].rect.top) as f64;
                    config.width = self.boxes[index].rect.width() as f64;
                    let pieces = management::split(&config);
                    for piece in pieces {
                        unsafe {
                            self.insert_box(piece)?;
                        }
                    }
                    unsafe {
                        self.remove_box(index)?;
                    }
                    capture_host_placements(self, true);
                    persist_config_best_effort();
                    return Ok(());
                }
            }
            1000..=9999 => {
                let other = (command - 1000) as usize;
                if other < self.boxes.len() && other != index {
                    let source = self.boxes[other].config.clone();
                    management::merge(&mut self.boxes[index].config, source);
                    self.boxes[index].active_tab = self.boxes[index].config.tabs.len() - 1;
                    unsafe {
                        self.redraw_box(index)?;
                        self.remove_box(other)?;
                    }
                    persist_config_best_effort();
                    return Ok(());
                }
            }
            _ => {}
        }
        self.boxes[index].scroll = 0;
        self.boxes[index].selected_ids.clear();
        unsafe {
            self.redraw_box(index)?;
            self.graphics.composition.Commit()?;
        }
        capture_host_placements(self, true);
        persist_config_best_effort();
        Ok(())
    }

    unsafe fn apply_setting(&mut self, command: i32) -> Result<()> {
        let material = match command {
            200 => MaterialStyle::Acrylic,
            201 => MaterialStyle::Solid,
            207 => MaterialStyle::LiquidGlass,
            _ => self.material,
        };
        let value = match command {
            200 | 201 | 207 => material.is_translucent(),
            202 => !self.box_snap,
            203 => !self.resize_follow,
            _ => false,
        };
        let key = match command {
            100..=105 => "globalViewMode",
            200 | 201 | 207 => "useAcrylicStyle",
            202 => "enableBoxSnap",
            203 => "enableResizeFollow",
            _ => return Ok(()),
        };
        let update = |host: &mut MonitorHost| -> Result<()> {
            unsafe {
                host.finish_layout_animation()?;
                match command {
                    100..=105 => {
                        for item in &mut host.boxes {
                            item.config.view_mode = command - 100;
                            item.scroll = 0;
                        }
                    }
                    200 | 201 | 207 => {
                        host.clear_tab_transitions()?;
                        if value && host.backdrop.is_none() && host.live_backdrop.is_none() {
                            let catalog = with_context(
                                WallpaperCatalog::load(&enumerate_monitors()),
                                "读取桌面壁纸",
                            )?;
                            host.backdrop = Some(with_context(
                                host.create_wallpaper_backdrop(&catalog),
                                "创建磨砂背景",
                            )?);
                        } else if !value {
                            host.backdrop = None;
                        }
                        host.material = material;
                        if material == MaterialStyle::LiquidGlass {
                            host.glass_tone = host
                                .backdrop
                                .as_ref()
                                .map(|cache| cache.tone)
                                .unwrap_or_else(|| {
                                    WallpaperCatalog::load(&enumerate_monitors())
                                        .ok()
                                        .map(|catalog| {
                                            cached_wallpaper_tone(
                                                &host.graphics.wic_factory,
                                                &catalog,
                                                host.monitor.bounds,
                                            )
                                        })
                                        .unwrap_or_default()
                                });
                        }
                        for index in 0..host.boxes.len() {
                            host.attach_box_backdrop(index)?;
                        }
                    }
                    202 => host.box_snap = value,
                    203 => host.resize_follow = value,
                    _ => {}
                }
                for index in 0..host.boxes.len() {
                    host.redraw_box(index)?;
                }
                host.graphics.composition.Commit()?;
                Ok(())
            }
        };
        let self_ptr = self as *mut MonitorHost;
        let others = MONITOR_HOSTS.with(|registry| {
            registry
                .borrow()
                .iter()
                .copied()
                .filter(|p| *p != self_ptr && !p.is_null())
                .collect::<Vec<_>>()
        });
        for other in others {
            update(unsafe { &mut *other })?;
        }
        update(self)?;
        CONFIG_PERSISTENCE.with(|slot| {
            if let Some(persistence) = slot.borrow_mut().as_mut() {
                if !persistence.document["settings"].is_object() {
                    persistence.document["settings"] = serde_json::json!({});
                }
                persistence.document["settings"][key] = if (100..=105).contains(&command) {
                    serde_json::json!(command - 100)
                } else {
                    serde_json::json!(value)
                };
                if matches!(command, 200 | 201 | 207) {
                    persistence.document["settings"]["materialStyle"] =
                        serde_json::json!(material.config_value());
                }
            }
        });
        persist_config_best_effort();
        Ok(())
    }

    unsafe fn adjust_live_blur(&mut self) -> Result<()> {
        if !self.live_acrylic {
            dialogs::inform(self.hwnd, "模糊度实时调整仅适用于实时亚克力主题。");
            return Ok(());
        }
        let owner = self.hwnd;
        let initial = self.acrylic_blur_radius.round() as i32;
        let mut preview_error = None;
        let selected = dialogs::slider(
            owner,
            "实时亚克力模糊度",
            initial,
            MIN_BLUR_AMOUNT as i32,
            MAX_BLUR_AMOUNT as i32,
            |value| {
                if preview_error.is_none()
                    && let Err(error) = unsafe { set_live_blur_amount_for_all(value as f32) }
                {
                    preview_error = Some(error);
                }
            },
        );
        if let Some(error) = preview_error {
            return Err(error);
        }
        let Some(value) = selected else {
            return Ok(());
        };
        unsafe { set_live_blur_amount_for_all(value as f32)? };
        CONFIG_PERSISTENCE.with(|slot| {
            if let Some(persistence) = slot.borrow_mut().as_mut() {
                if !persistence.document["settings"].is_object() {
                    persistence.document["settings"] = serde_json::json!({});
                }
                persistence.document["settings"]["acrylicBlurRadius"] = serde_json::json!(value);
            }
        });
        persist_config_best_effort();
        Ok(())
    }

    fn inset_work(&self) -> RectI32 {
        let work = self.local_work();
        let inset = dip_to_px(WORK_AREA_INSET_DIP, self.dpi);
        RectI32::new(
            work.left + inset,
            work.top + inset,
            work.right - inset,
            work.bottom - inset,
        )
    }

    fn local_work(&self) -> RectI32 {
        self.monitor
            .work
            .offset(-self.monitor.bounds.left, -self.monitor.bounds.top)
    }

    unsafe fn update_edge_topmost(&mut self) -> Result<()> {
        let topmost = self.boxes.iter().any(|item| item.edge_dock.is_some());
        // Keep GPU targets top-level. Only edge docking uses global topmost;
        // normal boxes are owned by the desktop rather than parented into it.
        let parent = if topmost {
            HWND::default()
        } else {
            unsafe { desktop_host::find()? }
        };
        if let Some(backdrop) = &self.live_backdrop {
            unsafe {
                backdrop
                    .borrow()
                    .set_desktop_owner(parent, self.monitor.bounds)?
            };
        }
        unsafe { desktop_host::set_owner(self.hwnd, parent, self.monitor.bounds)? };
        self.desktop_attached = !parent.is_invalid();
        if let Some(backdrop) = &self.live_backdrop {
            // Live acrylic owns a second HWND. Both windows must enter the
            // topmost band or the background can be covered while only the
            // content remains visible.
            unsafe {
                if self.desktop_attached {
                    desktop_host::restore_z_order(self.hwnd, parent)?;
                    backdrop
                        .borrow()
                        .show_behind(self.hwnd, !BOXES_HIDDEN.with(|v| v.get()))?;
                } else {
                    backdrop.borrow().set_topmost_behind(self.hwnd, topmost)?;
                }
            }
        } else if topmost || !self.desktop_attached {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(if topmost {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    }),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )?;
            }
        }
        if self.desktop_attached && self.live_backdrop.is_none() {
            unsafe { desktop_host::restore_z_order(self.hwnd, parent)? };
        }
        Ok(())
    }

    fn edge_group_indices(&self, group_id: u32) -> Vec<usize> {
        self.boxes
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                item.edge_dock
                    .filter(|dock| dock.group_id == group_id)
                    .map(|_| index)
            })
            .collect()
    }

    unsafe fn dock_edge_group(
        &mut self,
        seed: usize,
        captured: &[usize],
        edge: layout::ScreenEdge,
    ) -> Result<()> {
        unsafe { self.finish_edge_animation()? };
        if seed >= self.boxes.len() {
            return Ok(());
        }
        let mut indices = captured
            .iter()
            .copied()
            .filter(|index| *index < self.boxes.len())
            .collect::<Vec<_>>();
        if !indices.contains(&seed) {
            indices.push(seed);
        }
        indices.sort_unstable();
        indices.dedup();

        let rects = self.boxes.iter().map(|item| item.rect).collect::<Vec<_>>();
        let (delta_x, delta_y) = layout::edge_hidden_delta(
            &rects,
            &indices,
            edge,
            self.local_work(),
            dip_to_px(EDGE_REVEAL_DIP, self.dpi),
        );
        let group_id = EDGE_GROUP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        for index in indices {
            let shown_rect = self.boxes[index].rect;
            self.boxes[index].edge_dock = Some(EdgeDockState {
                group_id,
                shown_rect,
                hidden_rect: shown_rect.offset(delta_x, delta_y),
                revealed: true,
            });
        }
        unsafe {
            self.update_edge_topmost()?;
            self.begin_edge_animation(group_id, false)?;
        }
        Ok(())
    }

    unsafe fn begin_edge_animation(&mut self, group_id: u32, revealing: bool) -> Result<()> {
        unsafe { self.finish_edge_animation()? };
        let indices = self.edge_group_indices(group_id);
        let mut origins = Vec::with_capacity(indices.len());
        let mut targets = Vec::with_capacity(indices.len());
        for index in indices {
            let origin = self.boxes[index].rect;
            let Some(dock) = self.boxes[index].edge_dock else {
                continue;
            };
            if let Some(state) = self.boxes[index].edge_dock.as_mut() {
                state.revealed = revealing;
            }
            origins.push((index, origin));
            targets.push((
                index,
                if revealing {
                    dock.shown_rect
                } else {
                    dock.hidden_rect
                },
            ));
        }
        if origins.is_empty() {
            return Ok(());
        }
        self.edge_leave_started.remove(&group_id);
        self.edge_animation = Some(EdgeAnimation {
            started: Instant::now(),
            origins,
            targets,
            revealing,
        });
        unsafe {
            SetTimer(Some(self.hwnd), EDGE_ANIMATION_TIMER_ID, 16, None);
            if !revealing {
                let _ = KillTimer(Some(self.hwnd), EDGE_HOVER_TIMER_ID);
            }
        }
        Ok(())
    }

    unsafe fn animate_edge(&mut self, finish: bool) -> Result<()> {
        let Some(animation) = self.edge_animation.take() else {
            return Ok(());
        };
        let progress = if finish {
            1.0
        } else {
            (animation.started.elapsed().as_secs_f64() / EDGE_ANIMATION_SECONDS).min(1.0)
        };
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let lerp =
            |first: i32, second: i32| first + ((second - first) as f64 * eased).round() as i32;
        for ((index, origin), (_, target)) in animation.origins.iter().zip(&animation.targets) {
            if *index >= self.boxes.len() {
                continue;
            }
            let rect = RectI32::new(
                lerp(origin.left, target.left),
                lerp(origin.top, target.top),
                lerp(origin.right, target.right),
                lerp(origin.bottom, target.bottom),
            );
            self.boxes[*index].rect = rect;
            unsafe {
                self.boxes[*index].visual.SetOffsetX2(rect.left as f32)?;
                self.boxes[*index].visual.SetOffsetY2(rect.top as f32)?;
            }
        }
        unsafe {
            self.update_window_region();
            self.graphics.composition.Commit()?;
        }
        if progress >= 1.0 {
            let _ = unsafe { KillTimer(Some(self.hwnd), EDGE_ANIMATION_TIMER_ID) };
            if animation.revealing {
                unsafe {
                    SetTimer(Some(self.hwnd), EDGE_HOVER_TIMER_ID, 100, None);
                }
            } else if !self
                .boxes
                .iter()
                .any(|item| item.edge_dock.is_some_and(|dock| dock.revealed))
            {
                let _ = unsafe { KillTimer(Some(self.hwnd), EDGE_HOVER_TIMER_ID) };
            }
        } else {
            self.edge_animation = Some(animation);
        }
        Ok(())
    }

    unsafe fn finish_edge_animation(&mut self) -> Result<()> {
        unsafe { self.animate_edge(true) }
    }

    unsafe fn handle_edge_hover(&mut self, x: i32, y: i32) -> Result<bool> {
        if self.drag.is_some()
            || self.content_drag.is_some()
            || self.layout_animation.is_some()
            || self.edge_animation.is_some()
        {
            return Ok(false);
        }
        let group_id = self.boxes.iter().rev().find_map(|item| {
            item.rect
                .contains(x, y)
                .then_some(item.edge_dock)
                .flatten()
                .filter(|dock| !dock.revealed)
                .map(|dock| dock.group_id)
        });
        let Some(group_id) = group_id else {
            return Ok(false);
        };
        unsafe { self.begin_edge_animation(group_id, true)? };
        Ok(true)
    }

    unsafe fn edge_hover_tick(&mut self) -> Result<()> {
        if self.drag.is_some()
            || self.content_drag.is_some()
            || self.layout_animation.is_some()
            || self.edge_animation.is_some()
        {
            self.edge_leave_started.clear();
            return Ok(());
        }
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor)? };
        let x = cursor.x - self.monitor.bounds.left;
        let y = cursor.y - self.monitor.bounds.top;
        let padding = dip_to_px(EDGE_HOVER_PADDING_DIP, self.dpi);
        let mut groups = HashSet::new();
        for item in &self.boxes {
            if let Some(dock) = item.edge_dock.filter(|dock| dock.revealed) {
                groups.insert(dock.group_id);
            }
        }
        self.edge_leave_started
            .retain(|group_id, _| groups.contains(group_id));
        for group_id in groups {
            let inside = self.boxes.iter().any(|item| {
                item.edge_dock.is_some_and(|dock| dock.group_id == group_id)
                    && RectI32::new(
                        item.rect.left - padding,
                        item.rect.top - padding,
                        item.rect.right + padding,
                        item.rect.bottom + padding,
                    )
                    .contains(x, y)
            });
            if inside {
                self.edge_leave_started.remove(&group_id);
                continue;
            }
            let started = self
                .edge_leave_started
                .entry(group_id)
                .or_insert_with(Instant::now);
            if started.elapsed().as_secs_f64() >= EDGE_HIDE_DELAY_SECONDS {
                unsafe { self.begin_edge_animation(group_id, false)? };
                return Ok(());
            }
        }
        if self
            .boxes
            .iter()
            .all(|item| !item.edge_dock.is_some_and(|dock| dock.revealed))
        {
            let _ = unsafe { KillTimer(Some(self.hwnd), EDGE_HOVER_TIMER_ID) };
        }
        Ok(())
    }

    unsafe fn undock_edge_group_by_index(&mut self, index: usize) -> Result<()> {
        unsafe { self.finish_edge_animation()? };
        let Some(group_id) = self
            .boxes
            .get(index)
            .and_then(|item| item.edge_dock.map(|dock| dock.group_id))
        else {
            return Ok(());
        };
        for item in &mut self.boxes {
            let Some(dock) = item.edge_dock.filter(|dock| dock.group_id == group_id) else {
                continue;
            };
            item.rect = dock.shown_rect;
            item.edge_dock = None;
            unsafe {
                item.visual.SetOffsetX2(item.rect.left as f32)?;
                item.visual.SetOffsetY2(item.rect.top as f32)?;
            }
        }
        self.edge_leave_started.remove(&group_id);
        unsafe {
            self.update_window_region();
            self.update_edge_topmost()?;
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn undock_all_edge_groups(&mut self) -> Result<()> {
        unsafe { self.finish_edge_animation()? };
        for item in &mut self.boxes {
            if let Some(dock) = item.edge_dock.take() {
                item.rect = dock.shown_rect;
                unsafe {
                    item.visual.SetOffsetX2(item.rect.left as f32)?;
                    item.visual.SetOffsetY2(item.rect.top as f32)?;
                }
            }
        }
        self.edge_leave_started.clear();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), EDGE_HOVER_TIMER_ID);
            self.update_window_region();
            self.update_edge_topmost()?;
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn toggle_collapse(&mut self, index: usize) -> Result<()> {
        unsafe {
            self.undock_edge_group_by_index(index)?;
            self.finish_layout_animation()?;
            self.clear_tab_transitions()?;
        }
        let item = &mut self.boxes[index];
        let collapse = !item.config.is_collapsed;
        let desired = if collapse {
            if item.rect.height() >= dip_to_px(layout::MIN_EXPANDED_HEIGHT, self.dpi) {
                item.config.expanded_height = item.rect.height() as f64;
            }
            dip_to_px(HEADER_HEIGHT_DIP, self.dpi)
        } else {
            (item.config.expanded_height as i32)
                .max(dip_to_px(layout::MIN_EXPANDED_HEIGHT, self.dpi))
        };
        item.config.is_collapsed = false;
        let origins: Vec<_> = self.boxes.iter().map(|item| item.rect).collect();
        let targets = layout::expansion_plan(
            &origins,
            index,
            desired,
            self.inset_work(),
            dip_to_px(SNAP_GAP_DIP, self.dpi),
            dip_to_px(SNAP_THRESHOLD_DIP, self.dpi),
        );
        if !collapse && targets[index].height() < dip_to_px(layout::MIN_EXPANDED_HEIGHT, self.dpi) {
            self.boxes[index].config.is_collapsed = true;
            return Ok(());
        }
        self.layout_animation = Some(LayoutAnimation {
            started: Instant::now(),
            origins,
            targets,
            active: index,
            collapse,
        });
        unsafe {
            SetTimer(Some(self.hwnd), LAYOUT_TIMER_ID, 16, None);
        }
        Ok(())
    }

    unsafe fn animate_layout(&mut self, finish: bool) -> Result<()> {
        let Some(animation) = self.layout_animation.take() else {
            return Ok(());
        };
        let progress = if finish {
            1.0
        } else {
            (animation.started.elapsed().as_secs_f64() / LAYOUT_SECONDS).min(1.0)
        };
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let lerp = |a: i32, b: i32| a + ((b - a) as f64 * eased).round() as i32;
        for index in 0..self.boxes.len() {
            let origin = animation.origins[index];
            let target = animation.targets[index];
            let rect = RectI32::new(
                lerp(origin.left, target.left),
                lerp(origin.top, target.top),
                lerp(origin.right, target.right),
                lerp(origin.bottom, target.bottom),
            );
            let size_changed = self.boxes[index].rect.width() != rect.width()
                || self.boxes[index].rect.height() != rect.height();
            self.boxes[index].rect = rect;
            if progress >= 1.0 && index == animation.active {
                self.boxes[index].config.is_collapsed = animation.collapse;
            }
            unsafe {
                self.boxes[index].visual.SetOffsetX2(rect.left as f32)?;
                self.boxes[index].visual.SetOffsetY2(rect.top as f32)?;
                set_visual_clip(&self.boxes[index].visual, rect.width(), rect.height())?;
                if size_changed || progress >= 1.0 && index == animation.active {
                    self.redraw_box(index)?;
                }
            }
        }
        unsafe {
            self.update_window_region();
            self.graphics.composition.Commit()?;
        }
        if progress >= 1.0 {
            let _ = unsafe { KillTimer(Some(self.hwnd), LAYOUT_TIMER_ID) };
            capture_host_placements(self, true);
            persist_config_best_effort();
        } else {
            self.layout_animation = Some(animation);
        }
        Ok(())
    }

    unsafe fn finish_layout_animation(&mut self) -> Result<()> {
        unsafe { self.animate_layout(true) }
    }

    unsafe fn scroll_at(&mut self, x: i32, y: i32, delta: i32) -> Result<()> {
        if self.drag.is_some()
            || self.content_drag.is_some()
            || self.layout_animation.is_some()
            || self.edge_animation.is_some()
        {
            return Ok(());
        }
        let Some(index) = self.content_hit_test(x, y) else {
            return Ok(());
        };
        let viewport = self.content_bounds(index);
        let item = &mut self.boxes[index];
        let max = layout::max_scroll(
            active_items(&item.config, item.active_tab).len(),
            item.config.view_mode,
            viewport,
            self.dpi,
        );
        let next = (item.scroll - delta * dip_to_px(48, self.dpi) / 120).clamp(0, max);
        if item.scroll != next {
            item.scroll = next;
            unsafe {
                self.redraw_box(index)?;
                self.graphics.composition.Commit()?;
            }
        }
        Ok(())
    }

    unsafe fn create(
        desktop_host: HWND,
        instance: HINSTANCE,
        monitor: MonitorLayout,
        graphics: GraphicsDevice,
        pending_boxes: Vec<BoxConfig>,
        settings: HostSettings,
        backdrops: BackdropResources<'_>,
    ) -> Result<Box<Self>> {
        let _pixels = desktop_host::PhysicalPixels::enter();
        let dpi_watcher =
            WindowGuard(unsafe { desktop_host::create_dpi_watcher(instance, monitor.bounds)? });
        let dpi = unsafe { GetDpiForWindow(dpi_watcher.0) }.max(96);
        let mut host = Box::new(Self {
            hwnd: HWND::default(),
            drop_registration: None,
            dpi,
            _dpi_watcher: dpi_watcher,
            monitor,
            desktop_attached: false,
            graphics,
            target: None,
            root: None,
            backdrop: None,
            live_backdrop: None,
            selection: None,
            box_selection: None,
            boxes: Vec::new(),
            pending_boxes,
            material: settings.material,
            glass_tone: GlassTone::Dark,
            live_acrylic: settings.live_acrylic && backdrops.live.is_some(),
            acrylic_blur_radius: settings
                .acrylic_blur_radius
                .clamp(MIN_BLUR_AMOUNT, MAX_BLUR_AMOUNT),
            box_snap: settings.box_snap,
            resize_follow: settings.resize_follow,
            resize_followers: Vec::new(),
            drag_group: Vec::new(),
            drag: None,
            content_drag: None,
            marquee_base: HashSet::new(),
            layout_animation: None,
            edge_animation: None,
            edge_leave_started: HashMap::new(),
        });

        let origin = POINT {
            x: monitor.bounds.left,
            y: monitor.bounds.top,
        };
        let style = WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
        // The monitor host is desktop furniture, not a normal application window.
        // Keep TOOLWINDOW even while it temporarily runs as an ownerless popup:
        // APPWINDOW forces an unwanted taskbar/Alt+Tab entry whenever desktop
        // parenting is disabled or Explorer is not ready during sign-in.
        let extended_style = WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
        let host_ptr = (&mut *host) as *mut MonitorHost as *const c_void;
        let hwnd = with_context(
            unsafe {
                CreateWindowExW(
                    extended_style,
                    WINDOW_CLASS,
                    w!("DesktopBox Native Monitor Host"),
                    style,
                    origin.x,
                    origin.y,
                    monitor.bounds.width(),
                    monitor.bounds.height(),
                    None,
                    None,
                    Some(instance),
                    Some(host_ptr),
                )
            },
            "创建屏幕宿主 HWND",
        )?;
        host.hwnd = hwnd;
        host.drop_registration = Some(ole_drag::Registration::new(
            hwnd,
            ole_drop_hit,
            queue_ole_drop,
        )?);
        with_context(
            unsafe { host.initialize_composition(backdrops.wallpaper) },
            "绑定屏幕宿主的合成树",
        )?;
        if let Some(runtime) = backdrops.live.filter(|_| host.live_acrylic) {
            match unsafe {
                runtime.create_host(
                    instance,
                    monitor.bounds,
                    host.hwnd,
                    host.dpi,
                    host.acrylic_blur_radius,
                )
            } {
                Ok(mut backdrop) => {
                    with_context(
                        backdrop.sync_boxes(
                            host.boxes.iter().map(|item| (item.id.as_str(), item.rect)),
                        ),
                        "同步实时亚克力盒子",
                    )?;
                    host.live_backdrop = Some(RefCell::new(backdrop));
                }
                Err(_error) => {
                    #[cfg(debug_assertions)]
                    eprintln!("当前屏幕实时背景创建失败，改用静态磨砂：{_error}");
                    host.live_acrylic = false;
                    if let Some(catalog) = backdrops.wallpaper {
                        host.backdrop = unsafe { host.create_wallpaper_backdrop(catalog).ok() };
                        for index in 0..host.boxes.len() {
                            unsafe { host.attach_box_backdrop(index)? };
                        }
                        unsafe { host.graphics.composition.Commit()? };
                    }
                }
            }
        }
        unsafe {
            if let Some(backdrop) = &host.live_backdrop {
                backdrop
                    .borrow()
                    .set_desktop_owner(desktop_host, monitor.bounds)?;
            }
            desktop_host::set_owner(host.hwnd, desktop_host, monitor.bounds)?;
            desktop_host::restore_z_order(host.hwnd, desktop_host)?;
            host.desktop_attached = !desktop_host.is_invalid();
            host.set_visibility(true)?;
        }
        Ok(host)
    }

    unsafe fn initialize_composition(
        &mut self,
        wallpaper: Option<&WallpaperCatalog>,
    ) -> Result<()> {
        let target = with_context(
            unsafe {
                self.graphics
                    .composition
                    .CreateTargetForHwnd(self.hwnd, true)
            },
            "为 HWND 创建 DirectComposition target",
        )?;
        let root = with_context(
            unsafe { self.graphics.composition.CreateVisual() },
            "创建根 visual",
        )?;
        with_context(unsafe { target.SetRoot(&root) }, "设置根 visual")?;

        if self.material.is_translucent() {
            if !self.live_acrylic
                && let Some(catalog) = wallpaper
            {
                self.backdrop = unsafe { self.create_wallpaper_backdrop(catalog).ok() };
            }
            self.selection = Some(with_context(
                unsafe { SelectionOverlay::create(&self.graphics, &root) },
                "创建桌面框选透视层",
            )?);
        }

        if self.material == MaterialStyle::LiquidGlass {
            self.glass_tone = self
                .backdrop
                .as_ref()
                .map(|cache| cache.tone)
                .unwrap_or_else(|| {
                    wallpaper
                        .map(|catalog| unsafe {
                            cached_wallpaper_tone(
                                &self.graphics.wic_factory,
                                catalog,
                                self.monitor.bounds,
                            )
                        })
                        .unwrap_or_default()
                });
        }
        let text_format = with_context(
            unsafe { self.graphics.text_format(self.dpi) },
            "创建标题文字格式",
        )?;
        let item_format = with_context(
            unsafe { self.graphics.item_text_format(self.dpi) },
            "创建条目文字格式",
        )?;
        let draw_context = BoxDrawContext {
            text_factory: &self.graphics.text_factory,
            title_format: &text_format,
            item_format: &item_format,
            wic_factory: &self.graphics.wic_factory,
            material: self.material,
            glass_tone: self.glass_tone,
            dpi: self.dpi,
            layer: BoxSurfaceLayer::Full,
            scroll: 0,
            tab_rects: &[],
        };
        let header_height = dip_to_px(HEADER_HEIGHT_DIP, self.dpi);
        let work_inset = dip_to_px(WORK_AREA_INSET_DIP, self.dpi);
        let minimum_width = dip_to_px(MIN_BOX_WIDTH_DIP, self.dpi);
        for box_config in self.pending_boxes.drain(..) {
            let width = (box_config.width.round() as i32).max(minimum_width);
            let height = if box_config.is_collapsed {
                header_height
            } else {
                (box_config.height.round() as i32).max(header_height)
            };
            let tab_rects = unsafe { self.graphics.tab_rects(&box_config, self.dpi)? };
            let local_x = box_config.x.round() as i32 - self.monitor.bounds.left;
            let local_y = box_config.y.round() as i32 - self.monitor.bounds.top;
            let work_local = RectI32::new(
                self.monitor.work.left - self.monitor.bounds.left,
                self.monitor.work.top - self.monitor.bounds.top,
                self.monitor.work.right - self.monitor.bounds.left,
                self.monitor.work.bottom - self.monitor.bounds.top,
            );
            let rect = RectI32::from_xywh(local_x, local_y, width, height)
                .clamp_inside(work_local, work_inset);
            let surface = with_context(
                unsafe {
                    self.graphics.composition.CreateSurface(
                        rect.width() as u32,
                        rect.height() as u32,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_ALPHA_MODE_PREMULTIPLIED,
                    )
                },
                "创建盒子 GPU surface",
            )?;
            with_context(
                unsafe {
                    draw_box_surface(
                        &surface,
                        rect.width(),
                        rect.height(),
                        &box_config,
                        0,
                        &HashSet::new(),
                        &BoxDrawContext {
                            tab_rects: &tab_rects,
                            ..draw_context
                        },
                    )
                },
                "绘制盒子 GPU surface",
            )?;
            let visual = with_context(
                unsafe { self.graphics.composition.CreateVisual() },
                "创建盒子容器 visual",
            )?;
            let content_visual = with_context(
                unsafe { self.graphics.composition.CreateVisual() },
                "创建盒子内容 visual",
            )?;
            let clip = unsafe { self.graphics.composition.CreateRectangleClip()? };
            unsafe {
                content_visual.SetContent(&surface)?;
                visual.AddVisual(&content_visual, true, None)?;
                visual.SetOffsetX2(rect.left as f32)?;
                visual.SetOffsetY2(rect.top as f32)?;
                visual.SetClip(&clip)?;
                root.AddVisual(&visual, false, None)?;
            }
            self.boxes.push(BoxVisual {
                id: box_config.id.clone(),
                rect,
                surface,
                visual,
                content_visual,
                clip,
                backdrop_visual: None,
                render_dpi: self.dpi,
                config: box_config,
                active_tab: 0,
                selected_ids: HashSet::new(),
                transitions: Vec::new(),
                scroll: 0,
                tab_rects,
                edge_dock: None,
            });
        }

        for index in 0..self.boxes.len() {
            unsafe {
                self.attach_box_backdrop(index)?;
            }
        }
        // 盒内框选层最后加入根 visual，保证选框始终在内容之上；它仍然只由
        // 5 个 1×1 surface 拉伸而成，鼠标移动时不会重绘整块盒子。
        self.box_selection = Some(with_context(
            unsafe { SelectionOverlay::create(&self.graphics, &root) },
            "创建盒内框选层",
        )?);

        self.target = Some(target);
        self.root = Some(root);
        unsafe {
            self.update_window_region();
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn reattach_to_desktop_host(&mut self, desktop: HWND) -> Result<()> {
        if self.boxes.iter().any(|item| item.edge_dock.is_some()) {
            return Ok(());
        }
        if desktop.is_invalid() {
            self.desktop_attached = false;
            return Ok(());
        }
        if let Some(backdrop) = &self.live_backdrop {
            unsafe {
                backdrop
                    .borrow()
                    .set_desktop_owner(desktop, self.monitor.bounds)?
            };
        }
        unsafe { desktop_host::set_owner(self.hwnd, desktop, self.monitor.bounds)? };
        unsafe { desktop_host::restore_z_order(self.hwnd, desktop)? };
        self.desktop_attached = true;
        unsafe { self.set_visibility(!BOXES_HIDDEN.with(|v| v.get()))? };
        Ok(())
    }

    unsafe fn create_wallpaper_backdrop(
        &self,
        catalog: &WallpaperCatalog,
    ) -> Result<BackdropVisual> {
        unsafe { create_wallpaper_cache(&self.graphics, catalog, self.monitor.bounds) }
    }

    unsafe fn attach_box_backdrop(&mut self, index: usize) -> Result<()> {
        let item = &mut self.boxes[index];
        if let Some(old) = item.backdrop_visual.take() {
            unsafe {
                item.visual.RemoveVisual(&old)?;
            }
        }
        let Some(backdrop) = &self.backdrop else {
            return Ok(());
        };
        let visual = unsafe { self.graphics.composition.CreateVisual()? };
        unsafe {
            visual.SetContent(&backdrop._surface)?;
            visual.SetTransform2(&backdrop.scale)?;
            visual.SetOffsetX2(-item.rect.left as f32)?;
            visual.SetOffsetY2(-item.rect.top as f32)?;
            // A null reference has reversed end-of-list semantics in DComp.
            // Use an explicit sibling so wallpaper can never cover the UI.
            item.visual
                .AddVisual(&visual, false, &item.content_visual)?;
        }
        item.backdrop_visual = Some(visual);
        Ok(())
    }

    unsafe fn update_window_region(&self) {
        let combined = unsafe { CreateRectRgn(0, 0, 0, 0) };
        for item in &self.boxes {
            // GDI regions are binary masks. Only DComp owns the visible rounded
            // silhouette, including the wallpaper, so AA pixels survive resizing.
            let _ = unsafe { update_box_clip(item, self.dpi) };
            let region = unsafe {
                CreateRectRgn(
                    item.rect.left,
                    item.rect.top,
                    item.rect.right,
                    item.rect.bottom,
                )
            };
            unsafe {
                CombineRgn(Some(combined), Some(combined), Some(region), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(region.0));
            }
        }
        // 成功后区域归窗口系统所有，不能再 DeleteObject。
        if unsafe { SetWindowRgn(self.hwnd, Some(combined), false) } == 0 {
            let _ = unsafe { DeleteObject(HGDIOBJ(combined.0)) };
        }
        if let Some(backdrop) = &self.live_backdrop {
            let result = backdrop
                .borrow_mut()
                .sync_boxes(self.boxes.iter().map(|item| (item.id.as_str(), item.rect)));
            #[cfg(debug_assertions)]
            if let Err(error) = result {
                eprintln!("同步实时背景失败：{error}");
            }
            #[cfg(not(debug_assertions))]
            let _ = result;
        }
    }

    unsafe fn set_visibility(&self, visible: bool) -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow};
        let _ = unsafe { ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        if let Some(backdrop) = &self.live_backdrop {
            unsafe { backdrop.borrow().show_behind(self.hwnd, visible)? };
        }
        Ok(())
    }

    unsafe fn current_pointer_local(&self, fallback_x: i32, fallback_y: i32) -> (i32, i32) {
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
            (
                cursor.x - self.monitor.bounds.left,
                cursor.y - self.monitor.bounds.top,
            )
        } else {
            (fallback_x, fallback_y)
        }
    }

    unsafe fn set_resize_cursor(&self, x: i32, y: i32) -> Result<bool> {
        let Some((_, kind)) = self.hit_test(x, y) else {
            return Ok(false);
        };
        let cursor_id = match kind {
            DragKind::Resize(edges) if edges.x != 0 && edges.y != 0 => {
                if edges.x == edges.y {
                    IDC_SIZENWSE
                } else {
                    IDC_SIZENESW
                }
            }
            DragKind::Resize(edges) if edges.x != 0 => IDC_SIZEWE,
            DragKind::Resize(_) => IDC_SIZENS,
            _ => return Ok(false),
        };
        let cursor = unsafe { LoadCursorW(None, cursor_id)? };
        let _ = unsafe { SetCursor(Some(cursor)) };
        Ok(true)
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<(usize, DragKind)> {
        let header_height = dip_to_px(HEADER_HEIGHT_DIP, self.dpi);
        self.boxes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, item)| {
                if !item.rect.contains(x, y) {
                    return None;
                }
                let header = y < item.rect.top + header_height;
                if !item.config.is_collapsed
                    && let Some(edges) = layout::resize_hit(item.rect, x, y, self.dpi)
                {
                    Some((index, DragKind::Resize(edges)))
                } else if header {
                    Some((index, DragKind::Move))
                } else {
                    None
                }
            })
    }

    fn tab_hit_test(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let header_height = dip_to_px(HEADER_HEIGHT_DIP, self.dpi);
        let tab_height = dip_to_px(layout::TABS, self.dpi);
        self.boxes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(box_index, item)| {
                if !item.rect.contains(x, y)
                    || item.config.tabs.is_empty()
                    || item.config.is_collapsed
                    || y < item.rect.top + header_height
                    || y >= item.rect.top + header_height + tab_height
                {
                    return None;
                }
                item.tab_rects
                    .iter()
                    .position(|r| r.contains(x - item.rect.left, y - item.rect.top))
                    .map(|index| (box_index, index))
            })
    }

    fn item_hit_test(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        self.boxes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(box_index, item)| {
                if !self.content_bounds(box_index).contains(x, y) {
                    return None;
                }
                let local_x = x - item.rect.left;
                let local_y = y - item.rect.top;
                item_tile_rects(
                    &item.config,
                    item.active_tab,
                    item.rect.width(),
                    item.rect.height(),
                    self.dpi,
                    item.scroll,
                )
                .into_iter()
                .find_map(|(item_index, rect)| {
                    rect.contains(local_x, local_y)
                        .then_some((box_index, item_index))
                })
            })
    }

    fn content_hit_test(&self, x: i32, y: i32) -> Option<usize> {
        self.boxes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, item)| {
                (!item.config.is_collapsed && self.content_bounds(index).contains(x, y))
                    .then_some(index)
            })
    }

    fn content_bounds(&self, box_index: usize) -> RectI32 {
        let item = &self.boxes[box_index];
        layout::content_rect(
            item.rect.width(),
            item.rect.height(),
            !item.config.tabs.is_empty(),
            self.dpi,
        )
        .offset(item.rect.left, item.rect.top)
    }

    unsafe fn redraw_box(&mut self, box_index: usize) -> Result<()> {
        let item = &mut self.boxes[box_index];
        item.tab_rects = unsafe { self.graphics.tab_rects(&item.config, self.dpi)? };
        item.scroll = item.scroll.clamp(
            0,
            layout::max_scroll(
                active_items(&item.config, item.active_tab).len(),
                item.config.view_mode,
                layout::content_rect(
                    item.rect.width(),
                    item.rect.height(),
                    !item.config.tabs.is_empty(),
                    self.dpi,
                ),
                self.dpi,
            ),
        );
        let surface = unsafe {
            self.graphics.composition.CreateSurface(
                item.rect.width() as u32,
                item.rect.height() as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?
        };
        let format = unsafe { self.graphics.text_format(self.dpi)? };
        let item_format = unsafe { self.graphics.item_text_format(self.dpi)? };
        let draw_context = BoxDrawContext {
            text_factory: &self.graphics.text_factory,
            title_format: &format,
            item_format: &item_format,
            wic_factory: &self.graphics.wic_factory,
            material: self.material,
            glass_tone: self.glass_tone,
            dpi: self.dpi,
            layer: BoxSurfaceLayer::Full,
            scroll: item.scroll,
            tab_rects: &item.tab_rects,
        };
        unsafe {
            draw_box_surface(
                &surface,
                item.rect.width(),
                item.rect.height(),
                &item.config,
                item.active_tab,
                &item.selected_ids,
                &draw_context,
            )?;
            item.content_visual.SetContent(&surface)?;
            for transition in item.transitions.drain(..) {
                item.visual.RemoveVisual(&transition.visual)?;
            }
        }
        item.surface = surface;
        item.render_dpi = self.dpi;
        Ok(())
    }

    unsafe fn open_item_at(&self, x: i32, y: i32) -> Result<()> {
        let Some((box_index, item_index)) = self.item_hit_test(x, y) else {
            return Ok(());
        };
        let item = &active_items(
            &self.boxes[box_index].config,
            self.boxes[box_index].active_tab,
        )[item_index];
        if item.target_path.trim().is_empty() {
            return Ok(());
        }
        let path: Vec<u16> = item
            .target_path
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            ShellExecuteW(
                Some(self.hwnd),
                w!("open"),
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            return Err(windows::core::Error::new(
                HRESULT(0x80004005u32 as i32),
                format!("无法打开 {}", item.target_path),
            ));
        }
        Ok(())
    }

    unsafe fn handle_file_drop(&mut self, drop: HDROP) -> Result<()> {
        let result = (|| -> Result<()> {
            let mut point = POINT::default();
            let _ = unsafe { DragQueryPoint(drop, &mut point) };
            let Some(box_index) = self
                .boxes
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, item)| item.rect.contains(point.x, point.y).then_some(index))
            else {
                return Ok(());
            };
            let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
            if count == 0 {
                return Ok(());
            }
            let active_tab = self.boxes[box_index].active_tab;
            let items = active_items_mut(&mut self.boxes[box_index].config, active_tab);
            let mut next_order = items.iter().map(|item| item.order).max().unwrap_or(-1) + 1;
            for index in 0..count {
                let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
                if length == 0 {
                    continue;
                }
                let mut buffer = vec![0u16; length + 1];
                let written = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) } as usize;
                let path = String::from_utf16_lossy(&buffer[..written]);
                let path_object = std::path::Path::new(&path);
                let item_type = if path_object.is_dir() {
                    1
                } else if path_object
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
                {
                    2
                } else {
                    0
                };
                let display_name = if item_type == 1 {
                    path_object.file_name()
                } else {
                    path_object.file_stem()
                }
                .or_else(|| path_object.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
                items.push(BoxItemConfig {
                    id: new_item_id(),
                    item_type,
                    target_path: path,
                    display_name,
                    icon_cache_path: None,
                    order: next_order,
                    ..Default::default()
                });
                next_order += 1;
            }
            unsafe {
                self.redraw_box(box_index)?;
                self.graphics.composition.Commit()?;
            }
            persist_config_best_effort();
            Ok(())
        })();
        unsafe { DragFinish(drop) };
        result
    }

    unsafe fn update_box_marquee(
        &mut self,
        box_index: usize,
        origin: (i32, i32),
        current: (i32, i32),
    ) -> Result<()> {
        let selection = RectI32::between(origin.0, origin.1, current.0, current.1);
        let item = &mut self.boxes[box_index];
        let mut hits = HashSet::new();
        for (item_index, local_rect) in item_tile_rects(
            &item.config,
            item.active_tab,
            item.rect.width(),
            item.rect.height(),
            self.dpi,
            item.scroll,
        ) {
            let host_rect = local_rect.offset(item.rect.left, item.rect.top);
            if host_rect.intersection_area(selection) > 0 {
                hits.insert(
                    active_items(&item.config, item.active_tab)[item_index]
                        .id
                        .clone(),
                );
            }
        }
        let ids = marquee_selection(&self.marquee_base, hits);
        if ids != item.selected_ids {
            item.selected_ids = ids;
            unsafe { self.redraw_box(box_index)? };
        }
        if let Some(overlay) = &self.box_selection {
            let viewport = self.content_bounds(box_index);
            let global = selection
                .intersection(viewport)
                .map(|r| r.offset(self.monitor.bounds.left, self.monitor.bounds.top));
            unsafe { overlay.set_global_rect(global, self.monitor.bounds, self.dpi)? };
        }
        unsafe { self.graphics.composition.Commit()? };
        Ok(())
    }

    unsafe fn pointer_down(&mut self, x: i32, y: i32) -> Result<()> {
        unsafe {
            self.finish_edge_animation()?;
            self.finish_layout_animation()?;
        }
        if self.boxes.iter().any(|item| {
            item.rect.contains(x, y)
                && layout::eye_button(item.rect.width(), self.dpi)
                    .contains(x - item.rect.left, y - item.rect.top)
        }) {
            if let Some(def_view) = unsafe { desktop_def_view() } {
                unsafe {
                    PostMessageW(Some(def_view), WM_COMMAND, WPARAM(0x7073), LPARAM(0))?;
                }
            }
            return Ok(());
        }
        if let Some(index) = self.boxes.iter().rposition(|item| {
            item.rect.contains(x, y)
                && layout::collapse_button(item.rect.width(), self.dpi)
                    .contains(x - item.rect.left, y - item.rect.top)
        }) {
            return unsafe { self.toggle_collapse(index) };
        }
        if let Some((box_index, kind)) = self.hit_test(x, y) {
            unsafe { self.undock_edge_group_by_index(box_index)? };
            if !self.boxes[box_index].transitions.is_empty() {
                unsafe {
                    self.redraw_box(box_index)?;
                    self.graphics.composition.Commit()?;
                }
            }
            self.drag = Some(DragState {
                box_index,
                kind,
                start_pointer: (x, y),
                start_rect: self.boxes[box_index].rect,
                edge_candidate: None,
            });
            self.drag_group = if matches!(kind, DragKind::Move) && self.box_snap {
                layout::attached_group_indices(
                    &self.boxes.iter().map(|item| item.rect).collect::<Vec<_>>(),
                    box_index,
                    dip_to_px(SNAP_GAP_DIP, self.dpi),
                    dip_to_px(2, self.dpi),
                )
            } else {
                vec![box_index]
            };
            self.resize_followers = if let DragKind::Resize(edges) = kind
                && self.box_snap
                && self.resize_follow
            {
                layout::capture_followers(
                    &self
                        .boxes
                        .iter()
                        .map(|item| (item.rect, item.config.is_collapsed))
                        .collect::<Vec<_>>(),
                    box_index,
                    edges,
                    self.dpi,
                )
            } else {
                Vec::new()
            };
            unsafe { SetCapture(self.hwnd) };
            return Ok(());
        }
        if let Some((box_index, tab_index)) = self.tab_hit_test(x, y) {
            unsafe { self.switch_tab(box_index, tab_index)? };
            return Ok(());
        }
        if let Some((box_index, item_index)) = self.item_hit_test(x, y) {
            let id = active_items(
                &self.boxes[box_index].config,
                self.boxes[box_index].active_tab,
            )[item_index]
                .id
                .clone();
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if ctrl {
                if !self.boxes[box_index].selected_ids.remove(&id) {
                    self.boxes[box_index].selected_ids.insert(id.clone());
                }
                unsafe {
                    self.redraw_box(box_index)?;
                    self.graphics.composition.Commit()?;
                }
            } else if !self.boxes[box_index].selected_ids.contains(&id) {
                self.boxes[box_index].selected_ids.clear();
                self.boxes[box_index].selected_ids.insert(id);
                unsafe {
                    self.redraw_box(box_index)?;
                    self.graphics.composition.Commit()?;
                }
            }
            self.content_drag = Some(ContentDragState::Items {
                box_index,
                start_pointer: (x, y),
            });
            unsafe { SetCapture(self.hwnd) };
            return Ok(());
        }
        if let Some(box_index) = self.content_hit_test(x, y) {
            self.marquee_base = if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
                self.boxes[box_index].selected_ids.clone()
            } else {
                self.boxes[box_index].selected_ids.clear();
                HashSet::new()
            };
            unsafe { self.redraw_box(box_index)? };
            self.content_drag = Some(ContentDragState::Marquee {
                box_index,
                origin: (x, y),
                current: (x, y),
            });
            unsafe {
                SetCapture(self.hwnd);
                self.graphics.composition.Commit()?;
            }
        }
        Ok(())
    }

    unsafe fn switch_tab(&mut self, box_index: usize, tab_index: usize) -> Result<()> {
        let item = &mut self.boxes[box_index];
        if tab_index == item.active_tab || tab_index >= item.config.tabs.len() {
            return Ok(());
        }
        let old_tab = item.active_tab;
        item.selected_ids.clear();
        item.scroll = 0;

        let title_format = unsafe { self.graphics.text_format(self.dpi)? };
        let item_format = unsafe { self.graphics.item_text_format(self.dpi)? };
        let render_layer = |tab, layer| -> Result<IDCompositionSurface> {
            let surface = unsafe {
                self.graphics.composition.CreateSurface(
                    item.rect.width() as u32,
                    item.rect.height() as u32,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?
            };
            let draw_context = BoxDrawContext {
                text_factory: &self.graphics.text_factory,
                title_format: &title_format,
                item_format: &item_format,
                wic_factory: &self.graphics.wic_factory,
                material: self.material,
                glass_tone: self.glass_tone,
                dpi: self.dpi,
                layer,
                scroll: 0,
                tab_rects: &item.tab_rects,
            };
            unsafe {
                draw_box_surface(
                    &surface,
                    item.rect.width(),
                    item.rect.height(),
                    &item.config,
                    tab,
                    &item.selected_ids,
                    &draw_context,
                )?;
            }
            Ok(surface)
        };
        let chrome_surface = render_layer(tab_index, BoxSurfaceLayer::Chrome)?;
        let old_surface = render_layer(old_tab, BoxSurfaceLayer::Items)?;
        let new_surface = render_layer(tab_index, BoxSurfaceLayer::Items)?;

        // 背景、标签和边框保持静止；只有透明图标/文字层成对滑动。
        // 避免把整张盒子 surface 的边框和半透明底色一起推入内容区。
        let old_visual = unsafe { self.graphics.composition.CreateVisual()? };
        let new_visual = unsafe { self.graphics.composition.CreateVisual()? };
        let content_top = dip_to_px(HEADER_HEIGHT_DIP + layout::TABS, self.dpi) as f32;
        let content_clip = D2D_RECT_F {
            left: 0.0,
            top: content_top,
            right: item.rect.width() as f32,
            bottom: item.rect.height() as f32,
        };
        let direction = if tab_index > old_tab { 1.0 } else { -1.0 };
        let travel = item.rect.width() as f32 * direction;
        unsafe {
            for transition in item.transitions.drain(..) {
                item.visual.RemoveVisual(&transition.visual)?;
            }
            item.content_visual.SetContent(&chrome_surface)?;
            old_visual.SetContent(&old_surface)?;
            old_visual.SetClip2(&content_clip)?;
            new_visual.SetContent(&new_surface)?;
            new_visual.SetClip2(&content_clip)?;
            // 明确以主内容为参照，保证动画页在主内容上方。
            // https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual-addvisual
            item.visual
                .AddVisual(&old_visual, true, &item.content_visual)?;
            item.visual.AddVisual(&new_visual, true, &old_visual)?;

            let old_animation = create_slide_animation(&self.graphics, 0.0, -travel)?;
            let new_animation = create_slide_animation(&self.graphics, travel, 0.0)?;
            old_visual.SetOffsetX(&old_animation)?;
            new_visual.SetOffsetX(&new_animation)?;
        }
        item.surface = chrome_surface;
        item.active_tab = tab_index;
        item.transitions.push(TransitionLayer {
            _surface: old_surface,
            visual: old_visual,
        });
        item.transitions.push(TransitionLayer {
            _surface: new_surface,
            visual: new_visual,
        });
        unsafe {
            self.graphics.composition.Commit()?;
            SetTimer(
                Some(self.hwnd),
                TAB_TRANSITION_TIMER_ID,
                (TAB_TRANSITION_SECONDS * 1000.0).ceil() as u32 + 30,
                None,
            );
        }
        Ok(())
    }

    unsafe fn clear_tab_transitions(&mut self) -> Result<()> {
        let mut changed = false;
        for index in 0..self.boxes.len() {
            if !self.boxes[index].transitions.is_empty() {
                unsafe { self.redraw_box(index)? };
                changed = true;
            }
        }
        if changed {
            unsafe { self.graphics.composition.Commit()? };
        }
        Ok(())
    }

    fn snap_global_rect(&self, moving_id: &str, moving: RectI32, dpi: u32) -> RectI32 {
        if !self.box_snap {
            return moving;
        }

        let mut neighbors: Vec<RectI32> = self
            .boxes
            .iter()
            .filter(|item| item.id != moving_id)
            .map(|item| {
                item.rect
                    .offset(self.monitor.bounds.left, self.monitor.bounds.top)
            })
            .collect();
        MONITOR_HOSTS.with(|registry| {
            for pointer in registry.borrow().iter().copied() {
                if pointer.is_null() || std::ptr::eq(pointer, self as *const _ as *mut _) {
                    continue;
                }
                let host = unsafe { &*pointer };
                neighbors.extend(host.boxes.iter().filter(|item| item.id != moving_id).map(
                    |item| {
                        item.rect
                            .offset(host.monitor.bounds.left, host.monitor.bounds.top)
                    },
                ));
            }
        });

        snap_rect_to_neighbors(
            moving,
            &neighbors,
            dip_to_px(SNAP_THRESHOLD_DIP, dpi),
            dip_to_px(SNAP_GAP_DIP, dpi),
        )
    }

    unsafe fn pointer_move(&mut self, x: i32, y: i32) -> Result<()> {
        let Some(drag) = self.drag else {
            if let Some(ContentDragState::Items {
                box_index,
                start_pointer,
            }) = self.content_drag
            {
                let threshold = dip_to_px(4, self.dpi);
                if (x - start_pointer.0).abs() >= threshold
                    || (y - start_pointer.1).abs() >= threshold
                {
                    let item = &self.boxes[box_index];
                    let source = FileDragSource {
                        box_id: item.id.clone(),
                        tab_id: item.config.tabs.get(item.active_tab).map(|t| t.id.clone()),
                        items: active_items(&item.config, item.active_tab)
                            .iter()
                            .filter(|i| item.selected_ids.contains(&i.id))
                            .cloned()
                            .collect(),
                    };
                    self.content_drag = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if !source.items.is_empty() {
                        PENDING_FILE_DRAG.with(|slot| *slot.borrow_mut() = Some(source));
                        unsafe {
                            PostMessageW(Some(self.hwnd), START_FILE_DRAG, WPARAM(0), LPARAM(0))?;
                        }
                    }
                }
                return Ok(());
            }
            if let Some(ContentDragState::Marquee {
                box_index, origin, ..
            }) = self.content_drag
            {
                let bounds = self.content_bounds(box_index);
                let current = (
                    x.clamp(bounds.left, bounds.right.saturating_sub(1)),
                    y.clamp(bounds.top, bounds.bottom.saturating_sub(1)),
                );
                self.content_drag = Some(ContentDragState::Marquee {
                    box_index,
                    origin,
                    current,
                });
                unsafe { self.update_box_marquee(box_index, origin, current)? };
            }
            return Ok(());
        };
        let work_inset = dip_to_px(WORK_AREA_INSET_DIP, self.dpi);
        let delta_x = x - drag.start_pointer.0;
        let delta_y = y - drag.start_pointer.1;
        let mut rect = match drag.kind {
            DragKind::Move => RectI32::from_xywh(
                drag.start_rect.left + delta_x,
                drag.start_rect.top + delta_y,
                drag.start_rect.width(),
                drag.start_rect.height(),
            ),
            DragKind::Resize(edges) => layout::resize_rect(
                drag.start_rect,
                edges,
                delta_x,
                delta_y,
                self.inset_work(),
                self.dpi,
            ),
        };

        if matches!(drag.kind, DragKind::Move) {
            let candidate = layout::edge_hide_candidate(
                drag.start_rect,
                rect,
                self.inset_work(),
                dip_to_px(EDGE_TRIGGER_DIP, self.dpi),
                dip_to_px(2, self.dpi),
            );
            if let Some(active_drag) = self.drag.as_mut() {
                active_drag.edge_candidate = candidate;
            }
            let pointer_screen_x = self.monitor.bounds.left.saturating_add(x);
            let pointer_screen_y = self.monitor.bounds.top.saturating_add(y);
            let target = host_at_screen_point(pointer_screen_x, pointer_screen_y, self as *mut _);
            let snap_dpi = target.map_or(self.dpi, |pointer| unsafe { (*pointer).dpi });
            let global_rect = self.snap_global_rect(
                &self.boxes[drag.box_index].id,
                rect.offset(self.monitor.bounds.left, self.monitor.bounds.top),
                snap_dpi,
            );
            if let Some(target) = target {
                return unsafe {
                    self.transfer_drag_to(target, pointer_screen_x, pointer_screen_y, global_rect)
                };
            }
            rect = global_rect.offset(-self.monitor.bounds.left, -self.monitor.bounds.top);
        }

        let work_local = RectI32::new(
            self.monitor.work.left - self.monitor.bounds.left,
            self.monitor.work.top - self.monitor.bounds.top,
            self.monitor.work.right - self.monitor.bounds.left,
            self.monitor.work.bottom - self.monitor.bounds.top,
        );
        rect = rect.clamp_inside(work_local, work_inset);
        if matches!(drag.kind, DragKind::Resize(_)) {
            rect = layout::constrain_for_followers(
                drag.start_rect,
                rect,
                &self.resize_followers,
                self.inset_work(),
                self.dpi,
            );
            for follower in self.resize_followers.clone() {
                let (bounds, collapsed) = layout::follower_rect(
                    follower,
                    drag.start_rect,
                    rect,
                    self.inset_work(),
                    self.dpi,
                );
                let item = &mut self.boxes[follower.index];
                let redraw = item.rect.width() != bounds.width()
                    || item.rect.height() != bounds.height()
                    || item.config.is_collapsed != collapsed;
                if collapsed && !item.config.is_collapsed {
                    item.config.expanded_height = follower.origin.height() as f64;
                }
                item.rect = bounds;
                item.config.is_collapsed = collapsed;
                unsafe {
                    item.visual.SetOffsetX2(bounds.left as f32)?;
                    item.visual.SetOffsetY2(bounds.top as f32)?;
                    set_visual_clip(&item.visual, bounds.width(), bounds.height())?;
                    if redraw {
                        self.redraw_box(follower.index)?;
                    }
                }
            }
        }

        let item = &mut self.boxes[drag.box_index];
        item.rect = rect;
        unsafe {
            item.visual.SetOffsetX2(rect.left as f32)?;
            item.visual.SetOffsetY2(rect.top as f32)?;
            if matches!(drag.kind, DragKind::Resize(_)) {
                // Reflow controls instead of stretching the title, icons and corner radius.
                set_visual_clip(&item.visual, rect.width(), rect.height())?;
                self.redraw_box(drag.box_index)?;
            }
            self.update_window_region();
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn transfer_drag_to(
        &mut self,
        target_ptr: *mut MonitorHost,
        pointer_screen_x: i32,
        pointer_screen_y: i32,
        global_rect: RectI32,
    ) -> Result<()> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        if target_ptr.is_null() || std::ptr::eq(target_ptr, self as *mut _) {
            self.drag = Some(drag);
            return Ok(());
        }

        let target = unsafe { &mut *target_ptr };
        self.drag_group.clear();
        let source_root = self.root.as_ref().expect("源显示器缺少根 visual");
        let target_root = target.root.as_ref().expect("目标显示器缺少根 visual");
        let mut item = self.boxes.remove(drag.box_index);
        unsafe { source_root.RemoveVisual(&item.visual)? };

        let target_work = RectI32::new(
            target.monitor.work.left - target.monitor.bounds.left,
            target.monitor.work.top - target.monitor.bounds.top,
            target.monitor.work.right - target.monitor.bounds.left,
            target.monitor.work.bottom - target.monitor.bounds.top,
        );
        let target_inset = dip_to_px(WORK_AREA_INSET_DIP, target.dpi);
        let target_local = global_rect
            .offset(-target.monitor.bounds.left, -target.monitor.bounds.top)
            .clamp_inside(target_work, target_inset);
        item.rect = target_local;
        unsafe {
            item.visual.SetOffsetX2(target_local.left as f32)?;
            item.visual.SetOffsetY2(target_local.top as f32)?;
            if let Some(selection) = &target.box_selection {
                target_root.AddVisual(&item.visual, false, &selection.fill)?;
            } else {
                target_root.AddVisual(&item.visual, false, None)?;
            }
        }

        let new_index = target.boxes.len();
        target.boxes.push(item);
        unsafe {
            target.attach_box_backdrop(new_index)?;
        }
        target.drag = Some(DragState {
            box_index: new_index,
            kind: drag.kind,
            start_pointer: (
                pointer_screen_x - target.monitor.bounds.left,
                pointer_screen_y - target.monitor.bounds.top,
            ),
            start_rect: target_local,
            edge_candidate: None,
        });
        target.drag_group = vec![new_index];

        unsafe {
            self.update_window_region();
            target.update_window_region();
            SetCapture(target.hwnd);
            self.graphics.composition.Commit()?;
        }
        Ok(())
    }

    unsafe fn pointer_up(&mut self, x: i32, y: i32) -> Result<()> {
        let drag = self.drag.take();
        let content_drag = self.content_drag.take();
        let _ = unsafe { ReleaseCapture() };
        let Some(drag) = drag else {
            if let Some(content_drag) = content_drag {
                if let Some(overlay) = &self.box_selection {
                    unsafe { overlay.set_visible(false)? };
                }
                match content_drag {
                    ContentDragState::Marquee {
                        box_index,
                        origin,
                        current,
                    } => unsafe {
                        self.update_box_marquee(box_index, origin, current)?;
                        if let Some(overlay) = &self.box_selection {
                            overlay.set_visible(false)?;
                        }
                        self.graphics.composition.Commit()?;
                    },
                    ContentDragState::Items {
                        box_index,
                        start_pointer,
                    } => {
                        let threshold = dip_to_px(4, self.dpi);
                        if (x - start_pointer.0).abs() >= threshold
                            || (y - start_pointer.1).abs() >= threshold
                        {
                            let global_x = self.monitor.bounds.left + x;
                            let global_y = self.monitor.bounds.top + y;
                            if let Some((target, target_index)) =
                                box_at_screen_point(global_x, global_y)
                            {
                                unsafe {
                                    move_selected_items_between_boxes(
                                        self as *mut _,
                                        box_index,
                                        target,
                                        target_index,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
            self.marquee_base.clear();
            return Ok(());
        };
        let drag_group = std::mem::take(&mut self.drag_group);
        if matches!(drag.kind, DragKind::Move)
            && let Some(edge) = drag.edge_candidate
        {
            unsafe { self.dock_edge_group(drag.box_index, &drag_group, edge)? };
            capture_host_placements(self, true);
            persist_config_best_effort();
            return Ok(());
        }
        let needs_redraw = matches!(drag.kind, DragKind::Resize(_))
            || self.boxes[drag.box_index].render_dpi != self.dpi;
        if needs_redraw {
            if matches!(drag.kind, DragKind::Resize(edges) if edges.y != 0)
                && self.boxes[drag.box_index].rect.height()
                    < dip_to_px(layout::MIN_EXPANDED_HEIGHT, self.dpi)
            {
                self.boxes[drag.box_index].config.expanded_height = drag.start_rect.height() as f64;
                return unsafe { self.toggle_collapse(drag.box_index) };
            }
            self.boxes[drag.box_index].config.expanded_height =
                self.boxes[drag.box_index].rect.height() as f64;
            unsafe { self.redraw_box(drag.box_index)? };
            let item = &mut self.boxes[drag.box_index];
            unsafe {
                item.visual.SetTransform2(&Matrix3x2 {
                    M11: 1.0,
                    M12: 0.0,
                    M21: 0.0,
                    M22: 1.0,
                    M31: 0.0,
                    M32: 0.0,
                })?;
                set_visual_clip(&item.visual, item.rect.width(), item.rect.height())?;
            }
            unsafe { self.graphics.composition.Commit()? };
        }
        capture_host_placements(self, true);
        persist_config_best_effort();
        Ok(())
    }
}

fn new_item_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = ITEM_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("native-{}-{nanos:x}-{sequence:x}", std::process::id())
}

fn box_at_screen_point(x: i32, y: i32) -> Option<(*mut MonitorHost, usize)> {
    MONITOR_HOSTS.with(|registry| {
        for pointer in registry.borrow().iter().copied().rev() {
            if pointer.is_null() {
                continue;
            }
            let host = unsafe { &*pointer };
            for (index, item) in host.boxes.iter().enumerate().rev() {
                let global = item
                    .rect
                    .offset(host.monitor.bounds.left, host.monitor.bounds.top);
                if global.contains(x, y) {
                    return Some((pointer, index));
                }
            }
        }
        None
    })
}

fn take_selected_items(item: &mut BoxVisual) -> Vec<BoxItemConfig> {
    let selected = item.selected_ids.clone();
    if selected.is_empty() {
        return Vec::new();
    }
    let active_tab = item.active_tab;
    let original = std::mem::take(active_items_mut(&mut item.config, active_tab));
    let mut retained = Vec::with_capacity(original.len());
    let mut moved = Vec::new();
    for value in original {
        if selected.contains(&value.id) {
            moved.push(value);
        } else {
            retained.push(value);
        }
    }
    *active_items_mut(&mut item.config, active_tab) = retained;
    item.selected_ids.clear();
    moved
}

fn append_items(item: &mut BoxVisual, mut moved: Vec<BoxItemConfig>) {
    let active_tab = item.active_tab;
    let target = active_items_mut(&mut item.config, active_tab);
    let first_order = target.iter().map(|entry| entry.order).max().unwrap_or(-1) + 1;
    for (offset, entry) in moved.iter_mut().enumerate() {
        entry.order = first_order.saturating_add(offset as i32);
    }
    target.extend(moved);
}

unsafe fn move_selected_items_between_boxes(
    source_pointer: *mut MonitorHost,
    source_index: usize,
    target_pointer: *mut MonitorHost,
    target_index: usize,
) -> Result<()> {
    if source_pointer.is_null() || target_pointer.is_null() {
        return Ok(());
    }
    if std::ptr::eq(source_pointer, target_pointer) {
        if source_index == target_index {
            return Ok(());
        }
        let host = unsafe { &mut *source_pointer };
        if source_index >= host.boxes.len() || target_index >= host.boxes.len() {
            return Ok(());
        }
        let moved = take_selected_items(&mut host.boxes[source_index]);
        if moved.is_empty() {
            return Ok(());
        }
        append_items(&mut host.boxes[target_index], moved);
        unsafe {
            host.redraw_box(source_index)?;
            host.redraw_box(target_index)?;
            host.graphics.composition.Commit()?;
        }
    } else {
        let source = unsafe { &mut *source_pointer };
        let target = unsafe { &mut *target_pointer };
        if source_index >= source.boxes.len() || target_index >= target.boxes.len() {
            return Ok(());
        }
        let moved = take_selected_items(&mut source.boxes[source_index]);
        if moved.is_empty() {
            return Ok(());
        }
        append_items(&mut target.boxes[target_index], moved);
        unsafe {
            source.redraw_box(source_index)?;
            target.redraw_box(target_index)?;
            source.graphics.composition.Commit()?;
        }
    }
    persist_config_best_effort();
    Ok(())
}

fn persist_config_best_effort() {
    #[cfg(debug_assertions)]
    if std::env::var_os("DESKTOPBOX_NATIVE_CROSS_MONITOR_SELF_TEST").is_some() {
        return;
    }
    match save_config_snapshot() {
        Ok(()) => {
            LAST_CONFIG_SAVE_ERROR.with(|slot| slot.borrow_mut().take());
            CONFIG_SAVE_ERROR.with(|slot| slot.borrow_mut().take());
        }
        Err(error) => {
            #[cfg(debug_assertions)]
            eprintln!("保存配置失败：{error}");
            let new_error = LAST_CONFIG_SAVE_ERROR.with(|slot| {
                let mut previous = slot.borrow_mut();
                if previous.as_ref() == Some(&error) {
                    false
                } else {
                    *previous = Some(error.clone());
                    true
                }
            });
            if new_error {
                CONFIG_SAVE_ERROR.with(|slot| *slot.borrow_mut() = Some(error));
                let listener = SHELL_LISTENER.with(|slot| HWND(slot.get() as *mut _));
                if !listener.is_invalid() {
                    unsafe {
                        let _ = PostMessageW(
                            Some(listener),
                            CONFIG_SAVE_ERROR_MESSAGE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        }
    }
}

unsafe fn draw_wallpaper_surface(
    surface: &IDCompositionSurface,
    wic_factory: &IWICImagingFactory,
    catalog: &WallpaperCatalog,
    monitor: RectI32,
    cache_width: i32,
    cache_height: i32,
) -> Result<GlassTone> {
    let mut update_offset = POINT::default();
    let context: ID2D1DeviceContext = unsafe { surface.BeginDraw(None, &mut update_offset)? };
    let mut guard = SurfaceDrawGuard {
        surface,
        ended: false,
    };
    let target = unsafe { context.GetTarget()? };
    let bitmap = unsafe {
        context.CreateBitmap(
            D2D_SIZE_U {
                width: cache_width as u32,
                height: cache_height as u32,
            },
            None,
            0,
            &D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            },
        )?
    };
    unsafe {
        context.SetTarget(&bitmap);
        context.SetTransform(&Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        });
        context.Clear(Some(&colorref_to_d2d(catalog.background)));
    }

    let fallback = GlassTone::from_color(colorref_to_material(catalog.background));
    let draw_result = if let Some(entry) = catalog.entry_for(monitor) {
        unsafe {
            draw_wallpaper_image(
                &context,
                wic_factory,
                entry,
                catalog,
                monitor,
                cache_width,
                cache_height,
            )
        }
    } else {
        Ok(fallback)
    };
    unsafe {
        context.SetTarget(&target);
        context.SetTransform(&Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: update_offset.x as f32,
            M32: update_offset.y as f32,
        });
        // Bake blur once into the shared low-resolution surface. Attaching a
        // full-screen DComp effect to every box multiplied backing allocations.
        let blur = context.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, &bitmap, true);
        blur.SetValue(
            0,
            D2D1_PROPERTY_TYPE_FLOAT,
            &(28.0f32 / 3.0 / BACKDROP_DOWNSAMPLE as f32).to_ne_bytes(),
        )?;
        blur.SetValue(
            2,
            D2D1_PROPERTY_TYPE_ENUM,
            &D2D1_BORDER_MODE_HARD.0.to_ne_bytes(),
        )?;
        context.DrawImage(
            &blur.GetOutput()?,
            None,
            None,
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
    }
    unsafe { guard.finish()? };
    Ok(draw_result.unwrap_or(fallback))
}

unsafe fn draw_wallpaper_image(
    context: &ID2D1DeviceContext,
    wic_factory: &IWICImagingFactory,
    entry: &WallpaperEntry,
    catalog: &WallpaperCatalog,
    monitor: RectI32,
    cache_width: i32,
    cache_height: i32,
) -> Result<GlassTone> {
    if !entry.path.is_file() {
        return Ok(GlassTone::from_color(colorref_to_material(
            catalog.background,
        )));
    }
    let converter = unsafe { load_wallpaper_source(wic_factory, entry)? };
    let bitmap = unsafe { context.CreateBitmapFromWicBitmap(&converter, None)? };
    let mut image_width = 0;
    let mut image_height = 0;
    unsafe { converter.GetSize(&mut image_width, &mut image_height)? };
    let tone = unsafe {
        sample_wallpaper_source_tone(
            wic_factory,
            &converter,
            catalog,
            monitor,
            cache_width,
            cache_height,
        )
    }
    .unwrap_or_else(|_| GlassTone::from_color(colorref_to_material(catalog.background)));
    if image_width == 0 || image_height == 0 {
        return Ok(tone);
    }

    let full_destination = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: cache_width as f32,
        bottom: cache_height as f32,
    };
    let full_source = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: image_width as f32,
        bottom: image_height as f32,
    };

    if catalog.position == DWPOS_TILE {
        let tile_width = (image_width as f32 / BACKDROP_DOWNSAMPLE as f32).max(1.0);
        let tile_height = (image_height as f32 / BACKDROP_DOWNSAMPLE as f32).max(1.0);
        let mut y = 0.0;
        while y < cache_height as f32 {
            let mut x = 0.0;
            while x < cache_width as f32 {
                let destination = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + tile_width,
                    bottom: y + tile_height,
                };
                unsafe {
                    context.DrawBitmap(
                        &bitmap,
                        Some(&destination),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&full_source),
                        None,
                    );
                }
                x += tile_width;
            }
            y += tile_height;
        }
        return Ok(tone);
    }

    let (destination, source) = wallpaper_draw_rects(
        catalog.position,
        image_width as f32,
        image_height as f32,
        full_destination,
        monitor,
        catalog.virtual_bounds,
    );
    unsafe {
        context.DrawBitmap(
            &bitmap,
            Some(&destination),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            Some(&source),
            None,
        );
    }
    Ok(tone)
}

unsafe fn load_wallpaper_source(
    wic_factory: &IWICImagingFactory,
    entry: &WallpaperEntry,
) -> Result<IWICFormatConverter> {
    let path: Vec<u16> = entry
        .path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let decoder = unsafe {
        wic_factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )?
    };
    let frame = unsafe { decoder.GetFrame(0)? };
    let converter = unsafe { wic_factory.CreateFormatConverter()? };
    unsafe {
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
    }
    Ok(converter)
}

/// Uses a transient 16x16 WIC thumbnail of the wallpaper, never a screen
/// capture or GPU readback. Called only when the shared wallpaper is rebuilt.
unsafe fn sample_wallpaper_source_tone(
    factory: &IWICImagingFactory,
    source: &IWICFormatConverter,
    catalog: &WallpaperCatalog,
    monitor: RectI32,
    cache_width: i32,
    cache_height: i32,
) -> Result<GlassTone> {
    let background = colorref_to_material(catalog.background);
    let mut width = 0;
    let mut height = 0;
    unsafe { source.GetSize(&mut width, &mut height)? };
    if width == 0 || height == 0 {
        return Ok(GlassTone::from_color(background));
    }
    let bounds = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: cache_width as f32,
        bottom: cache_height as f32,
    };
    let (destination, sample) = wallpaper_draw_rects(
        catalog.position,
        width as f32,
        height as f32,
        bounds,
        monitor,
        catalog.virtual_bounds,
    );
    let (sample, coverage) = if catalog.position == DWPOS_TILE {
        (
            D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: width as f32,
                bottom: height as f32,
            },
            1.0,
        )
    } else {
        visible_wallpaper_sample(destination, sample, bounds)
    };
    if coverage <= 0.0 {
        return Ok(GlassTone::from_color(background));
    }
    let left = (sample.left.floor() as i32).clamp(0, width.min(i32::MAX as u32) as i32 - 1);
    let top = (sample.top.floor() as i32).clamp(0, height.min(i32::MAX as u32) as i32 - 1);
    let right = (sample.right.ceil() as i32).clamp(left + 1, width.min(i32::MAX as u32) as i32);
    let bottom = (sample.bottom.ceil() as i32).clamp(top + 1, height.min(i32::MAX as u32) as i32);
    unsafe {
        let clipper = factory.CreateBitmapClipper()?;
        clipper.Initialize(
            source,
            &WICRect {
                X: left,
                Y: top,
                Width: right - left,
                Height: bottom - top,
            },
        )?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, 16, 16, WICBitmapInterpolationModeFant)?;
        let mut pixels = [0u8; 16 * 16 * 4];
        scaler.CopyPixels(std::ptr::null(), 16 * 4, &mut pixels)?;
        Ok(GlassTone::from_color(wallpaper_sample_mean(
            &pixels, background, coverage,
        )))
    }
}

unsafe fn cached_wallpaper_tone(
    factory: &IWICImagingFactory,
    catalog: &WallpaperCatalog,
    monitor: RectI32,
) -> GlassTone {
    let fallback = GlassTone::from_color(colorref_to_material(catalog.background));
    let Some(entry) = catalog.entry_for(monitor) else {
        return fallback;
    };
    unsafe {
        load_wallpaper_source(factory, entry)
            .and_then(|source| {
                sample_wallpaper_source_tone(
                    factory,
                    &source,
                    catalog,
                    monitor,
                    ((monitor.width() + BACKDROP_DOWNSAMPLE - 1) / BACKDROP_DOWNSAMPLE).max(1),
                    ((monitor.height() + BACKDROP_DOWNSAMPLE - 1) / BACKDROP_DOWNSAMPLE).max(1),
                )
            })
            .unwrap_or(fallback)
    }
}

fn wallpaper_sample_mean(pixels: &[u8], background: Color, coverage: f32) -> Color {
    let count = pixels.len() / 4;
    if count == 0 {
        return background;
    }
    let mut channels = [0.0f32; 3];
    for pixel in pixels.chunks_exact(4) {
        let remaining = 1.0 - pixel[3] as f32 / 255.0;
        channels[0] += pixel[2] as f32 / 255.0 + background.r * remaining;
        channels[1] += pixel[1] as f32 / 255.0 + background.g * remaining;
        channels[2] += pixel[0] as f32 / 255.0 + background.b * remaining;
    }
    let coverage = coverage.clamp(0.0, 1.0);
    let blend = |mean: f32, base: f32| mean / count as f32 * coverage + base * (1.0 - coverage);
    Color {
        r: blend(channels[0], background.r),
        g: blend(channels[1], background.g),
        b: blend(channels[2], background.b),
        a: 1.0,
    }
}

fn visible_wallpaper_sample(
    destination: D2D_RECT_F,
    source: D2D_RECT_F,
    bounds: D2D_RECT_F,
) -> (D2D_RECT_F, f32) {
    let left = destination.left.max(bounds.left);
    let top = destination.top.max(bounds.top);
    let right = destination.right.min(bounds.right);
    let bottom = destination.bottom.min(bounds.bottom);
    let dw = (destination.right - destination.left).max(f32::EPSILON);
    let dh = (destination.bottom - destination.top).max(f32::EPSILON);
    let sx = (source.right - source.left) / dw;
    let sy = (source.bottom - source.top) / dh;
    let coverage = (right - left).max(0.0) * (bottom - top).max(0.0)
        / ((bounds.right - bounds.left) * (bounds.bottom - bounds.top)).max(f32::EPSILON);
    (
        D2D_RECT_F {
            left: source.left + (left - destination.left) * sx,
            top: source.top + (top - destination.top) * sy,
            right: source.left + (right - destination.left) * sx,
            bottom: source.top + (bottom - destination.top) * sy,
        },
        coverage.clamp(0.0, 1.0),
    )
}

fn wallpaper_draw_rects(
    position: DESKTOP_WALLPAPER_POSITION,
    image_width: f32,
    image_height: f32,
    destination: D2D_RECT_F,
    monitor: RectI32,
    virtual_bounds: RectI32,
) -> (D2D_RECT_F, D2D_RECT_F) {
    let destination_width = destination.right - destination.left;
    let destination_height = destination.bottom - destination.top;
    let full_source = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: image_width,
        bottom: image_height,
    };

    if position == DWPOS_SPAN {
        let virtual_width = virtual_bounds.width().max(1) as f32;
        let virtual_height = virtual_bounds.height().max(1) as f32;
        return (
            destination,
            D2D_RECT_F {
                left: (monitor.left - virtual_bounds.left) as f32 / virtual_width * image_width,
                top: (monitor.top - virtual_bounds.top) as f32 / virtual_height * image_height,
                right: (monitor.right - virtual_bounds.left) as f32 / virtual_width * image_width,
                bottom: (monitor.bottom - virtual_bounds.top) as f32 / virtual_height
                    * image_height,
            },
        );
    }
    if position == DWPOS_STRETCH {
        return (destination, full_source);
    }
    if position == DWPOS_CENTER {
        let width = image_width / BACKDROP_DOWNSAMPLE as f32;
        let height = image_height / BACKDROP_DOWNSAMPLE as f32;
        let left = destination.left + (destination_width - width) / 2.0;
        let top = destination.top + (destination_height - height) / 2.0;
        return (
            D2D_RECT_F {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            full_source,
        );
    }
    if position == DWPOS_FIT {
        let scale = (destination_width / image_width).min(destination_height / image_height);
        let width = image_width * scale;
        let height = image_height * scale;
        let left = destination.left + (destination_width - width) / 2.0;
        let top = destination.top + (destination_height - height) / 2.0;
        return (
            D2D_RECT_F {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            full_source,
        );
    }

    // Fill（及未知值）保持目标完全覆盖，通过居中裁剪源图匹配屏幕纵横比。
    let source_aspect = image_width / image_height;
    let destination_aspect = destination_width / destination_height.max(1.0);
    let source = if source_aspect > destination_aspect {
        let width = image_height * destination_aspect;
        let left = (image_width - width) / 2.0;
        D2D_RECT_F {
            left,
            top: 0.0,
            right: left + width,
            bottom: image_height,
        }
    } else {
        let height = image_width / destination_aspect.max(f32::EPSILON);
        let top = (image_height - height) / 2.0;
        D2D_RECT_F {
            left: 0.0,
            top,
            right: image_width,
            bottom: top + height,
        }
    };
    (destination, source)
}

fn colorref_to_d2d(color: COLORREF) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (color.0 & 0xff) as f32 / 255.0,
        g: ((color.0 >> 8) & 0xff) as f32 / 255.0,
        b: ((color.0 >> 16) & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

fn colorref_to_material(color: COLORREF) -> Color {
    Color::rgb8(
        (color.0 & 0xff) as u8,
        ((color.0 >> 8) & 0xff) as u8,
        ((color.0 >> 16) & 0xff) as u8,
        1.0,
    )
}

unsafe fn create_wallpaper_cache(
    graphics: &GraphicsDevice,
    catalog: &WallpaperCatalog,
    bounds: RectI32,
) -> Result<BackdropVisual> {
    let cache_width = ((bounds.width() + BACKDROP_DOWNSAMPLE - 1) / BACKDROP_DOWNSAMPLE).max(1);
    let cache_height = ((bounds.height() + BACKDROP_DOWNSAMPLE - 1) / BACKDROP_DOWNSAMPLE).max(1);
    let surface = unsafe {
        graphics.composition.CreateSurface(
            cache_width as u32,
            cache_height as u32,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )?
    };
    let tone = unsafe {
        draw_wallpaper_surface(
            &surface,
            &graphics.wic_factory,
            catalog,
            bounds,
            cache_width,
            cache_height,
        )?
    };
    Ok(BackdropVisual {
        _surface: surface,
        tone,
        scale: Matrix3x2 {
            M11: bounds.width() as f32 / cache_width as f32,
            M12: 0.0,
            M21: 0.0,
            M22: bounds.height() as f32 / cache_height as f32,
            M31: 0.0,
            M32: 0.0,
        },
    })
}

fn material_color(color: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

/// Only called when drawing a changed chrome surface, never on an idle timer.
unsafe fn vertical_gradient(
    context: &ID2D1DeviceContext,
    height: f32,
    stops: &[(f32, f32)],
) -> Result<ID2D1LinearGradientBrush> {
    unsafe { vertical_color_gradient(context, height, Color::white(1.0), stops) }
}

unsafe fn vertical_color_gradient(
    context: &ID2D1DeviceContext,
    height: f32,
    color: Color,
    stops: &[(f32, f32)],
) -> Result<ID2D1LinearGradientBrush> {
    let target: ID2D1RenderTarget = context.cast()?;
    let stops: Vec<_> = stops
        .iter()
        .map(|&(position, alpha)| D2D1_GRADIENT_STOP {
            position,
            color: material_color(Color { a: alpha, ..color }),
        })
        .collect();
    unsafe {
        let collection =
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        target.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: 0.0 },
                endPoint: Vector2 {
                    X: 0.0,
                    Y: height.max(1.0),
                },
            },
            None,
            &collection,
        )
    }
}

unsafe fn draw_box_surface(
    surface: &IDCompositionSurface,
    width: i32,
    height: i32,
    box_config: &BoxConfig,
    active_tab: usize,
    selected_ids: &HashSet<String>,
    draw: &BoxDrawContext<'_>,
) -> Result<()> {
    let mut update_offset = POINT::default();
    let context: ID2D1DeviceContext = with_context(
        unsafe { surface.BeginDraw(None, &mut update_offset) },
        "打开 DComp surface 绘制会话",
    )?;
    let mut draw_guard = SurfaceDrawGuard {
        surface,
        ended: false,
    };
    let transform = Matrix3x2 {
        M11: 1.0,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0,
        M31: update_offset.x as f32,
        M32: update_offset.y as f32,
    };
    unsafe {
        context.SetTransform(&transform);
        context.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
    }

    if draw.layer == BoxSurfaceLayer::Items {
        // 图标层透明，不包含亚克力底色、标题、边线或缩放手柄。
        let result = unsafe {
            draw_box_content(
                &context,
                box_config,
                active_tab,
                selected_ids,
                draw,
                width,
                height,
            )
        };
        let end_result = unsafe { draw_guard.finish() };
        return result.and(end_result);
    }

    let palette = draw.palette();
    let body_color = material_color(palette.body);
    let body = with_context(
        unsafe { context.CreateSolidColorBrush(&body_color, None) },
        "创建主体画刷",
    )?;
    let header_color = material_color(palette.header);
    let header = with_context(
        unsafe { context.CreateSolidColorBrush(&header_color, None) },
        "创建标题栏画刷",
    )?;
    let border_color = material_color(palette.border);
    let border = with_context(
        unsafe { context.CreateSolidColorBrush(&border_color, None) },
        "创建边框画刷",
    )?;
    let accent = with_context(
        unsafe {
            context.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 96.0 / 255.0,
                    g: 205.0 / 255.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )
        },
        "创建强调色画刷",
    )?;
    let text = with_context(
        unsafe { context.CreateSolidColorBrush(&material_color(palette.primary_ink), None) },
        "创建文字画刷",
    )?;

    let corner_radius = dip_to_px(CORNER_RADIUS_DIP, draw.dpi) as f32;
    let header_height = dip_to_px(HEADER_HEIGHT_DIP, draw.dpi) as f32;
    let border_width = 1.0;
    let dot_x = 18.5 * draw.dpi as f32 / 96.0;
    let dot_y = dip_to_px(22, draw.dpi) as f32;
    let dot_radius = 4.5 * draw.dpi as f32 / 96.0;
    let text_left = dip_to_px(32, draw.dpi) as f32;
    let text_right_inset = dip_to_px(74, draw.dpi) as f32;
    let text_vertical_inset = dip_to_px(4, draw.dpi) as f32;
    let captions = MaterialTextPainter::new(&context, draw)?;

    let outer = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: 0.5,
            top: 0.5,
            right: width as f32 - 0.5,
            bottom: height as f32 - 0.5,
        },
        radiusX: (corner_radius - 0.5).max(0.0),
        radiusY: (corner_radius - 0.5).max(0.0),
    };
    unsafe {
        if draw.material == MaterialStyle::LiquidGlass {
            // One shared background, separate tint regions. The header is not
            // another acrylic layer and does not inherit the content tint.
            if height as f32 > header_height {
                context.PushAxisAlignedClip(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: header_height,
                        right: width as f32,
                        bottom: height as f32,
                    },
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                context.FillRoundedRectangle(&outer, &body);
                context.PopAxisAlignedClip();
            }
        } else {
            context.FillRoundedRectangle(&outer, &body);
        }
        // Clip the full rounded card to the header. Its lower edge stays square
        // when expanded; when collapsed it shares the card's bottom corners.
        context.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: width as f32,
                bottom: header_height.min(height as f32),
            },
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
        context.FillRoundedRectangle(&outer, &header);
        context.PopAxisAlignedClip();
        if palette.top_sheen > 0.0 {
            let sheen = vertical_gradient(
                &context,
                header_height,
                &[(0.0, palette.top_sheen), (0.48, 0.012), (1.0, 0.0)],
            )?;
            context.FillRoundedRectangle(&outer, &sheen);
        }
        context.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: dot_x, Y: dot_y },
                radiusX: dot_radius,
                radiusY: dot_radius,
            },
            &accent,
        );
        captions.draw(
            draw.title_format,
            &text,
            box_config.display_name(),
            D2D_RECT_F {
                left: text_left,
                top: text_vertical_inset,
                right: width as f32 - text_right_inset,
                bottom: header_height - text_vertical_inset,
            },
        )?;
        draw_box_content(
            &context,
            box_config,
            active_tab,
            selected_ids,
            draw,
            width,
            height,
        )?;
        draw_header_buttons(&context, width, box_config.is_collapsed, draw.dpi, palette)?;
        if !box_config.is_collapsed && height > dip_to_px(HEADER_HEIGHT_DIP, draw.dpi) {
            let edge = dip_to_px(5, draw.dpi) as f32;
            let step = dip_to_px(5, draw.dpi) as f32;
            let stroke = (draw.dpi as f32 / 96.0).max(1.0);
            for index in 1..=2 {
                let length = step * index as f32;
                context.DrawLine(
                    Vector2 {
                        X: width as f32 - edge - length,
                        Y: height as f32 - edge,
                    },
                    Vector2 {
                        X: width as f32 - edge,
                        Y: height as f32 - edge - length,
                    },
                    &border,
                    stroke,
                    None,
                );
            }
        }
        // Single physical-pixel outline is always last: no child covers it.
        if draw.material == MaterialStyle::LiquidGlass {
            let rim = vertical_color_gradient(
                &context,
                height as f32,
                palette.border,
                &[
                    (0.0, palette.rim_top),
                    (0.16, 0.095),
                    (0.65, 0.045),
                    (1.0, palette.rim_bottom),
                ],
            )?;
            context.DrawRoundedRectangle(&outer, &rim, border_width, None);
        } else {
            context.DrawRoundedRectangle(&outer, &border, border_width, None);
        }
        with_context(draw_guard.finish(), "提交 DComp surface")?;
    }
    Ok(())
}

unsafe fn draw_box_content(
    context: &ID2D1DeviceContext,
    box_config: &BoxConfig,
    active_tab: usize,
    selected_ids: &HashSet<String>,
    draw: &BoxDrawContext<'_>,
    width: i32,
    height: i32,
) -> Result<()> {
    if box_config.is_collapsed || height <= dip_to_px(HEADER_HEIGHT_DIP, draw.dpi) {
        return Ok(());
    }

    let text_brush = unsafe {
        context.CreateSolidColorBrush(&material_color(draw.palette().primary_ink), None)?
    };
    let secondary_brush = unsafe {
        context.CreateSolidColorBrush(&material_color(draw.palette().secondary_ink), None)?
    };
    let captions = MaterialTextPainter::new(context, draw)?;
    let active_tab_brush =
        unsafe { context.CreateSolidColorBrush(&material_color(draw.palette().tab_fill), None)? };
    let fallback_brush = unsafe {
        context.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 0.25,
                g: 0.62,
                b: 0.88,
                a: 0.92,
            },
            None,
        )?
    };

    let header_height = dip_to_px(HEADER_HEIGHT_DIP, draw.dpi);
    let tab_height = if box_config.tabs.is_empty() {
        0
    } else {
        dip_to_px(layout::TABS, draw.dpi)
    };
    if tab_height > 0 && draw.layer != BoxSurfaceLayer::Items {
        let strip_brush = unsafe {
            context.CreateSolidColorBrush(&material_color(draw.palette().tab_strip), None)?
        };
        unsafe {
            context.FillRectangle(
                &D2D_RECT_F {
                    left: 1.0,
                    top: header_height as f32,
                    right: width as f32 - 1.0,
                    bottom: (header_height + tab_height) as f32,
                },
                &strip_brush,
            );
        }
        for (index, tab) in box_config.tabs.iter().enumerate() {
            let Some(tab_rect) = draw.tab_rects.get(index) else {
                break;
            };
            let left = tab_rect.left;
            if left >= width - dip_to_px(4, draw.dpi) {
                break;
            }
            let right = tab_rect.right.min(width - dip_to_px(4, draw.dpi));
            let rect = D2D_RECT_F {
                left: left as f32,
                top: tab_rect.top as f32,
                right: right as f32,
                bottom: tab_rect.bottom as f32,
            };
            if index == active_tab {
                unsafe {
                    context.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect,
                            radiusX: dip_to_px(6, draw.dpi) as f32,
                            radiusY: dip_to_px(6, draw.dpi) as f32,
                        },
                        &active_tab_brush,
                    );
                }
            }
            captions.draw(
                draw.item_format,
                if index == active_tab {
                    &text_brush
                } else {
                    &secondary_brush
                },
                tab.display_name(),
                rect,
            )?;
        }
    }

    if draw.layer == BoxSurfaceLayer::Chrome {
        return Ok(());
    }
    let items = active_items(box_config, active_tab);
    let viewport = layout::content_rect(width, height, !box_config.tabs.is_empty(), draw.dpi);
    let metrics = layout::item_metrics(box_config.view_mode, viewport.width(), draw.dpi);
    let icon_size = metrics.icon;
    let name_format = if box_config.view_mode == 1 {
        Some(unsafe { detail_text_format(draw.text_factory, draw.dpi, 11.0)? })
    } else {
        None
    };
    let name_format = name_format.as_ref().unwrap_or(draw.item_format);
    let detail_format = if matches!(box_config.view_mode, 4 | 5) {
        Some(unsafe { detail_text_format(draw.text_factory, draw.dpi, 9.0)? })
    } else {
        None
    };
    let selected_fill = unsafe {
        context.CreateSolidColorBrush(&material_color(draw.palette().selection_fill), None)?
    };
    let selected_border = unsafe {
        context.CreateSolidColorBrush(&material_color(draw.palette().selection_border), None)?
    };
    unsafe {
        context.PushAxisAlignedClip(&as_d2d_rect(viewport), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    for (visual_index, tile) in
        item_tile_rects(box_config, active_tab, width, height, draw.dpi, draw.scroll)
    {
        let item = &items[visual_index];
        let tile_left = tile.left;
        let tile_top = tile.top;
        let tile_width = tile.width();
        let tile_height = tile.height();
        let icon_left = if metrics.horizontal {
            tile_left + dip_to_px(10, draw.dpi)
        } else {
            tile_left + (tile_width - icon_size) / 2
        };
        let icon_top = if metrics.horizontal {
            tile_top + (tile_height - icon_size) / 2
        } else {
            tile_top + dip_to_px(12, draw.dpi)
        };
        let icon_rect = D2D_RECT_F {
            left: icon_left as f32,
            top: icon_top as f32,
            right: (icon_left + icon_size) as f32,
            bottom: (icon_top + icon_size) as f32,
        };
        if selected_ids.contains(&item.id) {
            let selection_inset = dip_to_px(2, draw.dpi) as f32;
            let selected_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: tile_left as f32 + selection_inset,
                    top: tile_top as f32 + selection_inset,
                    right: tile.right as f32 - selection_inset,
                    bottom: tile.bottom as f32 - selection_inset,
                },
                radiusX: dip_to_px(7, draw.dpi) as f32,
                radiusY: dip_to_px(7, draw.dpi) as f32,
            };
            unsafe {
                context.FillRoundedRectangle(&selected_rect, &selected_fill);
                context.DrawRoundedRectangle(
                    &selected_rect,
                    &selected_border,
                    1.5 * draw.dpi as f32 / 96.0,
                    None,
                );
            }
        }
        let drew_icon = unsafe {
            draw_cached_icon(context, draw.wic_factory, item, icon_rect).unwrap_or(false)
        };
        if !drew_icon {
            unsafe {
                context.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: icon_rect,
                        radiusX: dip_to_px(10, draw.dpi) as f32,
                        radiusY: dip_to_px(10, draw.dpi) as f32,
                    },
                    &fallback_brush,
                );
            }
            let fallback = item.display_name.chars().next().unwrap_or('?').to_string();
            draw_centered_text(context, draw.item_format, &text_brush, &fallback, icon_rect);
        }
        unsafe {
            let _ = name_format.SetTextAlignment(if metrics.horizontal {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_CENTER
            });
        }
        captions.draw(
            name_format,
            &text_brush,
            &item.display_name,
            D2D_RECT_F {
                left: if metrics.horizontal {
                    (icon_left + icon_size + dip_to_px(8, draw.dpi)) as f32
                } else {
                    (tile_left + dip_to_px(8, draw.dpi)) as f32
                },
                top: if box_config.view_mode == 5 {
                    (tile_top + dip_to_px(10, draw.dpi)) as f32
                } else if metrics.horizontal {
                    tile_top as f32
                } else {
                    (icon_top + icon_size + dip_to_px(6, draw.dpi)) as f32
                },
                right: (tile_left + tile_width
                    - dip_to_px(
                        if box_config.view_mode == 4 && tile_width > dip_to_px(300, draw.dpi) {
                            184
                        } else {
                            8
                        },
                        draw.dpi,
                    )) as f32,
                bottom: if box_config.view_mode == 5 {
                    (tile_top + dip_to_px(28, draw.dpi)) as f32
                } else if metrics.horizontal {
                    tile.bottom as f32
                } else {
                    (icon_top + icon_size + dip_to_px(24, draw.dpi)) as f32
                },
            },
        )?;
        if let Some(format) = &detail_format {
            let (modified, size) = if box_config.view_mode == 5 {
                let left = icon_left + icon_size + dip_to_px(8, draw.dpi);
                (
                    RectI32::new(
                        left,
                        tile.top + dip_to_px(29, draw.dpi),
                        tile.right - dip_to_px(8, draw.dpi),
                        tile.top + dip_to_px(42, draw.dpi),
                    ),
                    RectI32::new(
                        left,
                        tile.top + dip_to_px(44, draw.dpi),
                        tile.right - dip_to_px(8, draw.dpi),
                        tile.top + dip_to_px(57, draw.dpi),
                    ),
                )
            } else {
                (
                    RectI32::new(
                        tile.right - dip_to_px(176, draw.dpi),
                        tile.top,
                        tile.right - dip_to_px(76, draw.dpi),
                        tile.bottom,
                    ),
                    RectI32::new(
                        tile.right - dip_to_px(68, draw.dpi),
                        tile.top,
                        tile.right - dip_to_px(8, draw.dpi),
                        tile.bottom,
                    ),
                )
            };
            if box_config.view_mode == 5 || tile_width > dip_to_px(300, draw.dpi) {
                captions.draw(
                    format,
                    &secondary_brush,
                    item.modified_text.as_deref().unwrap_or(""),
                    as_d2d_rect(modified),
                )?;
                captions.draw(
                    format,
                    &secondary_brush,
                    item.size_text.as_deref().unwrap_or(""),
                    as_d2d_rect(size),
                )?;
            }
        }
    }
    unsafe {
        context.PopAxisAlignedClip();
        let _ = draw
            .item_format
            .SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    let max_scroll = layout::max_scroll(items.len(), box_config.view_mode, viewport, draw.dpi);
    if max_scroll > 0 {
        let track_height = (viewport.height() - dip_to_px(8, draw.dpi)).max(1);
        let thumb_height = ((track_height as f32 * viewport.height() as f32
            / (viewport.height() + max_scroll) as f32) as i32)
            .max(dip_to_px(18, draw.dpi))
            .min(track_height);
        let top = viewport.top
            + dip_to_px(4, draw.dpi)
            + (track_height - thumb_height) * draw.scroll.clamp(0, max_scroll) / max_scroll;
        let thumb = D2D1_ROUNDED_RECT {
            rect: as_d2d_rect(RectI32::from_xywh(
                width - dip_to_px(4, draw.dpi),
                top,
                dip_to_px(2, draw.dpi),
                thumb_height,
            )),
            radiusX: 2.0,
            radiusY: 2.0,
        };
        unsafe {
            context.FillRoundedRectangle(&thumb, &secondary_brush);
        }
    }
    Ok(())
}

/// A sub-DIP glyph contour, not a caption plate. The same layout is reused for
/// all four edge passes. No effects, extra surfaces, sampling or idle work.
struct MaterialTextPainter<'a> {
    context: &'a ID2D1DeviceContext,
    factory: &'a IDWriteFactory,
    shadow: Option<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush>,
    dpi: u32,
}

fn text_shadow_offsets(dpi: u32) -> [Vector2; 4] {
    let radius = 0.60 * dpi.max(1) as f32 / 96.0;
    [
        Vector2 { X: -radius, Y: 0.0 },
        Vector2 { X: radius, Y: 0.0 },
        Vector2 { X: 0.0, Y: -radius },
        Vector2 { X: 0.0, Y: radius },
    ]
}

impl<'a> MaterialTextPainter<'a> {
    fn new(context: &'a ID2D1DeviceContext, draw: &BoxDrawContext<'a>) -> Result<Self> {
        let color = draw.palette().text_shadow;
        let shadow = if color.a > 0.0 {
            Some(unsafe { context.CreateSolidColorBrush(&material_color(color), None)? })
        } else {
            None
        };
        Ok(Self {
            context,
            factory: draw.text_factory,
            shadow,
            dpi: draw.dpi,
        })
    }

    fn draw(
        &self,
        format: &IDWriteTextFormat,
        ink: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        text: &str,
        rect: D2D_RECT_F,
    ) -> Result<()> {
        let Some(shadow) = &self.shadow else {
            draw_centered_text(self.context, format, ink, text, rect);
            return Ok(());
        };
        if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
            return Ok(());
        }
        let utf16: Vec<_> = text.encode_utf16().collect();
        unsafe {
            let layout = self.factory.CreateTextLayout(
                &utf16,
                format,
                rect.right - rect.left,
                rect.bottom - rect.top,
            )?;
            self.context
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            for offset in text_shadow_offsets(self.dpi) {
                self.context.DrawTextLayout(
                    Vector2 {
                        X: rect.left + offset.X,
                        Y: rect.top + offset.Y,
                    },
                    &layout,
                    shadow,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            self.context.DrawTextLayout(
                Vector2 {
                    X: rect.left,
                    Y: rect.top,
                },
                &layout,
                ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            self.context.PopAxisAlignedClip();
        }
        Ok(())
    }
}

fn draw_centered_text(
    context: &ID2D1DeviceContext,
    format: &IDWriteTextFormat,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    text: &str,
    rect: D2D_RECT_F,
) {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        context.DrawText(
            &utf16,
            format,
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn detail_text_format(
    factory: &IDWriteFactory,
    dpi: u32,
    size: f32,
) -> Result<IDWriteTextFormat> {
    let format = unsafe {
        factory.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size * dpi as f32 / 96.0,
            w!("zh-CN"),
        )?
    };
    unsafe {
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = factory.CreateEllipsisTrimmingSign(&format)?;
        format.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            },
            &ellipsis,
        )?;
    }
    Ok(format)
}

fn as_d2d_rect(rect: RectI32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left as f32,
        top: rect.top as f32,
        right: rect.right as f32,
        bottom: rect.bottom as f32,
    }
}

unsafe fn draw_header_buttons(
    context: &ID2D1DeviceContext,
    width: i32,
    collapsed: bool,
    dpi: u32,
    palette: Palette,
) -> Result<()> {
    let fill =
        unsafe { context.CreateSolidColorBrush(&material_color(palette.button_fill), None)? };
    let edge =
        unsafe { context.CreateSolidColorBrush(&material_color(palette.button_border), None)? };
    let ink = unsafe { context.CreateSolidColorBrush(&material_color(palette.button_ink), None)? };
    let shadow = if palette.text_shadow.a > 0.0 {
        Some(unsafe { context.CreateSolidColorBrush(&material_color(palette.text_shadow), None)? })
    } else {
        None
    };
    let s = dpi as f32 / 96.0;
    for (index, r) in [
        layout::collapse_button(width, dpi),
        layout::eye_button(width, dpi),
    ]
    .into_iter()
    .enumerate()
    {
        let rr = D2D1_ROUNDED_RECT {
            rect: as_d2d_rect(r),
            radiusX: 6.0 * s,
            radiusY: 6.0 * s,
        };
        let cx = (r.left + r.right) as f32 / 2.0;
        let cy = (r.top + r.bottom) as f32 / 2.0;
        unsafe {
            context.FillRoundedRectangle(&rr, &fill);
            context.DrawRoundedRectangle(&rr, &edge, s, None);
            let glyph = HeaderGlyph {
                index,
                cx,
                cy,
                scale: s,
                collapsed,
            };
            if let Some(shadow) = &shadow {
                glyph.draw(context, shadow, 1.0 * s);
            }
            glyph.draw(context, &ink, 0.0);
        }
    }
    Ok(())
}

struct HeaderGlyph {
    index: usize,
    cx: f32,
    cy: f32,
    scale: f32,
    collapsed: bool,
}

impl HeaderGlyph {
    unsafe fn draw(
        &self,
        context: &ID2D1DeviceContext,
        ink: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
        extra_stroke: f32,
    ) {
        let s = self.scale;
        unsafe {
            if self.index == 0 {
                let direction = if self.collapsed { 1.0 } else { -1.0 };
                let middle = Vector2 {
                    X: self.cx,
                    Y: self.cy + 2.5 * s * direction,
                };
                context.DrawLine(
                    Vector2 {
                        X: self.cx - 6.0 * s,
                        Y: self.cy - 2.5 * s * direction,
                    },
                    middle,
                    ink,
                    1.8 * s + extra_stroke,
                    None,
                );
                context.DrawLine(
                    middle,
                    Vector2 {
                        X: self.cx + 6.0 * s,
                        Y: self.cy - 2.5 * s * direction,
                    },
                    ink,
                    1.8 * s + extra_stroke,
                    None,
                );
            } else {
                for (x, y) in [(7.0, 4.5), (2.0, 2.0)] {
                    context.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: self.cx,
                                Y: self.cy,
                            },
                            radiusX: x * s,
                            radiusY: y * s,
                        },
                        ink,
                        1.4 * s + extra_stroke,
                        None,
                    );
                }
            }
        }
    }
}

unsafe fn desktop_def_view() -> Option<HWND> {
    unsafe extern "system" fn callback(hwnd: HWND, param: LPARAM) -> BOOL {
        if let Ok(child) = unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) }
        {
            unsafe {
                *(param.0 as *mut HWND) = child;
            }
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut result = HWND::default();
    let _ = unsafe { EnumWindows(Some(callback), LPARAM(&mut result as *mut HWND as isize)) };
    (!result.is_invalid()).then_some(result)
}

unsafe fn draw_cached_icon(
    context: &ID2D1DeviceContext,
    wic_factory: &IWICImagingFactory,
    item: &BoxItemConfig,
    destination: D2D_RECT_F,
) -> Result<bool> {
    let key = format!(
        "{}\n{}",
        item.target_path,
        item.icon_cache_path.as_deref().unwrap_or("")
    );
    let cached = ICON_CACHE.with(|cache| cache.borrow_mut().get(&key));
    let bitmap = if let Some(cached) = cached {
        cached
    } else {
        // Cache failures too: inaccessible paths must not hit Shell on every frame.
        let loaded = unsafe { load_icon_bitmap(context, wic_factory, item) }.unwrap_or(None);
        ICON_CACHE.with(|cache| cache.borrow_mut().insert(key, loaded.clone()));
        loaded
    };
    let Some(bitmap) = bitmap else {
        return Ok(false);
    };
    unsafe {
        context.DrawBitmap(
            &bitmap,
            Some(&destination),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
    }
    Ok(true)
}

unsafe fn load_icon_bitmap(
    context: &ID2D1DeviceContext,
    wic_factory: &IWICImagingFactory,
    item: &BoxItemConfig,
) -> Result<Option<ID2D1Bitmap1>> {
    let cached_path = item
        .icon_cache_path
        .as_deref()
        .map(PathBuf::from)
        .and_then(|path| {
            if path.is_file() {
                return Some(path);
            }
            let file_name = path.file_name()?;
            let packaged = std::env::current_exe()
                .ok()?
                .parent()?
                .join("icons")
                .join(file_name);
            packaged.is_file().then_some(packaged)
        });
    if let Some(path) = cached_path {
        let path: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let decoder = unsafe {
            wic_factory.CreateDecoderFromFilename(
                PCWSTR(path.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )?
        };
        let frame = unsafe { decoder.GetFrame(0)? };
        let converter = unsafe { wic_factory.CreateFormatConverter()? };
        unsafe {
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
        }
        let bitmap = unsafe { context.CreateBitmapFromWicBitmap(&converter, None)? };
        return Ok(Some(bitmap));
    }

    if item.target_path.trim().is_empty()
        || item.target_path.starts_with("::")
        || item.target_path.starts_with("http://")
        || item.target_path.starts_with("https://")
    {
        return Ok(None);
    }
    let target: Vec<u16> = item
        .target_path
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        SHGetFileInfoW(
            PCWSTR(target.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if found == 0 || info.hIcon.is_invalid() {
        return Ok(None);
    }
    let wic_bitmap = unsafe { wic_factory.CreateBitmapFromHICON(info.hIcon) };
    let _ = unsafe { DestroyIcon(info.hIcon) };
    let wic_bitmap = wic_bitmap?;
    let converter = unsafe { wic_factory.CreateFormatConverter()? };
    unsafe {
        converter.Initialize(
            &wic_bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
    }
    let bitmap = unsafe { context.CreateBitmapFromWicBitmap(&converter, None)? };
    Ok(Some(bitmap))
}

unsafe fn install_desktop_mouse_hook(instance: HINSTANCE) -> Result<MouseHookGuard> {
    let hook = unsafe {
        SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(desktop_mouse_hook_proc),
            Some(instance),
            0,
        )?
    };
    Ok(MouseHookGuard(hook))
}

unsafe extern "system" fn desktop_mouse_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 && !lparam.0.eq(&0) {
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        match wparam.0 as u32 {
            WM_LBUTTONDOWN => {
                let tracking = is_desktop_point(event.pt);
                DESKTOP_MARQUEE.with(|state| {
                    *state.borrow_mut() = DesktopMarqueeState {
                        tracking,
                        origin: event.pt,
                    };
                });
                if tracking {
                    let _ = unsafe { update_desktop_marquee(None) };
                }
            }
            WM_MOUSEMOVE => {
                let rect = DESKTOP_MARQUEE.with(|state| {
                    let state = *state.borrow();
                    state.tracking.then(|| {
                        RectI32::between(state.origin.x, state.origin.y, event.pt.x, event.pt.y)
                    })
                });
                if let Some(rect) = rect {
                    let _ = unsafe { update_desktop_marquee(Some(rect)) };
                }
            }
            WM_LBUTTONUP => {
                let was_tracking = DESKTOP_MARQUEE.with(|state| {
                    let mut state = state.borrow_mut();
                    let tracking = state.tracking;
                    state.tracking = false;
                    tracking
                });
                if was_tracking {
                    let _ = unsafe { update_desktop_marquee(None) };
                }
            }
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_desktop_point(point: POINT) -> bool {
    let mut hwnd = unsafe { WindowFromPoint(point) };
    for _ in 0..8 {
        if hwnd.is_invalid() {
            return false;
        }
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process_id)) };
        if process_id == std::process::id() {
            return false;
        }

        let mut class_name = [0u16; 64];
        let length = unsafe { GetClassNameW(hwnd, &mut class_name) };
        let class_name = String::from_utf16_lossy(&class_name[..length.max(0) as usize]);
        if matches!(
            class_name.as_str(),
            "SysListView32" | "SHELLDLL_DefView" | "WorkerW" | "Progman"
        ) {
            return true;
        }
        let Ok(parent) = (unsafe { GetParent(hwnd) }) else {
            return false;
        };
        hwnd = parent;
    }
    false
}

unsafe fn update_desktop_marquee(global_rect: Option<RectI32>) -> Result<()> {
    let mut composition = None;
    let result = MONITOR_HOSTS.with(|registry| -> Result<()> {
        for pointer in registry.borrow().iter().copied() {
            if pointer.is_null() {
                continue;
            }
            let host = unsafe { &*pointer };
            if let Some(selection) = &host.selection {
                unsafe {
                    selection.set_global_rect(global_rect, host.monitor.bounds, host.dpi)?;
                }
                composition.get_or_insert_with(|| host.graphics.composition.clone());
            }
        }
        Ok(())
    });
    result?;
    if let Some(composition) = composition {
        unsafe { composition.Commit()? };
    }
    Ok(())
}

fn ensure_tray_icon(owner: HWND, force_restore: bool) -> bool {
    TRAY_ICON.with(|slot| {
        let mut icon = slot.borrow_mut();
        if let Some(existing) = icon.as_ref() {
            if force_restore || !existing.available() {
                existing.restore();
            }
        } else {
            *icon = TrayIcon::new(owner).ok();
        }
        icon.as_ref().is_some_and(TrayIcon::available)
    })
}

unsafe fn create_shell_listener(instance: HINSTANCE) -> Result<HWND> {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WINDOW_CLASS,
            w!("DesktopBox Native Shell Listener"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

pub(super) fn request_display_rebuild() {
    let listener = SHELL_LISTENER.with(|slot| HWND(slot.get() as *mut _));
    if !listener.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(listener), RECONFIGURE_DISPLAYS, WPARAM(0), LPARAM(0));
        }
    }
}

pub(super) fn request_desktop_refresh() {
    let listener = SHELL_LISTENER.with(|slot| HWND(slot.get() as *mut _));
    if !listener.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(listener), RESTORE_DESKTOP_LAYER, WPARAM(0), LPARAM(0));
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
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let _pixels = desktop_host::PhysicalPixels::enter();
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize) };
        return LRESULT(1);
    }
    // Start the nested OLE loop only after pointer_move's mutable host borrow
    // has ended. Deliver results after that nested loop unwinds.
    if message == START_FILE_DRAG {
        if let Some(source) = PENDING_FILE_DRAG.with(|slot| slot.borrow_mut().take()) {
            use windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
            if unsafe { GetKeyState(VK_LBUTTON.0 as i32) } < 0 {
                ACTIVE_FILE_DRAG.with(|slot| *slot.borrow_mut() = Some(source.clone()));
                let result = {
                    let _modal = dialogs::ModalGuard::enter();
                    ole_drag::start(hwnd, &source.items)
                };
                ACTIVE_FILE_DRAG.with(|slot| slot.borrow_mut().take());
                if let Err(error) = result {
                    eprintln!("文件拖动失败：{error}");
                }
                if let Err(error) = apply_ole_drop() {
                    eprintln!("接收文件失败：{error}");
                }
            }
        }
        return LRESULT(0);
    }
    if message == RESTORE_DESKTOP_LAYER {
        if !dialogs::active() && HOST_DISPATCH_DEPTH.with(|depth| depth.get() == 0) {
            try_reattach_all_hosts();
        }
        // Refresh immediately, then settle Explorer's Z-order transition once.
        // It is event-driven and never becomes a periodic idle polling timer.
        unsafe { SetTimer(Some(hwnd), DESKTOP_LAYER_TIMER_ID, 100, None) };
        return LRESULT(0);
    }
    if message == WM_TIMER && wparam.0 == DESKTOP_LAYER_TIMER_ID {
        if !dialogs::active() && HOST_DISPATCH_DEPTH.with(|depth| depth.get() == 0) {
            let _ = unsafe { KillTimer(Some(hwnd), DESKTOP_LAYER_TIMER_ID) };
            if !try_reattach_all_hosts() {
                unsafe { SetTimer(Some(hwnd), SHELL_RETRY_TIMER_ID, 1000, None) };
            }
        }
        return LRESULT(0);
    }
    if message == RECEIVE_FILE_DRAG {
        if !dialogs::active() {
            if let Err(error) = apply_ole_drop() {
                eprintln!("接收文件失败：{error}");
            }
        }
        return LRESULT(0);
    }
    if message == SHOW_ALL_BOXES && !dialogs::active() {
        unsafe {
            let _ = handle_tray_command(hwnd, tray::SHOW);
        }
        return LRESULT(0);
    }
    if message == CONFIG_SAVE_ERROR_MESSAGE
        || message == WM_TIMER && wparam.0 == CONFIG_SAVE_ERROR_TIMER_ID
    {
        if dialogs::active() {
            unsafe {
                SetTimer(Some(hwnd), CONFIG_SAVE_ERROR_TIMER_ID, 500, None);
            }
        } else {
            let _ = unsafe { KillTimer(Some(hwnd), CONFIG_SAVE_ERROR_TIMER_ID) };
            if let Some(error) = CONFIG_SAVE_ERROR.with(|slot| slot.borrow_mut().take()) {
                dialogs::inform(
                    hwnd,
                    &format!("配置保存失败，最近的修改可能未保留：\n{error}"),
                );
            }
        }
        return LRESULT(0);
    }
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            WM_DISPLAYCHANGE, WM_DPICHANGED, WM_SETTINGCHANGE,
        };
        let listener = SHELL_LISTENER.with(|slot| HWND(slot.get() as *mut _));
        if hwnd == listener
            && matches!(
                message,
                WM_DISPLAYCHANGE | WM_SETTINGCHANGE | RECONFIGURE_DISPLAYS
            )
        {
            if !listener.is_invalid() {
                unsafe {
                    SetTimer(Some(listener), DISPLAY_TIMER_ID, 250, None);
                }
            }
            return LRESULT(0);
        }
        if message == WM_DPICHANGED {
            // Attaching to/from Explorer changes HWND awareness, not the
            // monitor's scale. The separate hidden DPI watcher owns real scale
            // notifications; rebuilding here would repeatedly undo edge docking.
            return LRESULT(0);
        }
        if message == WM_TIMER && wparam.0 == DISPLAY_TIMER_ID {
            let busy = dialogs::active()
                || MONITOR_HOSTS.with(|r| {
                    r.borrow().iter().any(|p| unsafe {
                        let h = &**p;
                        h.drag.is_some()
                            || h.content_drag.is_some()
                            || h.layout_animation.is_some()
                            || h.edge_animation.is_some()
                            || h.boxes.iter().any(|b| !b.transitions.is_empty())
                    })
                });
            if !busy {
                unsafe {
                    let _ = KillTimer(Some(hwnd), DISPLAY_TIMER_ID);
                }
                REBUILD_REQUESTED.with(|v| v.set(true));
            }
            return LRESULT(0);
        }
    }
    if message == tray::MESSAGE && !dialogs::active() {
        let command = TRAY_ICON
            .with(|slot| {
                slot.borrow().as_ref().and_then(|icon| {
                    icon.command(wparam, lparam, BOXES_HIDDEN.with(|h| h.get()))
                        .ok()
                })
            })
            .unwrap_or(0);
        if let Err(error) = unsafe { handle_tray_command(hwnd, command) } {
            eprintln!("托盘命令失败：{error}");
        }
        return LRESULT(0);
    }

    if message == index_watcher::READY || message == WM_TIMER && wparam.0 == INDEX_RETRY_TIMER_ID {
        let busy = dialogs::active()
            || MONITOR_HOSTS.with(|registry| {
                registry.borrow().iter().any(|p| unsafe {
                    let host = &**p;
                    host.drag.is_some()
                        || host.content_drag.is_some()
                        || host.layout_animation.is_some()
                        || host.edge_animation.is_some()
                        || host.boxes.iter().any(|b| !b.transitions.is_empty())
                })
            });
        if busy {
            unsafe {
                SetTimer(Some(hwnd), INDEX_RETRY_TIMER_ID, 100, None);
            }
        } else {
            let _ = unsafe { KillTimer(Some(hwnd), INDEX_RETRY_TIMER_ID) };
            apply_index_snapshot();
        }
        return LRESULT(0);
    }
    let taskbar_created = TASKBAR_CREATED_MESSAGE.load(Ordering::Relaxed);
    let shell_retry = message == WM_TIMER && wparam.0 == SHELL_RETRY_TIMER_ID;
    if (taskbar_created != 0 && message == taskbar_created) || shell_retry {
        let tray_available = ensure_tray_icon(hwnd, !shell_retry);
        // Explorer can restart while a menu/dialog is open. Restore the icon
        // immediately, but postpone touching hosts until nested UI unwinds.
        if dialogs::active() {
            unsafe {
                SetTimer(Some(hwnd), SHELL_RETRY_TIMER_ID, 1000, None);
            }
            return LRESULT(0);
        }
        let all_attached = try_reattach_all_hosts();
        if all_attached && tray_available {
            let _ = unsafe { KillTimer(Some(hwnd), SHELL_RETRY_TIMER_ID) };
        } else {
            unsafe {
                SetTimer(
                    Some(hwnd),
                    SHELL_RETRY_TIMER_ID,
                    if all_attached {
                        TRAY_RETRY_INTERVAL_MS
                    } else {
                        1000
                    },
                    None,
                );
            }
        }
        return LRESULT(0);
    }

    // Modal/menu loops may dispatch messages while context_menu holds &mut self.
    // Do not re-enter host state until that borrow has ended.
    if dialogs::active() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }

    let host_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut MonitorHost;
    if host_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    let _dispatch = HostDispatchGuard::enter();
    let host = unsafe { &mut *host_ptr };
    let x = lparam.0 as i16 as i32;
    let y = (lparam.0 >> 16) as i16 as i32;

    match message {
        windows::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED
        | windows::Win32::UI::WindowsAndMessaging::WM_CANCELMODE => {
            host.drag = None;
            host.content_drag = None;
            host.marquee_base.clear();
            host.resize_followers.clear();
            host.drag_group.clear();
            if let Some(overlay) = &host.box_selection {
                unsafe {
                    let _ = overlay.set_visible(false);
                    let _ = host.graphics.composition.Commit();
                }
            }
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        WM_LBUTTONDOWN => {
            // 使用消息产生时的客户区物理像素坐标。GetCursorPos 在队列积压时
            // 可能已经到了拖动终点，不能用于重建按下/移动事件的位置。
            let _ = unsafe { host.pointer_down(x, y) };
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let _ = unsafe { host.open_item_at(x, y) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let _ = unsafe { host.handle_edge_hover(x, y) };
            let _ = unsafe { host.pointer_move(x, y) };
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = unsafe { host.pointer_up(x, y) };
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wparam.0 >> 16) as i16 as i32;
            let _ = unsafe {
                host.scroll_at(
                    x - host.monitor.bounds.left,
                    y - host.monitor.bounds.top,
                    delta,
                )
            };
            LRESULT(0)
        }
        WM_CONTEXTMENU => {
            if let Err(error) = unsafe { host.context_menu(x, y) } {
                eprintln!("应用菜单设置失败：{error}");
                if let Some(directory) = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.to_owned()))
                    && let Ok(mut log) = fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(directory.join("native-errors.log"))
                {
                    let _ = writeln!(log, "应用菜单设置失败：{error}");
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let (x, y) = unsafe { host.current_pointer_local(x, y) };
            match unsafe { host.set_resize_cursor(x, y) } {
                Ok(true) => LRESULT(1),
                _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
            }
        }
        WM_DROPFILES => {
            let _ = unsafe { host.handle_file_drop(HDROP(wparam.0 as *mut c_void)) };
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TAB_TRANSITION_TIMER_ID => {
            let _ = unsafe { KillTimer(Some(hwnd), TAB_TRANSITION_TIMER_ID) };
            let _ = unsafe { host.clear_tab_transitions() };
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == LAYOUT_TIMER_ID => {
            if let Err(error) = unsafe { host.animate_layout(false) } {
                eprintln!("布局动画失败：{error}");
                let _ = unsafe { KillTimer(Some(hwnd), LAYOUT_TIMER_ID) };
                let _ = unsafe { host.finish_layout_animation() };
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == EDGE_ANIMATION_TIMER_ID => {
            if let Err(error) = unsafe { host.animate_edge(false) } {
                eprintln!("收边动画失败：{error}");
                let _ = unsafe { KillTimer(Some(hwnd), EDGE_ANIMATION_TIMER_ID) };
                let _ = unsafe { host.finish_edge_animation() };
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == EDGE_HOVER_TIMER_ID => {
            if let Err(error) = unsafe { host.edge_hover_tick() } {
                eprintln!("收边悬停检测失败：{error}");
                let _ = unsafe { KillTimer(Some(hwnd), EDGE_HOVER_TIMER_ID) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // Explorer owns the desktop layer, but not the application's
            // lifetime. Keep the model and rebuild lost composition targets.
            host.hwnd = HWND::default();
            let listener = SHELL_LISTENER.with(|slot| HWND(slot.get() as *mut _));
            if !listener.is_invalid() {
                unsafe { SetTimer(Some(listener), DISPLAY_TIMER_ID, 250, None) };
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn ole_drop_hit(point: windows::Win32::Foundation::POINTL) -> bool {
    !BOXES_HIDDEN.with(|v| v.get()) && box_at_screen_point(point.x, point.y).is_some()
}
fn queue_ole_drop(
    point: windows::Win32::Foundation::POINTL,
    data: &windows::Win32::System::Com::IDataObject,
    copy: bool,
) -> Result<()> {
    let Some((pointer, index)) = box_at_screen_point(point.x, point.y) else {
        return Ok(());
    };
    // Shell data retrieval may pump STA messages. Do not retain a host borrow
    // across those COM calls; resolve stable IDs again when applying the drop.
    let (target_box, target_tab, owner) = {
        let host = unsafe { &*pointer };
        let target = &host.boxes[index];
        let tab = host
            .tab_hit_test(
                point.x - host.monitor.bounds.left,
                point.y - host.monitor.bounds.top,
            )
            .filter(|(b, _)| *b == index)
            .map_or(target.active_tab, |(_, t)| t);
        (
            target.id.clone(),
            target.config.tabs.get(tab).map(|t| t.id.clone()),
            host.hwnd,
        )
    };
    let source = ACTIVE_FILE_DRAG.with(|slot| slot.borrow().clone());
    let items = if let Some(source) = &source {
        source.items.clone()
    } else {
        ole_drag::receive_items(data)?
    };
    let delivery = FileDrop {
        target_box,
        target_tab,
        source,
        items,
        copy,
    };
    PENDING_DROP.with(|slot| *slot.borrow_mut() = Some(delivery));
    if let Err(error) =
        unsafe { PostMessageW(Some(owner), RECEIVE_FILE_DRAG, WPARAM(0), LPARAM(0)) }
    {
        PENDING_DROP.with(|slot| slot.borrow_mut().take());
        return Err(error);
    }
    Ok(())
}

fn drop_tab_index(config: &BoxConfig, id: Option<&str>) -> Option<usize> {
    match id {
        Some(id) => config.tabs.iter().position(|tab| tab.id == id),
        None if config.tabs.is_empty() => Some(usize::MAX),
        None => None,
    }
}

fn apply_ole_drop() -> Result<()> {
    let Some(delivery) = PENDING_DROP.with(|slot| slot.borrow_mut().take()) else {
        return Ok(());
    };
    let pointers = MONITOR_HOSTS.with(|registry| registry.borrow().clone());
    let locate = |id: &str| {
        pointers
            .iter()
            .find_map(|p| unsafe { (**p).boxes.iter().position(|b| b.id == id).map(|i| (*p, i)) })
    };
    let Some((target_pointer, target_index)) = locate(&delivery.target_box) else {
        return Ok(());
    };
    let Some(target_tab) = drop_tab_index(
        unsafe { &(&*target_pointer).boxes[target_index].config },
        delivery.target_tab.as_deref(),
    ) else {
        // Validate destination before removing anything from the source.
        return Ok(());
    };
    let mut changed = Vec::new();
    if let Some(source) = &delivery.source {
        if source.box_id == delivery.target_box && source.tab_id == delivery.target_tab {
            return Ok(());
        }
        if !delivery.copy {
            let Some((pointer, index)) = locate(&source.box_id) else {
                return Ok(());
            };
            let item = unsafe { &mut (&mut *pointer).boxes[index] };
            let Some(tab) = drop_tab_index(&item.config, source.tab_id.as_deref()) else {
                return Ok(());
            };
            let selected: HashSet<_> = source.items.iter().map(|i| i.id.as_str()).collect();
            let items = active_items_mut(&mut item.config, tab);
            items.retain(|i| !selected.contains(i.id.as_str()));
            for (order, item) in items.iter_mut().enumerate() {
                item.order = order as i32;
            }
            item.selected_ids.clear();
            changed.push((pointer, index));
        }
    }
    let target = unsafe { &mut (&mut *target_pointer).boxes[target_index] };
    let tab = target_tab;
    let items = active_items_mut(&mut target.config, tab);
    let mut existing: HashSet<_> = items.iter().map(|i| i.target_path.to_lowercase()).collect();
    for mut item in delivery.items {
        if existing.insert(item.target_path.to_lowercase()) {
            if delivery.copy {
                item.id = management::new_id();
            }
            item.order = items.len() as i32;
            items.push(item);
        }
    }
    if tab != usize::MAX {
        target.active_tab = tab;
    }
    changed.push((target_pointer, target_index));
    for (pointer, index) in changed {
        unsafe {
            (*pointer).redraw_box(index)?;
            (*pointer).graphics.composition.Commit()?;
        }
    }
    persist_config_best_effort();
    Ok(())
}

unsafe fn handle_tray_command(owner: HWND, command: i32) -> Result<()> {
    if command == tray::EXIT {
        persist_config_best_effort();
        unsafe { PostQuitMessage(0) };
        return Ok(());
    }
    let pointers = MONITOR_HOSTS.with(|registry| registry.borrow().clone());
    match command {
        tray::SHOW | tray::HIDE | tray::RECOVER => {
            let hide = command == tray::HIDE;
            BOXES_HIDDEN.with(|value| value.set(hide));
            for pointer in pointers {
                let host = unsafe { &mut *pointer };
                unsafe {
                    if command == tray::RECOVER {
                        host.undock_all_edge_groups()?;
                    }
                    host.finish_layout_animation()?;
                    host.clear_tab_transitions()?;
                }
                if command == tray::RECOVER {
                    let work = host.inset_work();
                    for item in &mut host.boxes {
                        item.rect = item.rect.clamp_inside(work, 0);
                        unsafe {
                            item.visual.SetOffsetX2(item.rect.left as f32)?;
                            item.visual.SetOffsetY2(item.rect.top as f32)?;
                        }
                    }
                    for index in 0..host.boxes.len() {
                        unsafe {
                            host.redraw_box(index)?;
                        }
                    }
                    unsafe {
                        host.update_window_region();
                        host.graphics.composition.Commit()?;
                    }
                }
                unsafe { host.set_visibility(!hide)? };
            }
            if command == tray::RECOVER {
                capture_visible_placements(true);
                persist_config_best_effort();
            }
        }
        tray::NEW_BOX => {
            if let Some(name) = dialogs::input(owner, "新建盒子", "新盒子") {
                let mut point = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut point);
                }
                let pointer = pointers
                    .iter()
                    .find(|p| unsafe { (***p).monitor.bounds.contains(point.x, point.y) })
                    .or(pointers.first());
                if let Some(pointer) = pointer {
                    let host = unsafe { &mut **pointer };
                    let work = host.inset_work();
                    let mut config = management::new_box(&name);
                    config.x =
                        (host.monitor.bounds.left + work.left + dip_to_px(24, host.dpi)) as f64;
                    config.y =
                        (host.monitor.bounds.top + work.top + dip_to_px(24, host.dpi)) as f64;
                    config.width = dip_to_px(360, host.dpi) as f64;
                    config.height = dip_to_px(300, host.dpi) as f64;
                    config.expanded_height = config.height;
                    unsafe {
                        host.insert_box(config)?;
                    }
                    capture_host_placements(host, true);
                    // A new box clears the global hidden state on every host,
                    // not just the monitor selected by the cursor.
                    unsafe {
                        handle_tray_command(owner, tray::SHOW)?;
                    }
                    persist_config_best_effort();
                }
            }
        }
        200 | 201 | 207 => {
            if let Some(pointer) = pointers.first() {
                unsafe {
                    (&mut **pointer).apply_setting(command)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn try_reattach_all_hosts() -> bool {
    let desktop = match unsafe { desktop_host::find() } {
        Ok(desktop) => desktop,
        Err(error) => {
            eprintln!("恢复桌面层失败：{error}");
            return false;
        }
    };
    MONITOR_HOSTS.with(|registry| {
        let mut all_attached = true;
        for pointer in registry.borrow().iter().copied() {
            if pointer.is_null() {
                continue;
            }
            let host = unsafe { &mut *pointer };
            if !unsafe {
                windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(host.hwnd)).as_bool()
            } || host
                .live_backdrop
                .as_ref()
                .is_some_and(|layer| !layer.borrow().is_window())
            {
                REBUILD_REQUESTED.with(|v| v.set(true));
                all_attached = false;
                continue;
            }
            let attached = unsafe { host.reattach_to_desktop_host(desktop) }.is_ok()
                && (host.desktop_attached
                    || host.boxes.iter().any(|item| item.edge_dock.is_some()));
            all_attached &= attached;
        }
        all_attached
    })
}

fn apply_index_snapshot() {
    let snapshot = INDEX_WATCHER.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|watcher| watcher.latest.lock().ok()?.take())
    });
    let Some(snapshot) = snapshot else {
        return;
    };
    let mut changed = false;
    MONITOR_HOSTS.with(|registry| {
        for pointer in registry.borrow().iter().copied() {
            let host = unsafe { &mut *pointer };
            let mut host_changed = false;
            for index in 0..host.boxes.len() {
                if crate::index::reconcile(&mut host.boxes[index].config, &snapshot) {
                    host_changed = true;
                    let item = &mut host.boxes[index];
                    let existing: HashSet<_> = active_items(&item.config, item.active_tab)
                        .iter()
                        .map(|i| i.id.clone())
                        .collect();
                    item.selected_ids.retain(|id| existing.contains(id));
                    if let Err(error) = unsafe { host.redraw_box(index) } {
                        eprintln!("重绘桌面索引失败：{error}");
                    }
                }
            }
            if host_changed {
                let _ = unsafe { host.graphics.composition.Commit() };
                changed = true;
            }
        }
    });
    if changed {
        persist_config_best_effort();
    }
}

fn save_config_snapshot() -> std::result::Result<(), String> {
    let boxes = snapshot_boxes();
    CONFIG_PERSISTENCE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(persistence) = slot.as_mut() else {
            return Ok(());
        };
        merge_config_document(&mut persistence.document, &boxes)?;
        write_config_atomically(&persistence.path, &persistence.document)
    })
}

fn snapshot_boxes() -> Vec<BoxConfig> {
    let mut boxes = Vec::new();
    MONITOR_HOSTS.with(|registry| {
        for pointer in registry.borrow().iter().copied() {
            if pointer.is_null() {
                continue;
            }
            let host = unsafe { &*pointer };
            for item in &host.boxes {
                let mut config = item.config.clone();
                let stored_rect = item.edge_dock.map_or(item.rect, |dock| dock.shown_rect);
                // Legacy off-screen positions must survive a temporarily missing
                // monitor. Canonical placement likewise survives a temporary
                // smaller work area; only explicit layout edits refresh it.
                if config.placement.is_some() {
                    config.x = (host.monitor.bounds.left + stored_rect.left) as f64;
                    config.y = (host.monitor.bounds.top + stored_rect.top) as f64;
                    config.width = stored_rect.width() as f64;
                    config.height = stored_rect.height() as f64;
                }
                boxes.push(config);
            }
        }
    });

    boxes
}

fn capture_visible_placements(changed_only: bool) -> bool {
    MONITOR_HOSTS.with(|registry| {
        let mut changed = false;
        for pointer in registry.borrow().iter().copied() {
            if pointer.is_null() {
                continue;
            }
            changed |= capture_host_placements(unsafe { &mut *pointer }, changed_only);
        }
        changed
    })
}

fn capture_host_placements(host: &mut MonitorHost, changed_only: bool) -> bool {
    let monitor = host.monitor;
    let inset_work = host.inset_work();
    let mut changed = false;
    for item in &mut host.boxes {
        let shown = item.edge_dock.map_or(item.rect, |dock| dock.shown_rect);
        let expected = if let Some(placement) = &item.config.placement {
            project_placement(placement, monitor)
                .offset(-monitor.bounds.left, -monitor.bounds.top)
                .clamp_inside(inset_work, 0)
        } else {
            RectI32::from_xywh(
                item.config.x.round() as i32 - monitor.bounds.left,
                item.config.y.round() as i32 - monitor.bounds.top,
                item.config.width.round().max(1.0) as i32,
                item.config.height.round().max(1.0) as i32,
            )
            .clamp_inside(inset_work, 0)
        };
        let unclamped_legacy = item.config.placement.is_none()
            && shown.left + monitor.bounds.left == item.config.x.round() as i32
            && shown.top + monitor.bounds.top == item.config.y.round() as i32
            && shown.width() == item.config.width.round() as i32
            && shown.height() == item.config.height.round() as i32;
        if (changed_only && shown == expected && !unclamped_legacy)
            || (!changed_only && !unclamped_legacy)
        {
            continue;
        }
        let global = shown.offset(monitor.bounds.left, monitor.bounds.top);
        item.config.placement = Some(capture_placement(global, monitor));
        item.config.x = global.left as f64;
        item.config.y = global.top as f64;
        item.config.width = global.width() as f64;
        item.config.height = global.height() as f64;
        changed = true;
    }
    changed
}

fn capture_placement(global: RectI32, monitor: MonitorLayout) -> BoxPlacement {
    let fraction = |coordinate: i32, start: i32, available: i32| {
        if available <= 0 {
            0.0
        } else {
            ((coordinate - start) as f64 / available as f64).clamp(0.0, 1.0)
        }
    };
    BoxPlacement {
        monitor_device: monitor.device_name(),
        x_fraction: fraction(
            global.left,
            monitor.work.left,
            monitor.work.width() - global.width(),
        ),
        y_fraction: fraction(
            global.top,
            monitor.work.top,
            monitor.work.height() - global.height(),
        ),
        width: global.width(),
        height: global.height(),
    }
}

fn project_placement(placement: &BoxPlacement, monitor: MonitorLayout) -> RectI32 {
    let width = placement.width.max(1);
    let height = placement.height.max(1);
    let offset = |fraction: f64, available: i32| {
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (fraction * available.max(0) as f64).round() as i32
    };
    RectI32::from_xywh(
        monitor.work.left + offset(placement.x_fraction, monitor.work.width() - width),
        monitor.work.top + offset(placement.y_fraction, monitor.work.height() - height),
        width,
        height,
    )
}

unsafe fn set_live_blur_amount_for_all(amount: f32) -> Result<()> {
    let amount = amount.clamp(MIN_BLUR_AMOUNT, MAX_BLUR_AMOUNT);
    let hosts = MONITOR_HOSTS.with(|registry| registry.borrow().clone());
    for pointer in hosts {
        if pointer.is_null() {
            continue;
        }
        let host = unsafe { &mut *pointer };
        host.acrylic_blur_radius = amount;
        if let Some(backdrop) = &host.live_backdrop {
            backdrop.borrow().set_blur_amount(amount)?;
        }
    }
    Ok(())
}

// HWND user data and cross-monitor references require stable Box addresses.
#[allow(clippy::vec_box)]
unsafe fn rebuild_display_hosts(
    hosts: &mut Vec<Box<MonitorHost>>,
    graphics: &GraphicsDevice,
    instance: HINSTANCE,
    live_runtime: Option<&LiveBackdropRuntime>,
) -> Result<()> {
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        return Ok(());
    }
    let Some(first) = hosts.first() else {
        return Ok(());
    };
    let settings = HostSettings {
        material: first.material,
        live_acrylic: first.live_acrylic && live_runtime.is_some(),
        acrylic_blur_radius: first.acrylic_blur_radius,
        box_snap: first.box_snap,
        resize_follow: first.resize_follow,
    };
    let mut active_tabs = HashMap::new();
    for host in hosts.iter() {
        for item in &host.boxes {
            active_tabs.insert(item.id.clone(), item.active_tab);
        }
    }
    let grouped = group_boxes_by_monitor(snapshot_boxes(), &monitors);
    let wallpaper = if settings.material.is_translucent() {
        unsafe { WallpaperCatalog::load(&monitors).ok() }
    } else {
        None
    };
    let desktop = unsafe { desktop_host::find()? };
    // Build the replacement before retiring old HWNDs: failure keeps the
    // original graph and registrations intact. New HWNDs read fresh DPI.
    let mut replacements = Vec::with_capacity(monitors.len());
    for (monitor, boxes) in monitors.into_iter().zip(grouped) {
        let mut host = unsafe {
            MonitorHost::create(
                desktop,
                instance,
                monitor,
                graphics.clone(),
                boxes,
                settings,
                BackdropResources {
                    wallpaper: wallpaper.as_ref(),
                    live: live_runtime,
                },
            )?
        };
        for index in 0..host.boxes.len() {
            host.boxes[index].active_tab =
                active_tabs.get(&host.boxes[index].id).copied().unwrap_or(0);
            unsafe {
                host.redraw_box(index)?;
            }
        }
        unsafe {
            host.graphics.composition.Commit()?;
        }
        if BOXES_HIDDEN.with(|v| v.get()) {
            unsafe { host.set_visibility(false)? };
        }
        replacements.push(host);
    }
    MONITOR_HOSTS.with(|r| r.borrow_mut().clear());
    let old = std::mem::replace(hosts, replacements);
    MONITOR_HOSTS.with(|r| {
        r.borrow_mut()
            .extend(hosts.iter_mut().map(|h| &mut **h as *mut MonitorHost))
    });
    drop(old);
    capture_visible_placements(false);
    persist_config_best_effort();
    Ok(())
}

fn merge_config_document(
    document: &mut serde_json::Value,
    configs: &[BoxConfig],
) -> std::result::Result<(), String> {
    if !document.is_object() {
        *document = serde_json::json!({});
    }
    let object = document
        .as_object_mut()
        .expect("刚将配置文档设为 JSON object");
    let existing = object
        .remove("boxes")
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    // Index across every old container so moving/merging/splitting retains
    // forward-compatible metadata instead of searching only the destination.
    let mut old_items = HashMap::new();
    let mut old_tabs = HashMap::new();
    for value in &existing {
        for tab in value
            .get("tabs")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(id) = tab.get("id").and_then(|v| v.as_str()) {
                old_tabs.insert(id.to_owned(), tab.clone());
            }
            for item in tab
                .get("items")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    old_items.insert(id.to_owned(), item.clone());
                }
            }
        }
        for item in value
            .get("items")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                old_items.insert(id.to_owned(), item.clone());
            }
        }
    }
    let mut merged = Vec::with_capacity(configs.len());
    for config in configs {
        let mut target = existing
            .iter()
            .find(|value| value.get("id").and_then(|id| id.as_str()) == Some(&config.id))
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let target_object = target
            .as_object_mut()
            .ok_or_else(|| format!("盒子 {} 的配置不是 JSON object", config.id))?;
        target_object.insert("id".into(), serde_json::json!(config.id));
        target_object.insert("name".into(), serde_json::json!(config.name));
        target_object.insert("customName".into(), serde_json::json!(config.custom_name));
        target_object.insert("key".into(), serde_json::json!(config.key));
        target_object.insert("x".into(), serde_json::json!(config.x));
        target_object.insert("y".into(), serde_json::json!(config.y));
        target_object.insert("width".into(), serde_json::json!(config.width));
        target_object.insert("height".into(), serde_json::json!(config.height));
        if let Some(placement) = &config.placement {
            target_object.insert("placement".into(), serde_json::json!(placement));
        } else {
            target_object.remove("placement");
        }
        target_object.insert(
            "expandedHeight".into(),
            serde_json::json!(config.expanded_height),
        );
        target_object.insert("isCollapsed".into(), serde_json::json!(config.is_collapsed));
        target_object.insert("viewMode".into(), serde_json::json!(config.view_mode));
        target_object.insert(
            "items".into(),
            merge_item_array(&old_items, &config.items, &config.id)?,
        );
        target_object.insert(
            "tabs".into(),
            merge_tab_array(&old_tabs, &config.tabs, &old_items, &config.id)?,
        );
        merged.push(target);
    }
    object.insert("boxes".into(), serde_json::Value::Array(merged));
    Ok(())
}

fn merge_item_array(
    old_items: &HashMap<String, serde_json::Value>,
    items: &[BoxItemConfig],
    box_id: &str,
) -> std::result::Result<serde_json::Value, String> {
    let mut merged = Vec::with_capacity(items.len());
    for item in items {
        let mut target = old_items
            .get(&item.id)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let object = target
            .as_object_mut()
            .ok_or_else(|| format!("条目 {} 的配置不是 JSON object", item.id))?;
        object.insert("id".into(), serde_json::json!(item.id));
        object.insert("type".into(), serde_json::json!(item.item_type));
        object.insert("targetPath".into(), serde_json::json!(item.target_path));
        object.insert("displayName".into(), serde_json::json!(item.display_name));
        object.insert(
            "iconCachePath".into(),
            serde_json::json!(item.icon_cache_path),
        );
        object.insert("order".into(), serde_json::json!(item.order));
        object.insert("boxId".into(), serde_json::json!(box_id));
        object.insert("sizeText".into(), serde_json::json!(item.size_text));
        object.insert("modifiedText".into(), serde_json::json!(item.modified_text));
        merged.push(target);
    }
    Ok(serde_json::Value::Array(merged))
}

fn merge_tab_array(
    old_tabs: &HashMap<String, serde_json::Value>,
    tabs: &[crate::config::BoxTabConfig],
    old_items: &HashMap<String, serde_json::Value>,
    box_id: &str,
) -> std::result::Result<serde_json::Value, String> {
    let mut merged = Vec::with_capacity(tabs.len());
    for tab in tabs {
        let mut target = old_tabs
            .get(&tab.id)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let object = target
            .as_object_mut()
            .ok_or_else(|| format!("标签 {} 的配置不是 JSON object", tab.id))?;
        object.insert("id".into(), serde_json::json!(tab.id));
        object.insert("name".into(), serde_json::json!(tab.name));
        object.insert("customName".into(), serde_json::json!(tab.custom_name));
        object.insert("key".into(), serde_json::json!(tab.key));
        object.insert("header".into(), serde_json::json!(tab.header));
        object.insert(
            "items".into(),
            merge_item_array(old_items, &tab.items, box_id)?,
        );
        merged.push(target);
    }
    Ok(serde_json::Value::Array(merged))
}

fn write_config_atomically(
    path: &std::path::Path,
    document: &serde_json::Value,
) -> std::result::Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建配置目录 {} 失败：{error}", parent.display()))?;
    }
    let bytes =
        serde_json::to_vec_pretty(document).map_err(|error| format!("序列化配置失败：{error}"))?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let mut file = fs::File::create(&temporary)
        .map_err(|error| format!("创建临时配置 {} 失败：{error}", temporary.display()))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("写入临时配置 {} 失败：{error}", temporary.display()))?;
    if path.exists() {
        fs::copy(path, &backup).map_err(|error| {
            format!(
                "备份配置 {} 到 {} 失败，原文件未替换：{error}",
                path.display(),
                backup.display()
            )
        })?;
    }
    let temporary_wide: Vec<u16> = temporary
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let path_wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MoveFileExW(
            PCWSTR(temporary_wide.as_ptr()),
            PCWSTR(path_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|error| format!("原子替换配置 {} 失败：{error}", path.display()))?;
    }
    Ok(())
}

fn group_boxes_by_monitor(
    boxes: Vec<BoxConfig>,
    monitors: &[MonitorLayout],
) -> Vec<Vec<BoxConfig>> {
    let monitor_rects: Vec<_> = monitors.iter().map(|monitor| monitor.bounds).collect();
    let mut grouped = vec![Vec::new(); monitors.len()];
    for mut item in boxes {
        let rect = RectI32::from_xywh(
            item.x.round() as i32,
            item.y.round() as i32,
            item.width.round().max(1.0) as i32,
            item.height.round().max(1.0) as i32,
        );
        let index = item
            .placement
            .as_ref()
            .and_then(|placement| {
                monitors.iter().position(|monitor| {
                    !placement.monitor_device.is_empty()
                        && monitor
                            .device_name()
                            .eq_ignore_ascii_case(&placement.monitor_device)
                })
            })
            .or_else(|| monitor_with_largest_overlap(rect, &monitor_rects))
            .unwrap_or(0);
        if let Some(placement) = &item.placement {
            let projected = project_placement(placement, monitors[index]);
            item.x = projected.left as f64;
            item.y = projected.top as f64;
            item.width = projected.width() as f64;
            item.height = projected.height() as f64;
        }
        grouped[index].push(item);
    }
    grouped
}

fn enumerate_monitors() -> Vec<MonitorLayout> {
    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _dc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let monitors = unsafe { &mut *(data.0 as *mut Vec<MonitorLayout>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
            monitors.push(MonitorLayout {
                bounds: from_win32_rect(info.monitorInfo.rcMonitor),
                work: from_win32_rect(info.monitorInfo.rcWork),
                device: info.szDevice,
            });
        }
        BOOL(1)
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(callback),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors
}

fn virtual_bounds(monitors: &[MonitorLayout]) -> RectI32 {
    monitors.iter().fold(
        RectI32::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        |bounds, monitor| {
            RectI32::new(
                bounds.left.min(monitor.bounds.left),
                bounds.top.min(monitor.bounds.top),
                bounds.right.max(monitor.bounds.right),
                bounds.bottom.max(monitor.bounds.bottom),
            )
        },
    )
}

fn from_win32_rect(rect: RECT) -> RectI32 {
    RectI32::new(rect.left, rect.top, rect.right, rect.bottom)
}

fn dip_to_px(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi.max(1) as i64 + 48) / 96).clamp(1, i32::MAX as i64) as i32
}

fn host_at_screen_point(
    screen_x: i32,
    screen_y: i32,
    exclude: *mut MonitorHost,
) -> Option<*mut MonitorHost> {
    MONITOR_HOSTS.with(|registry| {
        registry.borrow().iter().copied().find(|pointer| {
            if pointer.is_null() || std::ptr::eq(*pointer, exclude) {
                return false;
            }
            let host = unsafe { &**pointer };
            host.monitor.bounds.contains(screen_x, screen_y)
        })
    })
}

fn with_context<T>(result: Result<T>, operation: &str) -> Result<T> {
    result.map_err(|error| {
        windows::core::Error::new(error.code(), format!("{operation}失败：{error}"))
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn wallpaper_tone_sample_composites_alpha_and_letterboxing() {
        use crate::theme::{Color, GlassTone};
        let black = Color::rgb8(0, 0, 0, 1.0);
        let white = Color::white(1.0);
        assert_eq!(
            GlassTone::from_color(super::wallpaper_sample_mean(
                &[255, 255, 255, 255],
                black,
                1.0
            )),
            GlassTone::Light
        );
        assert_eq!(
            GlassTone::from_color(super::wallpaper_sample_mean(&[0, 0, 0, 0], white, 1.0)),
            GlassTone::Light
        );
        assert_eq!(
            GlassTone::from_color(super::wallpaper_sample_mean(
                &[255, 255, 255, 255],
                black,
                0.10
            )),
            GlassTone::Dark
        );
        assert_eq!(super::wallpaper_sample_mean(&[], white, 1.0), white);
    }

    #[test]
    fn wallpaper_tone_uses_visible_crop_and_weights_letterbox_area() {
        use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
        let bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        };
        let source = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 400.0,
            bottom: 200.0,
        };
        let oversized = D2D_RECT_F {
            left: -50.0,
            top: 0.0,
            right: 150.0,
            bottom: 100.0,
        };
        let (crop, coverage) = super::visible_wallpaper_sample(oversized, source, bounds);
        assert_eq!(crop.left, 100.0);
        assert_eq!(crop.right, 300.0);
        assert_eq!(coverage, 1.0);
        let fit = D2D_RECT_F {
            left: 0.0,
            top: 25.0,
            right: 100.0,
            bottom: 75.0,
        };
        let (_, coverage) = super::visible_wallpaper_sample(fit, source, bounds);
        assert_eq!(coverage, 0.5);
    }

    #[test]
    fn glyph_shadow_is_symmetric_and_sub_dip_at_each_scale() {
        for dpi in [96, 120, 144, 192] {
            let offsets = super::text_shadow_offsets(dpi);
            let radius = 0.61 * dpi as f32 / 96.0;
            assert!(
                offsets
                    .iter()
                    .all(|p| p.X.abs() < radius && p.Y.abs() < radius)
            );
            assert!(offsets.iter().map(|p| p.X).sum::<f32>().abs() < 0.000001);
            assert!(offsets.iter().map(|p| p.Y).sum::<f32>().abs() < 0.000001);
        }
    }

    #[test]
    fn glyph_shadow_scales_fractionally_instead_of_rounding_to_dip_blocks() {
        let one = super::text_shadow_offsets(96)[1].X;
        let one_half = super::text_shadow_offsets(144)[1].X;
        let two = super::text_shadow_offsets(192)[1].X;
        assert!((one - 0.60).abs() < 0.000001);
        assert!((one_half - 0.90).abs() < 0.000001);
        assert!((two - 1.20).abs() < 0.000001);
    }

    #[test]
    fn icon_cache_evicts_only_the_least_recently_used_entry() {
        let mut cache = super::IconCache::default();
        for index in 0..super::ICON_CACHE_CAPACITY {
            cache.insert(index.to_string(), None);
        }
        assert!(cache.get("0").is_some());
        cache.insert("new".into(), None);
        assert!(cache.entries.contains_key("0"));
        assert!(!cache.entries.contains_key("1"));
        assert_eq!(cache.entries.len(), super::ICON_CACHE_CAPACITY);
    }

    #[test]
    fn stale_drop_tab_is_not_redirected_to_hidden_root_items() {
        let mut config = crate::management::new_box("test");
        config.tabs.clear();
        assert_eq!(super::drop_tab_index(&config, None), Some(usize::MAX));
        assert_eq!(super::drop_tab_index(&config, Some("deleted")), None);
        let tab = crate::management::new_tab("tab");
        let id = tab.id.clone();
        config.tabs.push(tab);
        assert_eq!(super::drop_tab_index(&config, None), None);
        assert_eq!(super::drop_tab_index(&config, Some(&id)), Some(0));
        assert_eq!(super::drop_tab_index(&config, Some("deleted")), None);
    }
    #[test]
    fn ctrl_marquee_toggles_against_initial_selection_without_frame_flicker() {
        use std::collections::HashSet;
        let ids = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        let base = ids(&["a", "b"]);
        let hits = ids(&["b", "c"]);
        assert_eq!(
            super::marquee_selection(&base, hits.clone()),
            ids(&["a", "c"])
        );
        assert_eq!(super::marquee_selection(&base, hits), ids(&["a", "c"]));
        assert_eq!(super::marquee_selection(&base, ids(&[])), base);
        assert_eq!(
            super::marquee_selection(&ids(&[]), ids(&["c"])),
            ids(&["c"])
        );
    }
    use super::*;

    #[test]
    fn failed_backup_never_replaces_the_existing_config() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "desktopbox-backup-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let path = root.join("boxes.json");
        fs::write(&path, b"original config").unwrap();
        fs::create_dir(root.join("boxes.json.bak")).unwrap();

        assert!(write_config_atomically(&path, &serde_json::json!({"boxes": []})).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original config");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn resize_edges_and_corner_match_visible_grip() {
        let rect = RectI32::new(100, 200, 700, 800);
        for dpi in [96, 144, 192] {
            assert_eq!(
                layout::resize_hit(rect, 699, 400, dpi),
                Some(ResizeEdges { x: 1, y: 0 })
            );
            assert_eq!(
                layout::resize_hit(rect, 400, 799, dpi),
                Some(ResizeEdges { x: 0, y: 1 })
            );
            assert_eq!(
                layout::resize_hit(rect, 699, 799, dpi),
                Some(ResizeEdges { x: 1, y: 1 })
            );
            assert_eq!(layout::resize_hit(rect, 400, 400, dpi), None);
            assert_eq!(layout::resize_hit(rect, 700, 400, dpi), None);
            assert_eq!(layout::resize_hit(rect, 99, 799, dpi), None);
        }
    }

    #[test]
    fn groups_boxes_on_their_physical_monitors() {
        let monitors = [
            MonitorLayout {
                bounds: RectI32::new(0, 0, 1920, 1080),
                work: RectI32::new(0, 0, 1920, 1040),
                device: [0; 32],
            },
            MonitorLayout {
                bounds: RectI32::new(1920, -180, 4480, 1260),
                work: RectI32::new(1920, -180, 4480, 1220),
                device: [0; 32],
            },
        ];
        let boxes = vec![BoxConfig {
            id: "secondary".into(),
            name: "副屏".into(),
            custom_name: None,
            key: None,
            x: 3000.0,
            y: 20.0,
            width: 500.0,
            height: 700.0,
            expanded_height: 700.0,
            is_collapsed: false,
            view_mode: 0,
            items: Vec::new(),
            tabs: Vec::new(),
            placement: None,
        }];
        let grouped = group_boxes_by_monitor(boxes, &monitors);
        assert!(grouped[0].is_empty());
        assert_eq!(grouped[1][0].id, "secondary");
    }

    #[test]
    fn monitor_relative_position_survives_resolution_and_origin_changes() {
        let device = |name: &str| {
            let mut value = [0u16; 32];
            for (slot, unit) in value.iter_mut().zip(name.encode_utf16()) {
                *slot = unit;
            }
            value
        };
        let old_secondary = MonitorLayout {
            bounds: RectI32::new(1920, 0, 3840, 1080),
            work: RectI32::new(1920, 0, 3840, 1040),
            device: device("DISPLAY2"),
        };
        let new_primary = MonitorLayout {
            bounds: RectI32::new(0, 0, 2560, 1440),
            work: RectI32::new(0, 0, 2560, 1400),
            device: device("DISPLAY1"),
        };
        let new_secondary = MonitorLayout {
            bounds: RectI32::new(-1440, -120, 0, 780),
            work: RectI32::new(-1440, -120, 0, 740),
            device: device("DISPLAY2"),
        };
        let mut box_config = crate::management::new_box("secondary");
        let original = RectI32::from_xywh(3000, 120, 400, 300);
        box_config.x = original.left as f64;
        box_config.y = original.top as f64;
        box_config.width = original.width() as f64;
        box_config.height = original.height() as f64;
        box_config.placement = Some(capture_placement(original, old_secondary));
        let saved_placement = box_config.placement.clone();

        let grouped = group_boxes_by_monitor(vec![box_config], &[new_primary, new_secondary]);
        assert!(grouped[0].is_empty());
        let relocated = grouped[1][0].clone();
        let expected = project_placement(saved_placement.as_ref().unwrap(), new_secondary);
        assert_eq!(relocated.x, expected.left as f64);
        assert_eq!(relocated.y, expected.top as f64);
        assert_eq!(relocated.placement, saved_placement);

        // A boot with the secondary temporarily absent may display a fallback,
        // but must not overwrite the canonical device and position.
        let fallback = group_boxes_by_monitor(vec![relocated], &[new_primary]);
        assert_eq!(fallback[0][0].placement, saved_placement);
        let restored =
            group_boxes_by_monitor(vec![fallback[0][0].clone()], &[new_primary, new_secondary]);
        assert_eq!(restored[1][0].x, expected.left as f64);
        assert_eq!(restored[1][0].y, expected.top as f64);
    }

    #[test]
    fn position_projection_is_idempotent_and_keeps_requested_size() {
        let monitor = MonitorLayout {
            bounds: RectI32::new(0, 0, 1280, 720),
            work: RectI32::new(0, 0, 1280, 680),
            device: [0; 32],
        };
        let placement = BoxPlacement {
            monitor_device: String::new(),
            x_fraction: 0.75,
            y_fraction: 0.25,
            width: 600,
            height: 900,
        };
        let projected = project_placement(&placement, monitor);
        assert_eq!(projected.height(), 900);
        assert_eq!(project_placement(&placement, monitor), projected);
        assert_eq!(projected.clamp_inside(monitor.work, 8).height(), 664);
    }

    #[test]
    fn scales_ui_metrics_per_monitor_dpi() {
        assert_eq!(dip_to_px(18, 96), 18);
        assert_eq!(dip_to_px(18, 144), 27);
        assert_eq!(dip_to_px(18, 192), 36);
    }

    #[test]
    fn fill_wallpaper_crops_source_without_distorting_it() {
        let (_, source) = wallpaper_draw_rects(
            windows::Win32::UI::Shell::DWPOS_FILL,
            1920.0,
            1080.0,
            D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: 640.0,
                bottom: 600.0,
            },
            RectI32::new(0, 0, 3840, 2160),
            RectI32::new(0, 0, 3840, 2160),
        );
        assert_eq!(source.left, 384.0);
        assert_eq!(source.right, 1536.0);
        assert_eq!(source.top, 0.0);
        assert_eq!(source.bottom, 1080.0);
    }

    #[test]
    fn span_wallpaper_uses_the_matching_virtual_desktop_slice() {
        let (_, source) = wallpaper_draw_rects(
            DWPOS_SPAN,
            3840.0,
            1080.0,
            D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: 320.0,
                bottom: 180.0,
            },
            RectI32::new(1920, 0, 3840, 1080),
            RectI32::new(0, 0, 3840, 1080),
        );
        assert_eq!(source.left, 1920.0);
        assert_eq!(source.right, 3840.0);
        assert_eq!(source.top, 0.0);
        assert_eq!(source.bottom, 1080.0);
    }

    #[test]
    fn config_merge_preserves_unknown_fields_and_updates_nested_items() {
        let mut document = serde_json::json!({
            "schemaVersion": 7,
            "unknownRoot": { "keep": true },
            "boxes": [{
                "id": "box-1",
                "name": "旧名称",
                "futureBoxField": "keep-box",
                "items": [{
                    "id": "item-1",
                    "targetPath": "C:\\old.txt",
                    "futureItemField": 42
                }]
            }]
        });
        let config = BoxConfig {
            id: "box-1".into(),
            name: "新名称".into(),
            custom_name: None,
            key: None,
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 240.0,
            expanded_height: 240.0,
            is_collapsed: false,
            view_mode: 0,
            items: vec![BoxItemConfig {
                id: "item-1".into(),
                item_type: 0,
                target_path: "C:\\new.txt".into(),
                display_name: "new".into(),
                icon_cache_path: None,
                order: 0,
                ..Default::default()
            }],
            tabs: Vec::new(),
            placement: Some(BoxPlacement {
                monitor_device: "DISPLAY1".into(),
                x_fraction: 0.25,
                y_fraction: 0.5,
                width: 300,
                height: 240,
            }),
        };

        merge_config_document(&mut document, &[config]).unwrap();

        assert_eq!(document["schemaVersion"], 7);
        assert_eq!(document["unknownRoot"]["keep"], true);
        assert_eq!(document["boxes"][0]["futureBoxField"], "keep-box");
        assert_eq!(
            document["boxes"][0]["placement"]["monitorDevice"],
            "DISPLAY1"
        );
        assert_eq!(document["boxes"][0]["items"][0]["futureItemField"], 42);
        assert_eq!(
            document["boxes"][0]["items"][0]["targetPath"],
            "C:\\new.txt"
        );
    }

    #[test]
    fn moving_tabs_between_boxes_preserves_metadata_and_updates_owner() {
        let mut document = serde_json::json!({"boxes":[{"id":"old","tabs":[{"id":"tab","futureTab":9,"items":[{"id":"item","futureItem":7,"boxId":"old"}]}]}]});
        let mut config = crate::management::new_box("target");
        config.id = "new".into();
        let mut tab = crate::management::new_tab("tab");
        tab.id = "tab".into();
        tab.items.push(BoxItemConfig {
            id: "item".into(),
            size_text: Some("1 KB".into()),
            ..Default::default()
        });
        config.tabs.push(tab);
        merge_config_document(&mut document, &[config]).unwrap();
        let tab = &document["boxes"][0]["tabs"][0];
        assert_eq!(tab["futureTab"], 9);
        assert_eq!(tab["items"][0]["futureItem"], 7);
        assert_eq!(tab["items"][0]["boxId"], "new");
        assert_eq!(tab["items"][0]["sizeText"], "1 KB");
    }

    #[test]
    fn item_tile_layout_matches_the_active_tab() {
        let mut config = BoxConfig {
            id: "box".into(),
            name: "box".into(),
            custom_name: None,
            key: None,
            x: 0.0,
            y: 0.0,
            width: 500.0,
            height: 400.0,
            expanded_height: 400.0,
            is_collapsed: false,
            view_mode: 0,
            items: Vec::new(),
            tabs: vec![crate::config::BoxTabConfig {
                id: "tab".into(),
                name: "tab".into(),
                custom_name: None,
                key: None,
                header: None,
                items: Vec::new(),
            }],
            placement: None,
        };
        config.tabs[0]
            .items
            .extend((0..3).map(|index| BoxItemConfig {
                id: format!("item-{index}"),
                ..Default::default()
            }));

        let layout = item_tile_rects(&config, 0, 500, 400, 96, 0);

        assert_eq!(layout.len(), 3);
        assert!(layout[0].1.right <= layout[1].1.left);
        assert!(layout.iter().all(|(_, rect)| rect.top >= 44 + 28));
    }
}
