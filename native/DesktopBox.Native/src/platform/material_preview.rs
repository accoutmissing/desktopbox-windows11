//! Isolated, read-only material comparison. Uses the production card renderer.
//! No desktop ownership, tray, file watching, persistence or single-instance wakeup.
use super::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, ShowWindow, WM_CLOSE, WM_DPICHANGED, WM_KEYDOWN, WM_SIZE, WS_OVERLAPPEDWINDOW,
};

const CLASS: PCWSTR = w!("DesktopBox.Native.MaterialPreview");
const SNAPSHOT_TIMER: usize = 71;

struct Preview {
    hwnd: HWND,
    graphics: GraphicsDevice,
    target: Option<IDCompositionTarget>,
    root: Option<IDCompositionVisual2>,
    surfaces: Vec<IDCompositionSurface>,
    wallpaper: Option<WallpaperCatalog>,
    mode: u8,
    dpi_override: Option<u32>,
    style_override: Option<MaterialStyle>,
    snapshot: Option<PathBuf>,
    failure: Option<windows::core::Error>,
}

pub fn run() -> Result<()> {
    // This entry point runs before config loading in main: user data is untouched.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        windows::Win32::System::Ole::OleInitialize(None)?;
        let result = run_inner();
        windows::Win32::System::Ole::OleUninitialize();
        result
    }
}

fn argument(name: &str) -> Option<String> {
    let arguments: Vec<_> = std::env::args().collect();
    arguments
        .windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

unsafe fn run_inner() -> Result<()> {
    let _pixels = desktop_host::PhysicalPixels::enter();
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    let monitors = enumerate_monitors();
    let monitor = monitors
        .iter()
        .max_by_key(|m| m.work.width() as i64 * m.work.height() as i64)
        .ok_or_else(|| {
            windows::core::Error::new(HRESULT(0x80004005u32 as i32), "没有可用显示器")
        })?;
    let watcher =
        WindowGuard(unsafe { desktop_host::create_dpi_watcher(instance, monitor.bounds)? });
    let dpi = unsafe { GetDpiForWindow(watcher.0) }.max(96);
    let width = dip_to_px(1040, dpi).min(monitor.work.width() - 64).max(400);
    let height = dip_to_px(568, dpi).min(monitor.work.height() - 96).max(280);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    unsafe {
        AdjustWindowRectExForDpi(
            &mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            WS_EX_NOREDIRECTIONBITMAP,
            dpi,
        )?
    };
    let outer_width = rect.right - rect.left;
    let outer_height = rect.bottom - rect.top;
    let mut preview = Box::new(Preview {
        hwnd: HWND::default(),
        graphics: unsafe { GraphicsDevice::new()? },
        target: None,
        root: None,
        surfaces: Vec::new(),
        wallpaper: unsafe { WallpaperCatalog::load(&monitors).ok() },
        mode: match argument("--preview-background").as_deref() {
            Some("light") => 1,
            Some("dark") => 2,
            _ => 0,
        },
        dpi_override: argument("--preview-dpi")
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (96..=384).contains(v)),
        style_override: match argument("--preview-style").as_deref() {
            Some("acrylic") => Some(MaterialStyle::Acrylic),
            Some("glass") => Some(MaterialStyle::LiquidGlass),
            Some("solid") => Some(MaterialStyle::Solid),
            _ => None,
        },
        snapshot: argument("--preview-snapshot").map(PathBuf::from),
        failure: None,
    });
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            w!("DesktopBox — 液态玻璃静态材质预览（独立测试）"),
            WS_OVERLAPPEDWINDOW,
            monitor.work.left + (monitor.work.width() - outer_width) / 2,
            monitor.work.top + (monitor.work.height() - outer_height) / 2,
            outer_width,
            outer_height,
            None,
            None,
            Some(instance),
            None,
        )?
    };
    let window = WindowGuard(hwnd);
    preview.hwnd = hwnd;
    unsafe {
        preview.target = Some(
            preview
                .graphics
                .composition
                .CreateTargetForHwnd(hwnd, true)?,
        );
        preview.redraw()?;
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *preview) as *mut Preview as isize,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        if preview.snapshot.is_some() {
            // Snapshot runs can be denied foreground activation by Windows.
            // Raise only our short-lived test window; normal previews stay normal.
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )?;
        }
        let close_after = argument("--preview-close-after-ms")
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (100..=120_000).contains(v));
        if preview.snapshot.is_some() || close_after.is_some() {
            SetTimer(Some(hwnd), SNAPSHOT_TIMER, close_after.unwrap_or(700), None);
        }
    }
    let mut message = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 < 0 {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            return Err(windows::core::Error::from_thread());
        }
        if status.0 == 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
    drop(window);
    if let Some(error) = preview.failure.take() {
        Err(error)
    } else {
        Ok(())
    }
}

impl Preview {
    unsafe fn redraw(&mut self) -> Result<()> {
        let mut client = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut client)? };
        if client.right <= 0 || client.bottom <= 0 {
            return Ok(());
        }
        let dpi = self
            .dpi_override
            .unwrap_or(unsafe { GetDpiForWindow(self.hwnd) }.max(96));
        let width = client.right;
        let height = client.bottom;
        let bounds = RectI32::from_xywh(0, 0, width, height);
        let root = unsafe { self.graphics.composition.CreateVisual()? };
        // Build the entire replacement before publishing it, then retire old resources.
        let mut surfaces = Vec::new();
        let mut catalog = self.wallpaper.clone().unwrap_or(WallpaperCatalog {
            entries: Vec::new(),
            position: DWPOS_FIT,
            background: COLORREF(0x003d3127),
            virtual_bounds: bounds,
        });
        if self.mode != 0 {
            catalog.entries.clear();
        }
        catalog.background = match self.mode {
            1 => COLORREF(0x00f2f4f6),
            2 => COLORREF(0x00241b13),
            _ => catalog.background,
        };
        catalog.position = windows::Win32::UI::Shell::DWPOS_FILL;
        catalog.virtual_bounds = bounds;
        if let Some(entry) = catalog.entries.first().cloned() {
            catalog.entries = vec![WallpaperEntry {
                monitor: bounds,
                path: entry.path,
            }];
        }
        let background = unsafe { self.surface(width, height)? };
        let mut offset = POINT::default();
        let context: ID2D1DeviceContext = unsafe { background.BeginDraw(None, &mut offset)? };
        let mut guard = SurfaceDrawGuard {
            surface: &background,
            ended: false,
        };
        unsafe {
            context.SetTransform(&Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: offset.x as f32,
                M32: offset.y as f32,
            });
            context.Clear(Some(&colorref_to_d2d(catalog.background)));
            if let Some(entry) = catalog.entries.first() {
                draw_wallpaper_image(
                    &context,
                    &self.graphics.wic_factory,
                    entry,
                    &catalog,
                    bounds,
                    width,
                    height,
                )?;
            }
            let format = detail_text_format(&self.graphics.text_factory, dpi, 11.0)?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let text = context
                .CreateSolidColorBrush(&material_color(Color::rgb8(246, 249, 253, 1.0)), None)?;
            let bar = context
                .CreateSolidColorBrush(&material_color(Color::rgb8(27, 35, 48, 0.92)), None)?;
            context.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width as f32,
                    bottom: dip_to_px(62, dpi) as f32,
                },
                &bar,
            );
            draw_centered_text(
                &context,
                &format,
                &text,
                "静态材质对比 · 1 壁纸 / 2 浅色 / 3 深色 · Esc 关闭",
                as_d2d_rect(RectI32::from_xywh(
                    dip_to_px(18, dpi),
                    0,
                    width - dip_to_px(36, dpi),
                    dip_to_px(30, dpi),
                )),
            );
            draw_centered_text(
                &context,
                &format,
                &text,
                "本窗口不连接你的配置；标题按钮仅展示。真实折射、局部动效尚未接入。",
                as_d2d_rect(RectI32::from_xywh(
                    dip_to_px(18, dpi),
                    dip_to_px(28, dpi),
                    width - dip_to_px(36, dpi),
                    dip_to_px(30, dpi),
                )),
            );
            guard.finish()?;
            let visual = self.graphics.composition.CreateVisual()?;
            visual.SetContent(&background)?;
            root.AddVisual(&visual, true, None)?;
        }
        drop(guard);
        surfaces.push(background);
        let cache = unsafe { create_wallpaper_cache(&self.graphics, &catalog, bounds)? };
        let title = unsafe { self.graphics.text_format(dpi)? };
        let text = unsafe { self.graphics.item_text_format(dpi)? };
        let padding = dip_to_px(18, dpi);
        let gap = dip_to_px(14, dpi);
        let card_width = ((width - padding * 2 - gap * 2) / 3).max(1);
        let top = dip_to_px(78, dpi);
        let folded_top = (height - dip_to_px(68, dpi)).max(top + dip_to_px(44, dpi));
        let card_height = (folded_top - top - dip_to_px(18, dpi)).max(dip_to_px(44, dpi));
        for (column, (style, name)) in [
            (MaterialStyle::Acrylic, "原磨砂亚克力"),
            (MaterialStyle::LiquidGlass, "液态玻璃 · 预览"),
            (MaterialStyle::Solid, "原实色样式"),
        ]
        .into_iter()
        .enumerate()
        {
            let style = self.style_override.unwrap_or(style);
            let x = padding + column as i32 * (card_width + gap);
            let mut config = sample_box(name);
            for collapsed in [false, true] {
                config.is_collapsed = collapsed;
                let y = if collapsed { folded_top } else { top };
                let h = if collapsed {
                    dip_to_px(layout::HEADER, dpi)
                } else {
                    card_height
                };
                let card = unsafe { self.surface(card_width, h)? };
                let tabs = unsafe { self.graphics.tab_rects(&config, dpi)? };
                let selected = HashSet::from(["sample-0".to_owned()]);
                unsafe {
                    draw_box_surface(
                        &card,
                        card_width,
                        h,
                        &config,
                        0,
                        &selected,
                        &BoxDrawContext {
                            text_factory: &self.graphics.text_factory,
                            title_format: &title,
                            item_format: &text,
                            wic_factory: &self.graphics.wic_factory,
                            material: style,
                            glass_tone: cache.tone,
                            dpi,
                            layer: BoxSurfaceLayer::Full,
                            scroll: 0,
                            tab_rects: &tabs,
                        },
                    )?;
                    let container = self.graphics.composition.CreateVisual()?;
                    container.SetOffsetX2(x as f32)?;
                    container.SetOffsetY2(y as f32)?;
                    let clip = self.graphics.composition.CreateRectangleClip()?;
                    clip.SetLeft2(0.0)?;
                    clip.SetTop2(0.0)?;
                    clip.SetRight2(card_width as f32)?;
                    clip.SetBottom2(h as f32)?;
                    let radius = (dip_to_px(layout::CORNER, dpi) as f32)
                        .min(card_width as f32 / 2.0)
                        .min(h as f32 / 2.0);
                    clip.SetTopLeftRadiusX2(radius)?;
                    clip.SetTopLeftRadiusY2(radius)?;
                    clip.SetTopRightRadiusX2(radius)?;
                    clip.SetTopRightRadiusY2(radius)?;
                    clip.SetBottomLeftRadiusX2(radius)?;
                    clip.SetBottomLeftRadiusY2(radius)?;
                    clip.SetBottomRightRadiusX2(radius)?;
                    clip.SetBottomRightRadiusY2(radius)?;
                    container.SetClip(&clip)?;
                    if style.is_translucent() {
                        let backdrop = self.graphics.composition.CreateVisual()?;
                        backdrop.SetContent(&cache._surface)?;
                        backdrop.SetTransform2(&cache.scale)?;
                        backdrop.SetOffsetX2(-x as f32)?;
                        backdrop.SetOffsetY2(-y as f32)?;
                        container.AddVisual(&backdrop, true, None)?;
                    }
                    let content = self.graphics.composition.CreateVisual()?;
                    content.SetContent(&card)?;
                    // With no reference, false inserts in front of all siblings.
                    // Keep chrome above its cached backdrop, cards above wallpaper.
                    container.AddVisual(&content, false, None)?;
                    root.AddVisual(&container, false, None)?;
                }
                surfaces.push(card);
            }
        }
        surfaces.push(cache._surface);
        unsafe {
            self.target
                .as_ref()
                .expect("preview target")
                .SetRoot(&root)?;
            self.graphics.composition.Commit()?;
        }
        self.root = Some(root);
        self.surfaces = surfaces;
        Ok(())
    }

    unsafe fn surface(&self, width: i32, height: i32) -> Result<IDCompositionSurface> {
        unsafe {
            self.graphics.composition.CreateSurface(
                width as u32,
                height as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )
        }
    }
}

fn sample_box(name: &str) -> BoxConfig {
    let mut config = management::new_box(name);
    let windows_dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut tab = management::new_tab("文件夹");
    tab.items = ["项目文件", "设计源文件", "图片", "文档", "快捷方式", "归档"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| BoxItemConfig {
            id: format!("sample-{index}"),
            display_name: name.into(),
            target_path: windows_dir.clone(),
            order: index as i32,
            ..Default::default()
        })
        .collect();
    config.tabs = vec![
        tab,
        management::new_tab("快捷方式"),
        management::new_tab("图片"),
    ];
    config
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Preview;
    if message == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    if pointer.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    }
    if HOST_DISPATCH_DEPTH.with(|depth| depth.get() != 0) {
        return unsafe { DefWindowProcW(hwnd, message, wp, lp) };
    }
    // SetWindowPos sends WM_SIZE synchronously: do it before borrowing state.
    if message == WM_DPICHANGED {
        let suggested = unsafe { &*(lp.0 as *const RECT) };
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOACTIVATE,
            )
        };
        return LRESULT(0);
    }
    let _dispatch = HostDispatchGuard::enter();
    let state = unsafe { &mut *pointer };
    let result = match message {
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            };
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 == 27 => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            };
            return LRESULT(0);
        }
        WM_KEYDOWN if (49..=51).contains(&wp.0) => {
            state.mode = (wp.0 - 49) as u8;
            unsafe { state.redraw() }
        }
        WM_SIZE => unsafe { state.redraw() },
        WM_TIMER if wp.0 == SNAPSHOT_TIMER => {
            let _ = unsafe { KillTimer(Some(hwnd), SNAPSHOT_TIMER) };
            let result = state.snapshot.take().map_or(Ok(()), |path| unsafe {
                let dpi = state.dpi_override.unwrap_or(GetDpiForWindow(hwnd).max(96));
                snapshot(hwnd, &state.graphics.wic_factory, &path, dpi)
            });
            if let Err(error) = result {
                state.failure = Some(error);
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => return unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    };
    if let Err(error) = result {
        eprintln!("材质预览绘制失败：{error}");
        state.failure = Some(error);
    }
    LRESULT(0)
}

/// One-shot validation image only, not a background rendering/capture path.
unsafe fn snapshot(
    hwnd: HWND,
    factory: &IWICImagingFactory,
    path: &std::path::Path,
    dpi: u32,
) -> Result<()> {
    use windows::Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::{
            Gdi::*,
            Imaging::{
                GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapEncoderNoCache,
            },
        },
    };
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rect)? };
    let mut origin = POINT::default();
    unsafe { ClientToScreen(hwnd, &mut origin).ok()? };
    let width = rect.right as u32;
    let height = rect.bottom as u32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let screen = unsafe { GetDC(None) };
    let memory = unsafe { CreateCompatibleDC(Some(screen)) };
    let mut bits = std::ptr::null_mut();
    let bitmap =
        unsafe { CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) };
    let result = (|| unsafe {
        let bitmap = bitmap.as_ref().map_err(Clone::clone)?;
        let old = SelectObject(memory, HGDIOBJ(bitmap.0));
        let copy = BitBlt(
            memory,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen),
            origin.x,
            origin.y,
            SRCCOPY,
        );
        SelectObject(memory, old);
        copy?;
        let bytes = std::slice::from_raw_parts_mut(bits as *mut u8, (width * height * 4) as usize);
        for pixel in bytes.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        // Check real screen pixels, not just HWND visibility. This catches
        // missing cards, an occluding sibling, or a black composition surface.
        let padding = dip_to_px(18, dpi);
        let gap = dip_to_px(14, dpi);
        let card_width = (width as i32 - padding * 2 - gap * 2) / 3;
        let top = dip_to_px(78, dpi);
        let folded_top = (height as i32 - dip_to_px(68, dpi)).max(top + dip_to_px(44, dpi));
        let mut validation_failure = None;
        for column in 0..3 {
            for y in [top, folded_top] {
                let x = padding
                    + column * (card_width + gap)
                    + (18.5 * dpi as f32 / 96.0).round() as i32;
                let y = y + dip_to_px(22, dpi);
                if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                    return Err(windows::core::Error::new(
                        HRESULT(0x80004005u32 as i32),
                        "样片窗口过小，标题不在截图内",
                    ));
                }
                let index = ((y as u32 * width + x as u32) * 4) as usize;
                if bytes[index..index + 3] != [255, 205, 96] {
                    validation_failure.get_or_insert_with(|| windows::core::Error::new(
                        HRESULT(0x80004005u32 as i32),
                        format!(
                            "第 {} 列标题像素验证失败：坐标 ({}, {})，BGR {:?}，可能被其他窗口遮挡",
                            column + 1,
                            x,
                            y,
                            &bytes[index..index + 3],
                        ),
                    ));
                }
            }
        }
        let source = factory.CreateBitmapFromMemory(
            width,
            height,
            &GUID_WICPixelFormat32bppBGRA,
            width * 4,
            bytes,
        )?;
        let stream = factory.CreateStream()?;
        let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        stream.InitializeFromFilename(PCWSTR(wide.as_ptr()), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.expect("WIC frame");
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        eprintln!("材质预览样片：{}", path.display());
        if let Some(error) = validation_failure {
            Err(error)
        } else {
            eprintln!("6 处实际标题像素验证通过");
            Ok(())
        }
    })();
    unsafe {
        if let Ok(bitmap) = bitmap {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        let _ = DeleteDC(memory);
        let _ = ReleaseDC(None, screen);
    }
    result
}
